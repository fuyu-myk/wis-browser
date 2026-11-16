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
    drop(bytes);

    let mut delivery = native::Delivery::new(notes);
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
    ) -> bool;

    extern "C" {
        fn wis_slides_render(
            file: *const c_char,
            work: *const c_char,
            max: usize,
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
        sent: usize,
        /// Slides the file shows, past those drawn.
        shown: usize,
        failed: bool,
    }

    impl Delivery {
        pub fn new(notes: Option<Notes>) -> Self {
            Self {
                notes,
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

        fn page(&mut self, at: usize, count: usize, picture: Picture) -> Emitted {
            self.shown = count;
            let notes = self
                .notes
                .as_mut()
                .filter(|notes| notes.shown == count)
                .and_then(|notes| notes.notes.get_mut(at)?.take());
            let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
            Emitted::Page {
                w: picture.w,
                h: picture.h,
                full: encode(picture.full),
                small: encode(picture.small),
                lines: lines(picture.lines),
                notes,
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
        // SAFETY: both paths are NUL-terminated and outlive the call, which
        // returns only once the renderer is done with `delivery`.
        Some(unsafe {
            wis_slides_render(
                file.as_ptr(),
                work.as_ptr(),
                max,
                deliver,
                std::ptr::from_mut(delivery).cast(),
            )
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn notes_go_with_their_slide_only_when_the_counts_agree() {
            let picture = || Picture {
                w: 2,
                h: 1,
                full: b"f",
                small: b"s",
                lines: r#"[[0.1, 0.2, 0.3, 0.04, "Hello"], [1, "bad"], "junk"]"#,
            };
            let notes = Some(Notes {
                shown: 2,
                notes: vec![Some("First".to_owned()), None],
            });
            let mut delivery = Delivery::new(notes);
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
