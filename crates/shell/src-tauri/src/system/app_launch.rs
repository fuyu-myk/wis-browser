//! Custom-scheme "open in app" interception + prompt.
//!
//! The policy seams cancel these navigations and route them here:
//! a remembered `"<scheme>|<site>"` decision launches or drops
//! immediately; anything else raises the `wis-app-launch-request` prompt
//! overlay, answered by [`app_launch_decide`]. Tab navigations enter through
//! the tab builder's `on_navigation`/`on_new_window` hooks; macOS popup
//! redirects enter through the navigation delegate `popup_chrome` installs,
//! Linux ones through wry's popup navigation hook.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Url};
use wis_core::sites::domain::site_url;
use wis_core::{TabId, WisResult};

use crate::state::AppState;

static APP: OnceLock<AppHandle> = OnceLock::new();

/// Event raised when a custom-scheme navigation needs the user's decision,
/// showing the open-in-app prompt overlay.
const APP_LAUNCH_REQUEST_EVENT: &str = "wis-app-launch-request";

/// Most distinct launches awaiting a decision at once.
const MAX_PENDING: usize = 8;

/// Record the app handle so the popup navigation delegate can reach
/// [`AppState`] and emit.
pub fn set_app_handle(app: AppHandle) {
    let _ = APP.set(app);
}

/// A cancelled navigation awaiting the user's decision in the prompt overlay.
pub struct PendingAppLaunch {
    pub url: Url,
    /// Remember-key: `"<scheme>|<initiator host>"`, or `None` when no site is
    /// known.
    pub key: Option<String>,
    /// The window whose chrome shows the prompt.
    pub window: String,
}

impl PendingAppLaunch {
    /// Whether a new launch in `window` re-raises this prompt instead of
    /// adding one.
    fn joins(&self, key: Option<&str>, url: &Url, window: &str) -> bool {
        self.window == window && self.key.as_deref() == key && (key.is_some() || self.url == *url)
    }
}

/// Drops the prompts that were in `window`.
fn drop_in(pending: &mut HashMap<u64, PendingAppLaunch>, window: &str) {
    pending.retain(|_, p| p.window != window);
}

/// Drops the launches waiting in `window`, which has closed.
pub fn drop_pending_in(app: &AppHandle, window: &str) {
    drop_in(
        &mut app
            .state::<AppState>()
            .pending_app_launch
            .lock()
            .expect("pending_app_launch poisoned"),
        window,
    );
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct AppLaunchRequest {
    request_id: u64,
    /// The window whose chrome shows the prompt.
    window: String,
    url: String,
    scheme: String,
    initiator_host: Option<String>,
    app_name: Option<String>,
    has_handler: bool,
}

/// True when `url` should be cancelled in the engine and offered as an app
/// handoff instead.
pub fn should_intercept(url: &Url) -> bool {
    wis_core::navigation::app_launch::is_app_scheme(url.scheme())
}

/// Intake for tab-originated navigations: resolves the initiating site from
/// tab state off the policy callback, then defers to [`intake`].
pub fn intake_from_tab(app: &AppHandle, tab_id: TabId, url: Url) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let initiator_host = {
            let browser = state.browser.lock().await;
            browser
                .tab(tab_id)
                .ok()
                .and_then(|t| site_url(&t.url)?.host_str().map(str::to_string))
        };

        let window = window_of(&app, &format!("tab-{}", tab_id.as_uuid()));
        intake(&app, window, initiator_host, url);
    });
}

/// Intake for label-addressed webviews with no tab (Peek, widget panels):
/// resolves the initiating site from the webview's committed URL off the
/// policy callback, then defers to [`intake`].
pub fn intake_from_webview(app: &AppHandle, label: String, url: Url) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let initiator_host = app
            .webviews()
            .get(&label)
            .and_then(|wv| wv.url().ok())
            .and_then(|u| site_url(&u)?.host_str().map(str::to_string));
        intake(&app, window_of(&app, &label), initiator_host, url);
    });
}

/// [`intake`] through the startup-recorded app handle, for native callbacks
/// with no handle in scope. Deferred off the caller's thread: the delegate
/// runs on the main thread, and `intake` may do a Launch Services lookup or
/// spawn a process.
pub fn intake_global(initiator_host: Option<String>, url: Url) {
    if let Some(app) = APP.get() {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            intake(&app, popup_window(&app), initiator_host, url);
        });
    }
}

