//! How the Quick Look renderer confines itself: everything allowed but the
//! network, starting programs, a few services, writing outside its own
//! folders, and reading the home folder bar its fonts.

use std::ffi::{c_char, CStr, CString};
use std::path::Path;

extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, errorbuf: *mut *mut c_char) -> i32;
    fn sandbox_free_error(errorbuf: *mut c_char);
}

/// The services Quick Look and WebKit never need from this process.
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
struct Places {
    home: String,
    /// This app's bundle, or the folder of a binary run outside one.
    app: String,
    work: String,
    temp: String,
    cache: String,
}

fn real(path: &Path) -> Option<String> {
    let real = std::fs::canonicalize(path).ok()?;
    real.to_str().map(str::to_owned)
}

/// The home folder, from the password database.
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

fn places(work: &Path) -> Option<Places> {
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
fn profile(places: &Places) -> Option<String> {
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
pub(super) fn confine(work: &Path) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(made.contains(
            r#"(allow file-read* file-write* (subpath "/private/var/folders/x/T/wis-slides-1"))"#
        ));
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
