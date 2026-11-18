//! The PowerPoint renderer: this binary started with `--wis-render-slides
//! <folder>` reads a .pptx from stdin into that folder, takes its speaker
//! notes, and has the Swift renderer (`swift/Slides.swift`) draw each slide
//! through Quick Look and an offscreen web view.
//!
//! Lines go out as `render.rs`'s do. It cannot be confined like the PDF
//! renderer, since Quick Look and WebKit work through services, and the
//! slides are parsed in their own processes. It still runs under a profile
//! that keeps it off the network, other programs, the keychain and everything
//! in the home folder, bar its fonts.

use super::{MAX_BYTES, MAX_SLIDES, TIME_LIMIT};

pub(super) const CHILD_FLAG: &str = "--wis-render-slides";

/// Runs this process as the PowerPoint renderer when it was started as one,
/// and never returns then.
pub fn serve_child() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(CHILD_FLAG)) {
        return;
    }
    let code = match args.next() {
        Some(folder) => child(std::path::Path::new(&folder)),
        None => 2,
    };
    std::process::exit(code);
}

#[cfg(not(target_os = "macos"))]
fn child(_folder: &std::path::Path) -> i32 {
    let _ = (MAX_BYTES, MAX_SLIDES, TIME_LIMIT);
    2
}

#[cfg(target_os = "macos")]
fn child(folder: &std::path::Path) -> i32 {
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

    let file = folder.join("deck.pptx");
    if std::fs::write(&file, &bytes).is_err() || !native::confine(folder) {
        return 3;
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
    let rendered = native::render(&file, folder, MAX_SLIDES, &mut delivery);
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
    use super::super::render::{keep_lines, Emitted};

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
        fn sandbox_init(profile: *const c_char, flags: u64, errorbuf: *mut *mut c_char) -> i32;
        fn sandbox_free_error(errorbuf: *mut c_char);
    }

    /// The services Quick Look and WebKit never need from this process.
    /// (WebKit fails to load a page without `com.apple.nsurlsessiond`.)
    const SHUT_SERVICES: &[&str] = &[
        "com.apple.SecurityServer",
        "com.apple.securityd.xpc",
        "com.apple.pasteboard.1",
        "com.apple.coreservices.appleevents",
        "com.apple.coreservices.launchservicesd",
        "com.apple.tccd",
        "com.apple.tccd.system",
    ];

    /// The places the profile names, each a real path.
    pub struct Places {
        pub home: String,
        /// This app's bundle, or the folder of a binary run outside one.
        pub app: String,
        pub work: String,
        pub temp: String,
        pub cache: String,
    }

    fn real(path: &Path) -> Option<String> {
        let real = std::fs::canonicalize(path).ok()?;
        real.to_str().map(str::to_owned)
    }

    /// The home folder, from the password database since the environment
    /// was cleared.
    fn home() -> Option<String> {
        // SAFETY: getpwuid's record is read and copied at once, before any
        // other call could reuse it; this process has one thread here.
        let dir = unsafe {
            let entry = libc::getpwuid(libc::getuid());
            if entry.is_null() || (*entry).pw_dir.is_null() {
                return None;
            }
            CStr::from_ptr((*entry).pw_dir).to_str().ok()?.to_owned()
        };
        real(Path::new(&dir))
    }

    /// The per-user folder `name` names (`_CS_DARWIN_USER_TEMP_DIR` and the like).
    fn darwin_dir(name: libc::c_int) -> Option<String> {
        let mut buf = vec![0u8; libc::PATH_MAX as usize];
        // SAFETY: confstr writes at most `buf.len()` bytes, NUL-terminated.
        let length = unsafe { libc::confstr(name, buf.as_mut_ptr().cast(), buf.len()) };
        if length == 0 || length > buf.len() {
            return None;
        }
        let dir = CStr::from_bytes_until_nul(&buf).ok()?.to_str().ok()?;
        real(Path::new(dir))
    }

    /// This app's bundle (the `.app` folder), else the folder its binary is in.
    fn app() -> Option<String> {
        let exe = std::fs::canonicalize(std::env::current_exe().ok()?).ok()?;
        let bundle = exe
            .ancestors()
            .find(|dir| dir.extension().is_some_and(|ext| ext == "app"));
        real(bundle.or_else(|| exe.parent())?)
    }

    pub fn places(work: &Path) -> Option<Places> {
        Some(Places {
            home: home()?,
            app: app()?,
            work: real(work)?,
            temp: darwin_dir(libc::_CS_DARWIN_USER_TEMP_DIR)?,
            cache: darwin_dir(libc::_CS_DARWIN_USER_CACHE_DIR)?,
        })
    }

    /// The profile: everything allowed but the network, starting programs,
    /// the shut services, writing outside the working, temporary and cache
    /// folders, and the home folder, bar its fonts, this app and the working
    /// folder.
    ///
    /// Later rules win over earlier ones. WebKit's network process and
    /// Quick Look's own are services this profile does not reach.
    pub fn profile(places: &Places) -> Option<String> {
        let Places {
            home,
            app,
            work,
            temp,
            cache,
        } = places;
        if [home, app, work, temp, cache]
            .iter()
            .any(|path| path.is_empty() || path.contains(['"', '\\']))
        {
            return None;
        }
        let services: String = SHUT_SERVICES
            .iter()
            .map(|name| format!(" (global-name \"{name}\")"))
            .collect();
        Some(format!(
            "(version 1)(allow default)(deny network*)(deny process-fork)(deny process-exec*)\
             (deny file-write*)\
             (allow file-write* (subpath \"{temp}\") (subpath \"{cache}\") (subpath \"/dev\"))\
             (deny file-read* file-write* (subpath \"{home}\"))\
             (allow file-read* (subpath \"{home}/Library/Fonts\") (subpath \"{app}\"))\
             (allow file-read* file-write* (subpath \"{work}\"))\
             (deny mach-lookup{services})"
        ))
    }

    /// Confines this process; false when it could not be.
    pub fn confine(work: &Path) -> bool {
        let Some(profile) = places(work).as_ref().and_then(profile) else {
            return false;
        };
        let Ok(profile) = CString::new(profile) else {
            return false;
        };
        let mut error: *mut c_char = std::ptr::null_mut();
        // SAFETY: the profile is NUL-terminated and outlives the call; the
        // error buffer is freed with the matching call.
        unsafe {
            let code = sandbox_init(profile.as_ptr(), 0, &mut error);
            if !error.is_null() {
                sandbox_free_error(error);
            }
            code == 0
        }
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
                lines: lines(picture.lines),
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

    /// The renderer's lines, `[x, y, w, h, text]` as fractions, kept as the
    /// PDF renderer keeps them; anything else is skipped.
    fn lines(json: &str) -> Vec<super::super::Line> {
        let raw: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
        keep_lines(raw.iter().filter_map(|line| {
            let [x, y, w, h, text] = line.as_array()?.as_slice() else {
                return None;
            };
            let at = [x.as_f64()?, y.as_f64()?, w.as_f64()?, h.as_f64()?];
            Some((at, text.as_str()?.to_owned()))
        }))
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

    #[cfg(test)]
    mod tests {
        use super::super::super::drawn::Element;
        use super::*;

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

        fn places(home: &str) -> Places {
            Places {
                home: home.into(),
                app: "/Applications/Wis.app".into(),
                work: "/private/var/folders/x/T/wis-slides-1".into(),
                temp: "/private/var/folders/x/T".into(),
                cache: "/private/var/folders/x/C".into(),
            }
        }

        #[test]
        fn the_profile_names_its_places_and_refuses_odd_ones() {
            let made = profile(&places("/Users/someone")).unwrap();
            assert!(made.contains(r#"(deny file-read* file-write* (subpath "/Users/someone"))"#));
            assert!(made.contains(
                r#"(allow file-read* (subpath "/Users/someone/Library/Fonts") (subpath "/Applications/Wis.app"))"#
            ));
            assert!(made.contains(r#"(allow file-read* file-write* (subpath "/private/var/folders/x/T/wis-slides-1"))"#));
            assert!(made.contains("(deny network*)") && made.contains("com.apple.SecurityServer"));
            assert!(made.find("(deny file-write*)") < made.find("(allow file-write*"));
            assert_eq!(profile(&places(r#"/Users/a"b"#)), None);
            assert_eq!(profile(&places(r"/Users/a\b")), None);
            assert_eq!(profile(&places("")), None);
        }

        #[test]
        fn this_app_and_the_per_user_folders_are_found() {
            let work = std::env::temp_dir();
            let found = super::places(&work).unwrap();
            assert!(
                found.temp.starts_with("/private/var/folders/")
                    && found.cache.starts_with("/private/var/folders/")
            );
            assert!(!found.app.is_empty() && !found.home.is_empty());
        }
    }
}