/// The window holding the webview labelled `label`.
fn window_of(app: &AppHandle, label: &str) -> Option<String> {
    app.webviews()
        .get(label)
        .map(|webview| webview.window().label().to_string())
}

/// A browser window, whose chrome shows the prompt.
fn is_browser_window(label: &str) -> bool {
    label == "main" || label.starts_with("win-")
}

/// The browser window focused last. A popup takes focus from its opener, so
/// this stays set while the popup is in front.
static LAST_BROWSER_WINDOW: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Notes a browser window taking focus.
pub(crate) fn window_focused(label: &str, focused: bool) {
    if focused && is_browser_window(label) {
        *LAST_BROWSER_WINDOW
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(label.to_owned());
    }
}

/// Where an engine popup's launch is asked about, as no webview label places
/// the popup: the browser window focused last while it is open, else the only
/// one open.
fn popup_window(app: &AppHandle) -> Option<String> {
    let recent = LAST_BROWSER_WINDOW
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let open: Vec<String> = app.windows().into_keys().collect();
    popup_window_of(recent.as_deref(), &open)
}

fn popup_window_of(recent: Option<&str>, open: &[String]) -> Option<String> {
    let mut browsers = open.iter().filter(|label| is_browser_window(label));
    if let Some(recent) = recent.filter(|recent| browsers.clone().any(|label| label == recent)) {
        return Some(recent.to_owned());
    }
    match (browsers.next(), browsers.next()) {
        (Some(only), None) => Some(only.clone()),
        _ => None,
    }
}

/// Hand each app link a popup wry opened itself navigates to over to
/// [`intake`], as the macOS popup navigation delegate does.
#[cfg(target_os = "linux")]
pub fn install_popup_hook() {
    wry::set_popup_navigation_hook(Box::new(|target| {
        let Some(url) = Url::parse(target).ok().filter(should_intercept) else {
            return true;
        };
        intake_global(None, url);
        false
    }));
}

/// The key a launch's decision is saved under, or `None` when no site sent it.
fn remember_key(scheme: &str, initiator_host: Option<&str>) -> Option<String> {
    initiator_host
        .filter(|host| !host.is_empty())
        .map(|host| wis_core::navigation::app_launch::permission_key(scheme, host))
}

/// Decide a cancelled custom-scheme navigation: a remembered decision launches
/// or drops immediately, otherwise the prompt overlay is raised.
/// `initiator_host` is the site that triggered the launch; `None` when unknown,
/// which always prompts and is never remembered. One prompt per remember-key
/// is in flight at a time. The prompt shows in `window`; with none, the launch
/// is dropped.
pub fn intake(app: &AppHandle, window: Option<String>, initiator_host: Option<String>, url: Url) {
    let scheme = url.scheme().to_string();
    if !wis_core::navigation::app_launch::is_app_scheme(&scheme) {
        return;
    }

    let state = app.state::<AppState>();
    let key = remember_key(&scheme, initiator_host.as_deref());

    let remembered = key.as_ref().and_then(|key| {
        state
            .app_launch_permissions
            .read()
            .expect("app_launch_permissions poisoned")
            .get(key)
            .copied()
    });
    match remembered {
        Some(true) => {
            if let Err(err) = launch(&url) {
                log::warn!("remembered app launch for {scheme} failed: {err}");
            }
            return;
        }
        Some(false) => return,
        None => {}
    }

    let Some(window) = window else {
        log::warn!("app launch for {scheme} not offered: no window to ask in");
        return;
    };

    let (app_name, has_handler) = handler_app(&url);

    let (request_id, shown) = {
        let mut pending = state
            .pending_app_launch
            .lock()
            .expect("pending_app_launch poisoned");
        let in_flight = pending
            .iter()
            .find(|(_, p)| p.joins(key.as_deref(), &url, &window))
            .map(|(id, p)| (*id, p.url.to_string()));
        match in_flight {
            Some(found) => found,
            None => {
                // Distinct pending prompt cap.
                if pending.len() >= MAX_PENDING {
                    return;
                }

                let id = state
                    .app_launch_seq
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                pending.insert(
                    id,
                    PendingAppLaunch {
                        url: url.clone(),
                        key,
                        window: window.clone(),
                    },
                );

                (id, url.to_string())
            }
        }
    };

    let _ = app.emit(
        APP_LAUNCH_REQUEST_EVENT,
        AppLaunchRequest {
            request_id,
            window,
            url: shown,
            scheme,
            initiator_host,
            app_name,
            has_handler,
        },
    );
}

