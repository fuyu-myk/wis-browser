//! The PowerPoint renderer: this binary started with `--wis-render-slides
//! <folder>` reads a .pptx or .ppt from stdin into that folder, takes its speaker
//! notes, and has the Swift renderer (`swift/Slides.swift`) draw each slide
//! through Quick Look and an offscreen web view. Started with
//! `--wis-render-document <folder>`, it draws the pages of a Word file.
//!
//! Lines go out as `render.rs`'s do. It cannot be confined like the PDF
//! renderer, since Quick Look and WebKit work through services, and the
//! slides are parsed in their own processes. It still runs under a profile
//! that keeps it off the network, other programs, the keychain and everything
//! in the home folder, bar its fonts.

use super::{MAX_BYTES, MAX_SLIDES, TIME_LIMIT};

pub(super) const CHILD_FLAG: &str = "--wis-render-slides";
pub(super) const DOCUMENT_FLAG: &str = "--wis-render-document";

/// Runs this process as the PowerPoint or Word renderer when it was started
/// as one, and never returns then.
pub fn serve_child() {
    let mut args = std::env::args_os().skip(1);
    let document = match args.next() {
        Some(flag) if flag == CHILD_FLAG => false,
        Some(flag) if flag == DOCUMENT_FLAG => true,
        _ => return,
    };
    let code = match args.next() {
        Some(folder) => child(std::path::Path::new(&folder), document),
        None => 2,
    };
    std::process::exit(code);
}

#[cfg(not(target_os = "macos"))]
fn child(_folder: &std::path::Path, _document: bool) -> i32 {
    let _ = (MAX_BYTES, MAX_SLIDES, TIME_LIMIT);
    2
}

#[cfg(target_os = "macos")]
fn child(folder: &std::path::Path, document: bool) -> i32 {
    use std::io::{Read, Write};

    use crate::canvas::document_text::{close_inherited, limit_cpu};

    close_inherited();
    limit_cpu(TIME_LIMIT.as_secs() + 10);
    // SAFETY: arms this process's own alarm, whose default action ends it.
    unsafe { libc::alarm(TIME_LIMIT.as_secs() as u32 + 15) };
    let mut bytes = Vec::new();
    let read = std::io::stdin()
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > MAX_BYTES || !folder.is_dir() {
        return 2;
    }

    let file = folder.join(native::file_name(document, &bytes));
    if std::fs::write(&file, &bytes).is_err() || !super::confine::confine(folder) {
        return 3;
    }

    let (delivery, rendered) = if document {
        let size = super::word::page_size(&bytes);
        let layout = super::word::layout(&bytes).and_then(|l| serde_json::to_string(&l).ok());
        drop(bytes);
        let mut delivery = native::Delivery::new(None, None, None, None, None);
        let rendered = native::render_document(
            &file,
            folder,
            MAX_SLIDES,
            size,
            layout.as_deref(),
            &mut delivery,
        );
        (delivery, rendered)
    } else {
        slides(&file, folder, bytes)
    };
    let ended = match rendered {
        Some(0) => super::render::Emitted::End {
            total: delivery.total(),
        },
        _ => super::render::Emitted::Unreadable,
    };
    let mut out = std::io::stdout().lock();
    let sent = serde_json::to_writer(&mut out, &ended).is_ok()
        && out.write_all(b"\n").is_ok()
        && out.flush().is_ok();

    i32::from(!sent || delivery.failed())
}