/// Resolve a prompted app launch. Stale ids are a no-op. A remembered
/// decision is mirrored here immediately. Non-remembered decisions
/// prompt again.
#[tauri::command]
pub async fn app_launch_decide(
    state: tauri::State<'_, AppState>,
    request_id: u64,
    granted: bool,
    remember: bool,
) -> WisResult<()> {
    let Some(pending) = state
        .pending_app_launch
        .lock()
        .expect("pending_app_launch poisoned")
        .remove(&request_id)
    else {
        return Ok(());
    };

    if let Some(key) = pending.key.filter(|_| remember) {
        state
            .app_launch_permissions
            .write()
            .expect("app_launch_permissions poisoned")
            .insert(key, granted);
    }
    if granted {
        launch(&pending.url)?;
    }

    Ok(())
}

/// Hand `url` to the OS-registered application. Callers have already vetted
/// the scheme through `is_app_scheme`.
fn launch(url: &Url) -> WisResult<()> {
    imp_launch(url)
}

#[cfg(target_os = "macos")]
fn imp_launch(url: &Url) -> WisResult<()> {
    let mut cmd = std::process::Command::new("open");
    cmd.arg(url.as_str());
    cmd.spawn()
        .map(reap_detached)
        .map_err(|err| wis_core::WisError::InvalidInput {
            message: format!("failed to open the app for {}: {err}", url.scheme()),
        })
}

/// Wait on the helper child off-thread; a dropped `Child` is never reaped
/// and would linger as a zombie per launch.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn reap_detached(mut child: std::process::Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

#[cfg(windows)]
fn imp_launch(url: &Url) -> WisResult<()> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let url_w = HSTRING::from(url.as_str());
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(url_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 are success.
    if result.0 as usize > 32 {
        Ok(())
    } else {
        Err(wis_core::WisError::InvalidInput {
            message: format!("no app could open a {} link", url.scheme()),
        })
    }
}

#[cfg(target_os = "linux")]
fn imp_launch(url: &Url) -> WisResult<()> {
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(url.as_str());
    cmd.spawn()
        .map(reap_detached)
        .map_err(|err| wis_core::WisError::InvalidInput {
            message: format!("failed to open the app for {}: {err}", url.scheme()),
        })
}

/// The display name of the app the OS would launch for `url`, plus whether
/// one is registered at all.
fn handler_app(url: &Url) -> (Option<String>, bool) {
    #[cfg(target_os = "macos")]
    {
        imp::handler_app(url)
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = url;
        (None, true)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{CStr, CString};
    use std::os::raw::c_char;

    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    /// Launch Services lookup mirroring `external::default_browser_is_wis`;
    /// `displayNameAtPath` yields the localized name without the `.app` suffix.
    pub(super) fn handler_app(url: &tauri::Url) -> (Option<String>, bool) {
        let Ok(c_url) = CString::new(url.as_str()) else {
            return (None, false);
        };

        objc2::rc::autoreleasepool(|_| unsafe {
            let url_string: *mut AnyObject =
                msg_send![objc2::class!(NSString), stringWithUTF8String: c_url.as_ptr()];
            if url_string.is_null() {
                return (None, false);
            }
            let nsurl: *mut AnyObject = msg_send![objc2::class!(NSURL), URLWithString: url_string];
            if nsurl.is_null() {
                return (None, false);
            }
            let workspace: *mut AnyObject = msg_send![objc2::class!(NSWorkspace), sharedWorkspace];
            if workspace.is_null() {
                return (None, false);
            }
            let app_url: *mut AnyObject = msg_send![workspace, URLForApplicationToOpenURL: nsurl];
            if app_url.is_null() {
                return (None, false);
            }

            let path: *mut AnyObject = msg_send![app_url, path];
            if path.is_null() {
                return (None, true);
            }
            let fm: *mut AnyObject = msg_send![objc2::class!(NSFileManager), defaultManager];
            if fm.is_null() {
                return (None, true);
            }
            let name: *mut AnyObject = msg_send![fm, displayNameAtPath: path];
            if name.is_null() {
                return (None, true);
            }
            let utf8: *const c_char = msg_send![name, UTF8String];
            if utf8.is_null() {
                return (None, true);
            }

            (
                Some(CStr::from_ptr(utf8).to_string_lossy().into_owned()),
                true,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_is_remembered_against_the_site_that_sent_it() {
        assert_eq!(
            remember_key("zoommtg", Some("zoom.us")).as_deref(),
            Some("zoommtg|zoom.us")
        );
    }

    fn pending(url: &str, key: Option<&str>) -> PendingAppLaunch {
        PendingAppLaunch {
            url: Url::parse(url).unwrap(),
            key: key.map(str::to_string),
            window: "main".into(),
        }
    }

    #[test]
    fn a_launch_joins_only_a_prompt_in_its_own_window() {
        let waiting = pending("zoommtg://zoom.us/join?confno=1", Some("zoommtg|zoom.us"));
        let next = Url::parse("zoommtg://zoom.us/join?confno=2").unwrap();
        assert!(waiting.joins(Some("zoommtg|zoom.us"), &next, "main"));
        assert!(!waiting.joins(Some("zoommtg|zoom.us"), &next, "win-2"));
    }

    #[test]
    fn a_closed_window_s_launch_prompts_go_with_it() {
        let mut waiting = std::collections::HashMap::from([
            (1, pending("zoommtg://zoom.us/join?confno=1", None)),
            (
                2,
                PendingAppLaunch {
                    window: "win-2".into(),
                    ..pending("zoommtg://zoom.us/join?confno=2", None)
                },
            ),
        ]);
        drop_in(&mut waiting, "main");
        assert_eq!(waiting.keys().copied().collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn a_site_joins_its_own_prompt_for_that_scheme() {
        let waiting = pending("zoommtg://zoom.us/join?confno=1", Some("zoommtg|zoom.us"));
        let next = Url::parse("zoommtg://zoom.us/join?confno=2").unwrap();
        assert!(waiting.joins(Some("zoommtg|zoom.us"), &next, "main"));
        assert!(!waiting.joins(Some("zoommtg|example.com"), &next, "main"));
        assert!(!waiting.joins(None, &next, "main"));
    }

    #[test]
    fn a_launch_from_no_known_site_joins_only_the_same_link() {
        let waiting = pending("zoommtg://zoom.us/join?confno=1", None);
        let same = Url::parse("zoommtg://zoom.us/join?confno=1").unwrap();
        let other = Url::parse("zoommtg://zoom.us/join?confno=2").unwrap();
        assert!(waiting.joins(None, &same, "main"));
        assert!(!waiting.joins(None, &other, "main"));
    }

    #[test]
    fn a_launch_from_no_known_site_is_never_remembered() {
        assert_eq!(remember_key("zoommtg", None), None);
        assert_eq!(remember_key("zoommtg", Some("")), None);
    }

    #[test]
    fn a_prompt_names_the_window_that_shows_it() {
        let request = AppLaunchRequest {
            request_id: 3,
            window: "win-2".into(),
            url: "zoommtg://zoom.us/join".into(),
            scheme: "zoommtg".into(),
            initiator_host: None,
            app_name: None,
            has_handler: false,
        };
        let json = serde_json::to_value(request).unwrap();
        assert_eq!(json["window"], "win-2");
        assert_eq!(json["requestId"], 3);
    }

    #[test]
    fn only_browser_windows_show_the_prompt() {
        assert!(is_browser_window("main"));
        assert!(is_browser_window("win-2"));
        assert!(!is_browser_window("video-popout"));
    }

    #[test]
    fn a_popup_s_launch_asks_in_the_window_last_focused_while_it_is_open() {
        let open = [
            "main".to_owned(),
            "win-2".to_owned(),
            "video-popout".to_owned(),
        ];
        assert_eq!(
            popup_window_of(Some("win-2"), &open).as_deref(),
            Some("win-2")
        );
        assert_eq!(popup_window_of(Some("win-9"), &open), None, "closed since");
        assert_eq!(
            popup_window_of(None, &open),
            None,
            "two could be its opener"
        );
        let alone = ["win-2".to_owned(), "video-popout".to_owned()];
        assert_eq!(popup_window_of(None, &alone).as_deref(), Some("win-2"));
    }
}