/// Draws a PowerPoint file's slides, including notes, builds,
/// stretched fills, diagrams and shapes.
#[cfg(target_os = "macos")]
fn slides(
    file: &std::path::Path,
    folder: &std::path::Path,
    bytes: Vec<u8>,
) -> (native::Delivery, Option<i32>) {
    if !bytes.starts_with(b"PK\x03\x04") {
        drop(bytes);
        let mut delivery = native::Delivery::new(None, None, None, None, None);
        let rendered = native::render(file, folder, MAX_SLIDES, &mut delivery);
        return (delivery, rendered);
    }
    let notes = super::notes::speaker_notes(&bytes);
    let builds = super::builds::slide_builds(&bytes);
    let fills = super::fills::stretched_fills(&bytes);
    let diagrams = super::diagrams::slide_diagrams(&bytes);
    let page = folder.join("page");
    let made = std::fs::create_dir(&page).is_ok();
    let mut put =
        |name: &str, picture: &[u8]| made && std::fs::write(page.join(name), picture).is_ok();
    let drawn = super::drawn::slide_shapes(&bytes, &mut put);
    drop(bytes);

    let mut delivery = native::Delivery::new(notes, builds, fills, diagrams, drawn);
    let rendered = native::render(file, folder, MAX_SLIDES, &mut delivery);
    (delivery, rendered)
}

#[cfg(target_os = "macos")]
mod native {
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use base64::Engine;

    use super::super::builds::{renumbered, Builds, SlideBuild, Target};
    use super::super::diagrams::Diagrams;
    use super::super::drawn::SlideShapes;
    use super::super::fills::Fills;
    use super::super::layers::{PageBuild, PageLayer};
    use super::super::notes::Notes;
    use super::super::render::{keep_lines, slide_chars, Emitted, MAX_LINES};

    type Sink = extern "C" fn(
        *mut c_void,
        usize,
        usize,
        u32,
        u32,
        *const u8,
        usize,
        *const u8,
        usize,
        *const c_char,
        *const u8,
        usize,
        *const c_char,
    ) -> bool;

    extern "C" {
        fn wis_slides_render(
            file: *const c_char,
            work: *const c_char,
            max: usize,
            builds: *const c_char,
            sink: Sink,
            context: *mut c_void,
        ) -> i32;
        fn wis_document_render(
            file: *const c_char,
            work: *const c_char,
            max: usize,
            width: f64,
            height: f64,
            layout: *const c_char,
            sink: Sink,
            context: *mut c_void,
        ) -> i32;
    }

    /// Where the slides go: stdout, each with its notes when the notes and
    /// Quick Look agree on how many slides there are.
    pub struct Delivery {
        notes: Option<Notes>,
        builds: Option<Builds>,
        fills: Option<Fills>,
        diagrams: Option<Diagrams>,
        drawn: Option<SlideShapes>,
        sent: usize,
        /// Slides the file shows, past those drawn.
        shown: usize,
        failed: bool,
    }

    impl Delivery {
        pub fn new(
            notes: Option<Notes>,
            builds: Option<Builds>,
            fills: Option<Fills>,
            diagrams: Option<Diagrams>,
            drawn: Option<SlideShapes>,
        ) -> Self {
            Self {
                notes,
                builds,
                fills,
                diagrams,
                drawn,
                sent: 0,
                shown: 0,
                failed: false,
            }
        }

        pub fn total(&self) -> usize {
            self.shown.max(self.sent)
        }

        pub fn failed(&self) -> bool {
            self.failed
        }

        /// What the renderer takes from the file: the parts to find on each
        /// slide, where shapes are filled with a stretched picture, the
        /// diagrams to draw where Quick Look left them empty, and each
        /// slide's shapes and places. `shown` lets it check that it drew the
        /// slides the file lists.
        fn plan(&self) -> String {
            let shown = self
                .builds
                .as_ref()
                .map(|b| b.shown)
                .or(self.fills.as_ref().map(|f| f.shown))
                .or(self.diagrams.as_ref().map(|d| d.shown))
                .or(self.drawn.as_ref().map(|d| d.shown));
            let Some(shown) = shown else {
                return "null".to_owned();
            };
            let slides: Vec<_> = self
                .builds
                .iter()
                .flat_map(|b| b.slides.iter())
                .map(|b| b.as_ref().map(|b| &b.targets))
                .collect();
            let stretch = self.fills.as_ref().map_or(&[][..], |f| &f.slides[..]);
            let diagrams = self.diagrams.as_ref().map_or(&[][..], |d| &d.slides[..]);
            let shapes = self.drawn.as_ref().map_or(&[][..], |d| &d.slides[..]);
            serde_json::json!({ "shown": shown, "slides": slides, "stretch": stretch, "diagrams": diagrams, "shapes": shapes })
                .to_string()
        }

        fn page(&mut self, at: usize, count: usize, picture: Picture) -> Emitted {
            self.shown = count;
            let notes = self
                .notes
                .as_mut()
                .filter(|notes| notes.shown == count)
                .and_then(|notes| notes.notes.get_mut(at)?.take());
            let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
            let builds = self.builds.as_ref().filter(|builds| builds.shown == count);
            let build = builds
                .and_then(|builds| builds.slides.get(at)?.as_ref())
                .and_then(|build| composed(build, picture.base?, picture.layers?));
            let transition = builds.and_then(|builds| *builds.transitions.get(at)?);
            Emitted::Page {
                w: picture.w,
                h: picture.h,
                full: encode(picture.full),
                small: encode(picture.small),
                lines: lines(picture.lines, slide_chars(count)),
                notes,
                build,
                transition,
            }
        }

        fn send(&mut self, page: &Emitted) -> bool {
            let mut out = std::io::stdout().lock();
            let sent = serde_json::to_writer(&mut out, page).is_ok()
                && out.write_all(b"\n").is_ok()
                && out.flush().is_ok();
            if sent {
                self.sent += 1;
            } else {
                self.failed = true;
            }
            sent
        }
    }

    struct Picture<'a> {
        w: u32,
        h: u32,
        full: &'a [u8],
        small: &'a [u8],
        lines: &'a str,
        /// The slide drawn without its animated parts, when it has some.
        base: Option<&'a [u8]>,
        /// The parts the renderer found and drew, as JSON.
        layers: Option<&'a str>,
    }

    /// A part the renderer drew: which target, where, and its PNG.
    #[derive(serde::Deserialize)]
    struct Drawn {
        target: usize,
        at: [f64; 4],
        png: String,
    }

    /// The slide's build from the parts the renderer found; the clicks of
    /// parts it could not find are left out.
    ///
    /// The base lacks every part drawn, so the build goes whole or not at
    /// all, within what the parent keeps of a slide.
    fn composed(build: &SlideBuild, base: &[u8], layers: &str) -> Option<PageBuild> {
        use super::super::layers::MAX_BUILD_BYTES;
        use super::super::MAX_FULL_BYTES;

        let drawn: Vec<Drawn> = serde_json::from_str(layers).ok()?;
        let mut total = base.len();
        let found: Vec<(Drawn, &Target)> = drawn
            .into_iter()
            .map(|d| {
                let target = build.targets.get(d.target)?;
                let bytes = d.png.len().div_ceil(4) * 3;
                total = total.saturating_add(bytes);
                (bytes <= MAX_FULL_BYTES).then_some((d, target))
            })
            .collect::<Option<_>>()?;
        if found.is_empty() || base.len() > MAX_FULL_BYTES || total > MAX_BUILD_BYTES {
            return None;
        }

        let times: Vec<_> = found.iter().map(|(_, t)| (t.from, t.until)).collect();
        let (steps, times) = renumbered(&times);
        Some(PageBuild {
            steps,
            base: base64::engine::general_purpose::STANDARD.encode(base),
            layers: found
                .into_iter()
                .zip(times)
                .map(|((d, target), (from, until))| PageLayer {
                    png: d.png,
                    at: d.at,
                    from,
                    until,
                    enter: target.enter,
                    leave: target.leave,
                })
                .collect(),
        })
    }

    const FOOTER_CHARS: usize = 240;
    const FOOTER_LINES: usize = 8;

    /// The renderer's lines, `[x, y, w, h, text]` as fractions, kept as the
    /// PDF renderer keeps them; anything else is skipped. Lines flagged with
    /// a sixth `1`, a page's footer, come last.
    fn lines(json: &str, chars: usize) -> Vec<super::super::Line> {
        let raw: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
        let (tail, body): (Vec<_>, Vec<_>) = raw
            .iter()
            .filter_map(|line| {
                let (fields, foot) = match line.as_array()?.as_slice() {
                    [x, y, w, h, text] => ([x, y, w, h, text], false),
                    [x, y, w, h, text, flag] => ([x, y, w, h, text], flag.as_u64() == Some(1)),
                    _ => return None,
                };
                let [x, y, w, h, text] = fields;
                let at = [x.as_f64()?, y.as_f64()?, w.as_f64()?, h.as_f64()?];
                Some((foot, (at, text.as_str()?.to_owned())))
            })
            .partition(|(foot, _)| *foot);
        let tail = keep_lines(tail.into_iter().map(|(_, line)| line), chars);
        let mut order: Vec<usize> = (0..tail.len()).collect();
        order.sort_by_key(|&at| tail[at].4.chars().count());

        let mut room = FOOTER_CHARS.min(chars / 4);
        let mut kept = vec![false; tail.len()];
        for at in order.into_iter().take(FOOTER_LINES) {
            let size = tail[at].4.chars().count();
            if size > room {
                break;
            }

            room -= size;
            kept[at] = true;
        }

        let tail: Vec<_> = tail
            .into_iter()
            .zip(kept)
            .filter_map(|(line, kept)| kept.then_some(line))
            .collect();
        let used: usize = tail.iter().map(|line| line.4.chars().count()).sum();
        let mut kept = keep_lines(
            body.into_iter().map(|(_, line)| line),
            chars.saturating_sub(used),
        );
        kept.truncate(MAX_LINES.saturating_sub(tail.len()));
        kept.extend(tail);

        kept
    }

    extern "C" fn deliver(
        context: *mut c_void,
        at: usize,
        count: usize,
        w: u32,
        h: u32,
        full: *const u8,
        full_length: usize,
        small: *const u8,
        small_length: usize,
        lines: *const c_char,
        base: *const u8,
        base_length: usize,
        layers: *const c_char,
    ) -> bool {
        if context.is_null() || full.is_null() || small.is_null() || lines.is_null() {
            return false;
        }
        // SAFETY: the Swift renderer passes back the `Delivery` given to
        // `render`, alive for the whole call, and buffers valid for their
        // lengths until this returns.
        let (delivery, picture) = unsafe {
            (
                &mut *context.cast::<Delivery>(),
                Picture {
                    w,
                    h,
                    full: std::slice::from_raw_parts(full, full_length),
                    small: std::slice::from_raw_parts(small, small_length),
                    lines: CStr::from_ptr(lines).to_str().unwrap_or("[]"),
                    base: (!base.is_null() && base_length > 0)
                        .then(|| std::slice::from_raw_parts(base, base_length)),
                    layers: (!layers.is_null())
                        .then(|| CStr::from_ptr(layers).to_str().ok())
                        .flatten(),
                },
            )
        };
        let page = delivery.page(at, count, picture);
        delivery.send(&page)
    }

    /// The Swift renderer's answer:
    ///
    /// - 0 done
    /// - 1 Quick Look made nothing of the file
    /// - 2 the web view failed
    ///
    /// `None` when a path cannot be passed or this is not the main thread,
    /// which AppKit and WebKit need.
    pub fn render(file: &Path, work: &Path, max: usize, delivery: &mut Delivery) -> Option<i32> {
        // SAFETY: a plain query about the calling thread.
        if unsafe { libc::pthread_main_np() } != 1 {
            return None;
        }
        let file = CString::new(file.as_os_str().as_bytes()).ok()?;
        let work = CString::new(work.as_os_str().as_bytes()).ok()?;
        let builds = CString::new(delivery.plan()).ok()?;
        // SAFETY: the paths and the parts to find are NUL-terminated and
        // outlive the call, which returns only once the renderer is done
        // with `delivery`.
        Some(unsafe {
            wis_slides_render(
                file.as_ptr(),
                work.as_ptr(),
                max,
                builds.as_ptr(),
                deliver,
                std::ptr::from_mut(delivery).cast(),
            )
        })
    }

    pub fn file_name(document: bool, bytes: &[u8]) -> &'static str {
        match (document, bytes.starts_with(b"PK\x03\x04")) {
            (false, true) => "deck.pptx",
            (false, false) => "deck.ppt",
            (true, true) => "document.docx",
            (true, false) => "document.doc",
        }
    }

    /// Draws the pages of a Word file, of the `[width, height]` in points
    /// its first section gives when it gives one, putting back what Quick
    /// Look drops by its `layout` as JSON; `None` when called off the main
    /// thread.
    pub fn render_document(
        file: &Path,
        work: &Path,
        max: usize,
        size: Option<[f64; 2]>,
        layout: Option<&str>,
        delivery: &mut Delivery,
    ) -> Option<i32> {
        // SAFETY: a plain query about the calling thread.
        if unsafe { libc::pthread_main_np() } != 1 {
            return None;
        }
        let file = CString::new(file.as_os_str().as_bytes()).ok()?;
        let work = CString::new(work.as_os_str().as_bytes()).ok()?;
        let [width, height] = size.unwrap_or([0.0, 0.0]);
        let layout = layout.and_then(|json| CString::new(json).ok());
        // SAFETY: the paths and layout are NUL-terminated (or null) and
        // outlive the call, which returns only once the renderer is done with
        // `delivery`.
        Some(unsafe {
            wis_document_render(
                file.as_ptr(),
                work.as_ptr(),
                max,
                width,
                height,
                layout.as_ref().map_or(std::ptr::null(), |l| l.as_ptr()),
                deliver,
                std::ptr::from_mut(delivery).cast(),
            )
        })
    }

    #[cfg(test)]
    mod tests {
        use super::super::super::drawn::Element;
        use super::*;

        #[test]
        fn a_file_is_saved_under_the_name_quick_look_reads_it_by() {
            assert_eq!(file_name(false, b"PK\x03\x04"), "deck.pptx");
            assert_eq!(
                file_name(false, b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"),
                "deck.ppt"
            );
            assert_eq!(file_name(true, b"PK\x03\x04 the rest"), "document.docx");
            assert_eq!(
                file_name(true, b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"),
                "document.doc"
            );
        }

        #[test]
        fn a_page_s_footer_lines_outlast_a_full_page_of_text() {
            let long = "x".repeat(200);
            let body: Vec<String> = (0..MAX_LINES + 20)
                .map(|_| format!(r#"[0.1, 0.1, 0.5, 0.01, "{long}"]"#))
                .collect();
            let notice: Vec<String> = (0..6)
                .map(|i| format!(r#"[0.1, 0.9, 0.8, 0.01, "{}{i}", 1]"#, "n".repeat(99)))
                .collect();
            let json = format!(
                r#"[[0.1, 0.04, 0.2, 0.01, "head"], {}, {}, [0.5, 0.92, 0.02, 0.01, "7", 1], [0.5, 0.95, 0.02, 0.01, "end", 1], [0.5, 0.96, 0.02, 0.01, "odd", "1"]]"#,
                body.join(","),
                notice.join(",")
            );
            let kept = lines(&json, 2000);
            let texts: Vec<&str> = kept.iter().map(|l| l.4.as_str()).collect();
            assert_eq!(texts.first(), Some(&"head"));
            assert_eq!(
                texts[texts.len() - 2..],
                ["7", "end"],
                "a page number after a long notice"
            );
            assert!(!texts.contains(&"odd"), "a flag is a number");
            assert!(kept.len() <= MAX_LINES);
            let chars = |lines: &[&str]| lines.iter().map(|t| t.chars().count()).sum::<usize>();
            assert!(chars(&texts) <= 2000);
            let footer = texts.iter().filter(|t| t.starts_with('n')).count();
            assert_eq!(footer, 2, "the footer takes a small share");
            assert!(chars(&texts) - chars(&texts[texts.len() - 4..]) >= 2000 - 240);
            let wide = "w".repeat(300);
            let json = format!(
                r#"[[0.1, 0.9, 0.8, 0.01, "{wide}", 1], [0.1, 0.91, 0.8, 0.01, "{wide}", 1], [0.5, 0.93, 0.02, 0.01, "8", 1]]"#
            );
            let kept = lines(&json, 2000);
            assert_eq!(
                kept.last().map(|l| l.4.as_str()),
                Some("8"),
                "short lines first, so the page number fits"
            );
            let many: Vec<String> = (0..MAX_LINES + 20)
                .map(|_| r#"[0.1, 0.1, 0.5, 0.01, "y"]"#.to_owned())
                .collect();
            let json = format!(r#"[{}, [0.5, 0.92, 0.02, 0.01, "9", 1]]"#, many.join(","));
            let kept = lines(&json, 6000);
            assert_eq!(
                (kept.len(), kept[MAX_LINES - 1].4.as_str()),
                (MAX_LINES, "9")
            );
        }

        #[test]
        fn notes_go_with_their_slide_only_when_the_counts_agree() {
            let picture = || Picture {
                w: 2,
                h: 1,
                full: b"f",
                small: b"s",
                lines: r#"[[0.1, 0.2, 0.3, 0.04, "Hello"], [1, "bad"], "junk"]"#,
                base: None,
                layers: None,
            };
            let notes = Some(Notes {
                shown: 2,
                notes: vec![Some("First".to_owned()), None],
            });
            let mut delivery = Delivery::new(notes, None, None, None, None);
            let Emitted::Page { notes, lines, .. } = delivery.page(0, 2, picture()) else {
                panic!("a page");
            };
            assert_eq!(notes.as_deref(), Some("First"));
            assert_eq!(lines, vec![(0.1, 0.2, 0.3, 0.04, "Hello".to_owned())]);
            let Emitted::Page { notes, .. } = delivery.page(1, 3, picture()) else {
                panic!("a page");
            };
            assert_eq!(notes, None);
            assert_eq!(delivery.total(), 3);
        }

        #[test]
        fn a_transition_goes_with_its_slide_only_when_the_counts_agree() {
            use super::super::super::layers::{Change, Transition};

            let picture = || Picture {
                w: 2,
                h: 1,
                full: b"f",
                small: b"s",
                lines: "[]",
                base: None,
                layers: None,
            };
            let fade = Transition {
                effect: Change::Fade,
                dur: 500,
            };
            let builds = Some(Builds {
                shown: 2,
                slides: vec![None, None],
                transitions: vec![Some(fade), None],
            });
            let mut delivery = Delivery::new(None, builds, None, None, None);
            let Emitted::Page { transition, .. } = delivery.page(0, 2, picture()) else {
                panic!("a page");
            };
            assert_eq!(transition, Some(fade), "with no build drawn");
            let Emitted::Page { transition, .. } = delivery.page(0, 3, picture()) else {
                panic!("a page");
            };
            assert_eq!(transition, None);
        }

        #[test]
        fn a_build_keeps_the_parts_found_and_closes_up_the_clicks() {
            use super::super::super::layers::{Effect, Motion};

            let fade = Motion {
                effect: Effect::Fade,
                at: 250,
                dur: 500,
            };
            let target = |from, until| Target {
                shape: "3".into(),
                at: None,
                text: vec![],
                paras: None,
                fill: false,
                from,
                until,
                enter: None,
                leave: until.map(|_| fade),
            };
            let build = SlideBuild {
                steps: 3,
                targets: vec![target(1, None), target(2, None), target(0, Some(3))],
            };
            let layers = r#"[{"target":0,"at":[0.1,0.1,0.2,0.2],"png":"cA=="},
                {"target":2,"at":[0,0,1,1],"png":"cQ=="}]"#;
            let made = composed(&build, b"base", layers).expect("a build");
            assert_eq!(made.steps, 2);
            let times: Vec<_> = made.layers.iter().map(|l| (l.from, l.until)).collect();
            assert_eq!(times, vec![(1, None), (0, Some(2))]);
            let motions: Vec<_> = made.layers.iter().map(|l| (l.enter, l.leave)).collect();
            assert_eq!(motions, vec![(None, None), (None, Some(fade))]);
            assert_eq!(made.layers[1].png, "cQ==");
            assert_eq!(composed(&build, b"base", "[]"), None);
            assert_eq!(composed(&build, b"base", "nope"), None);
            let unknown = r#"[{"target":9,"at":[0,0,1,1],"png":"cg=="}]"#;
            assert_eq!(
                composed(&build, b"base", unknown),
                None,
                "the base lacks a part no layer shows"
            );
        }

        #[test]
        fn a_build_past_the_slide_s_limits_is_left_out_whole() {
            use super::super::super::layers::MAX_BUILD_BYTES;
            use super::super::super::MAX_FULL_BYTES;

            let target = Target {
                shape: "3".into(),
                at: None,
                text: vec![],
                paras: None,
                fill: false,
                from: 1,
                until: None,
                enter: None,
                leave: None,
            };
            let build = SlideBuild {
                steps: 1,
                targets: vec![target.clone(), target],
            };
            let png =
                |bytes: usize| base64::engine::general_purpose::STANDARD.encode(vec![0u8; bytes]);
            let layers = |a: usize, b: usize| {
                format!(
                    r#"[{{"target":0,"at":[0,0,1,1],"png":"{}"}},{{"target":1,"at":[0,0,1,1],"png":"{}"}}]"#,
                    png(a),
                    png(b)
                )
            };
            assert!(composed(&build, b"base", &layers(1000, 1000)).is_some());
            assert_eq!(
                composed(&build, b"base", &layers(MAX_FULL_BYTES + 3, 10)),
                None
            );
            let half = MAX_BUILD_BYTES / 2;
            assert_eq!(composed(&build, b"base", &layers(half, half)), None);
            assert_eq!(
                composed(&build, &vec![0u8; MAX_FULL_BYTES + 1], &layers(10, 10)),
                None
            );
        }

        #[test]
        fn the_renderer_gets_the_stretched_fills_with_or_without_builds() {
            let fills = Fills {
                shown: 2,
                slides: vec![vec![[0.1, 0.1, 0.5, 0.2]], vec![]],
            };
            let plan: serde_json::Value =
                serde_json::from_str(&Delivery::new(None, None, Some(fills), None, None).plan())
                    .unwrap();
            assert_eq!(
                plan,
                serde_json::json!({ "shown": 2, "slides": [], "stretch": [[[0.1, 0.1, 0.5, 0.2]], []], "diagrams": [], "shapes": [] })
            );
            assert_eq!(Delivery::new(None, None, None, None, None).plan(), "null");
        }

        #[test]
        fn the_renderer_gets_each_slide_s_shapes_and_places() {
            let drawn = SlideShapes {
                shown: 3,
                slides: vec![vec![Element::Keep {
                    at: [0.1, 0.2, 0.3, 0.4],
                    rot: 0.0,
                    words: false,
                    behind: false,
                }]],
            };
            let plan: serde_json::Value =
                serde_json::from_str(&Delivery::new(None, None, None, None, Some(drawn)).plan())
                    .unwrap();
            assert_eq!(plan["shown"], 3);
            assert_eq!(
                plan["shapes"],
                serde_json::json!([[{ "at": [0.1, 0.2, 0.3, 0.4] }]])
            );
        }
    }
}
