//! Workspace hardening WebKit only reads from the configuration a webview is
//! created with: Lockdown Mode (macOS 14+), fingerprinting protection
//! (macOS 13.3+), and no WebRTC behind Tor or SOCKS, since WebRTC's sockets
//! skip the proxy. Each creation marks its label first and the configuration
//! hook, which runs later on the main thread, reads the mark. Every creation
//! sets or clears its label's mark, so the latest creation's intent wins.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use tauri::{AppHandle, Emitter, State};
use wis_core::{
    BrowserState, Container, ContainerId, PrivacyMode, TabId, WisError, WisResult, WorkspaceId,
};

use crate::state::AppState;

/// Tabs to rebuild through the sleep path.
pub const REBUILD_TABS_EVENT: &str = "wis-rebuild-tabs";
/// Hides the Peek overlay in the focused window.
const PEEK_CLOSE_EVENT: &str = "wis-peek-close";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hardening {
    pub lockdown: bool,
    pub fingerprinting: bool,
    /// The workspace routes through an upstream proxy WebRTC would skip.
    pub no_webrtc: bool,
}

impl Hardening {
    pub fn of(container: &Container) -> Self {
        if !cfg!(target_os = "macos") {
            return Self::default();
        }
        Self {
            lockdown: container.lockdown,
            fingerprinting: container.privacy_mode != PrivacyMode::Permissive,
            no_webrtc: container.upstream_proxy.is_some(),
        }
    }
}

static MARKED: LazyLock<Mutex<HashMap<String, Hardening>>> = LazyLock::new(Default::default);

fn marked() -> MutexGuard<'static, HashMap<String, Hardening>> {
    MARKED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Read right before creating, after the creation's last await, for the
/// container whose store the webview takes.
pub async fn wanted(state: &AppState, container: ContainerId) -> Hardening {
    state
        .browser
        .lock()
        .await
        .container(container)
        .map_or_else(|_| Hardening::default(), Hardening::of)
}

/// Before creating the webview labelled `label`.
pub fn mark(label: &str, hardening: Hardening) {
    if hardening == Hardening::default() {
        marked().remove(label);
    } else {
        marked().insert(label.to_owned(), hardening);
    }
}

/// For a label no later creation will reuse.
pub fn forget(label: &str) {
    marked().remove(label);
}

fn marked_for(label: &str) -> Hardening {
    marked().get(label).copied().unwrap_or_default()
}

/// For the configuration hook.
///
/// # Safety
///
/// Main thread only, with the configuration the webview is about to be
/// created from.
#[cfg(target_os = "macos")]
pub unsafe fn apply(label: &str, config: &objc2_web_kit::WKWebViewConfiguration) {
    let hardening = marked_for(label);
    if hardening == Hardening::default() {
        return;
    }
    let preferences = config.defaultWebpagePreferences();
    if hardening.lockdown {
        preferences.setLockdownModeEnabled(true);
    }
    if hardening.fingerprinting {
        let raw = objc2_06::rc::Retained::as_ptr(&preferences) as *mut objc2::runtime::AnyObject;
        crate::protection::site_protection::imp::set_fingerprinting_protection(raw, true);
    }
    if hardening.no_webrtc {
        use crate::platform::webkit_features::{disable, PEER_CONNECTIONS};

        if !disable(&config.preferences(), &[PEER_CONNECTIONS]).is_empty() {
            log::error!("WebKit feature {PEER_CONNECTIONS} is gone; {label} keeps WebRTC");
        }
    }
}

/// The workspaces sharing a container.
pub fn linked(state: &BrowserState, container: ContainerId) -> Vec<WorkspaceId> {
    state.workspaces_in(container).map(|w| w.id).collect()
}

/// The workspaces' tabs with a page in a webview of their own, `blob:` and
/// `data:` ones included; canvases keep their own configuration.
pub fn web_pages(state: &BrowserState, workspaces: &[WorkspaceId]) -> Vec<TabId> {
    state
        .tabs
        .iter()
        .filter(|tab| workspaces.contains(&tab.workspace_id))
        .filter(|tab| !crate::commands::is_chrome_url(tab.url.as_str()))
        .filter(|tab| !crate::canvas::page::is_canvas_url(&tab.url))
        .map(|tab| tab.id)
        .collect()
}

/// Closes the workspaces' Peek and widget panels, which reopen under the new
/// hardening, and every engine popup, which cannot be traced to a workspace,
/// and rebuilds their open pages. A container no workspace uses has none.
pub fn rebuild_workspaces(
    app: &AppHandle,
    state: &AppState,
    workspaces: &[WorkspaceId],
    pages: Vec<TabId>,
) {
    if workspaces.is_empty() {
        return;
    }

    crate::chrome::popup::close_all(app);
    let windows: Vec<String> = state
        .window_workspaces
        .lock()
        .expect("window_workspaces poisoned")
        .iter()
        .filter(|(_, ws)| workspaces.contains(ws))
        .map(|(label, _)| label.clone())
        .collect();
    for window in &windows {
        crate::chrome::widget_panel::close_window_panels(app, window);
        crate::chrome::hover_guard::set_window_tabs_suppressed(window, false);
        if let Err(err) = crate::chrome::peek::close_window_peek(app, window) {
            log::warn!("{err}");
        }
    }

    if !windows.is_empty() {
        if let Err(err) = app.emit(PEEK_CLOSE_EVENT, ()) {
            log::warn!("peek close event failed: {err}");
        }
    }
    if !pages.is_empty() {
        if let Err(err) = app.emit(REBUILD_TABS_EVENT, pages) {
            log::warn!("hardening rebuild event failed: {err}");
        }
    }
}

/// Switches a container's Lockdown Mode and rebuilds its workspaces under
/// the new mode.
#[tauri::command]
pub async fn set_container_lockdown(
    app: AppHandle,
    state: State<'_, AppState>,
    id: ContainerId,
    enabled: bool,
) -> WisResult<Container> {
    if !cfg!(target_os = "macos") {
        return Err(WisError::InvalidInput {
            message: "Lockdown Mode needs macOS".into(),
        });
    }

    let (container, changed, linked, pages) = crate::commands::mutate(&app, &state, |s| {
        let changed = s.container(id)?.lockdown != enabled;
        let next = s.with_container_lockdown(id, enabled)?;
        let container = next.container(id)?.clone();
        let linked = linked(&next, container.id);
        let pages = web_pages(&next, &linked);
        Ok((next, (container, changed, linked, pages)))
    })
    .await?;
    if changed {
        rebuild_workspaces(&app, &state, &linked, pages);
    }

    Ok(container)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use wis_core::UpstreamProxy;

    const LOCKDOWN: Hardening = Hardening {
        lockdown: true,
        fingerprinting: false,
        no_webrtc: false,
    };

    #[test]
    fn a_marked_label_stays_marked_until_a_creation_clears_it() {
        let label = "tab-00000000-0000-4000-8000-00000000lock";
        mark(label, LOCKDOWN);
        assert_eq!(marked_for(label), LOCKDOWN);
        assert_eq!(marked_for(label), LOCKDOWN);
        mark(label, Hardening::default());
        assert_eq!(marked_for(label), Hardening::default());
    }

    #[test]
    fn a_one_off_label_can_be_forgotten() {
        let label = "wis-fetch-00000000-0000-4000-8000-000000000001";
        mark(label, LOCKDOWN);
        forget(label);
        assert_eq!(marked_for(label), Hardening::default());
    }

    #[test]
    fn every_privacy_mode_but_permissive_resists_fingerprinting() {
        let workspace = Container::own(WorkspaceId::new(), "w", false, PrivacyMode::Balanced);
        let resists = |mode| Hardening::of(&workspace.with_privacy_mode(mode)).fingerprinting;
        assert!(resists(PrivacyMode::Strict));
        assert!(resists(PrivacyMode::Balanced));
        assert!(!resists(PrivacyMode::Permissive));
    }

    #[test]
    fn every_page_with_its_own_webview_is_rebuilt() {
        let base = BrowserState::new_with_defaults();
        let ws = base.active_workspace_id;
        let tab = |url: &str| wis_core::Tab::new(ws, url::Url::parse(url).unwrap());
        let pages = [
            tab("https://example.com/"),
            tab("blob:https://example.com/0f3c2a1e"),
            tab("data:text/html,x"),
            tab("file:///tmp/a.html"),
        ];
        let skipped = [tab("about:blank"), tab("wis-canvas://board/x")];
        let state = BrowserState {
            tabs: pages.iter().chain(&skipped).cloned().collect(),
            ..base
        };
        let ids: Vec<TabId> = pages.iter().map(|t| t.id).collect();
        assert_eq!(web_pages(&state, &[ws]), ids);
    }

    #[test]
    fn a_container_no_workspace_uses_has_nothing_to_rebuild() {
        let (state, alone) = BrowserState::new_with_defaults().with_new_container("Alone");
        let workspaces = linked(&state, alone.id);
        assert!(workspaces.is_empty());
        assert!(web_pages(&state, &workspaces).is_empty());
    }

    #[test]
    fn a_container_s_pages_are_its_workspaces_pages() {
        let (base, work) = BrowserState::new_with_defaults()
            .with_new_workspace("Work".into(), wis_core::AccentColor::Mint);
        let (base, other) = base.with_new_workspace("Other".into(), wis_core::AccentColor::Rose);
        let (base, _) = base.with_new_container_for(other.id).expect("own");
        let home = base.active_workspace_id;
        let tab = |ws, url: &str| wis_core::Tab::new(ws, url::Url::parse(url).unwrap());
        let (a, b, c) = (
            tab(home, "https://a.test/"),
            tab(work.id, "https://b.test/"),
            tab(other.id, "https://c.test/"),
        );
        let state = BrowserState {
            tabs: vec![a.clone(), b.clone(), c],
            ..base
        };

        let shared = linked(&state, wis_core::GLOBAL_CONTAINER_ID);
        assert_eq!(shared, [home, work.id]);
        assert_eq!(web_pages(&state, &shared), [a.id, b.id]);
    }

    #[test]
    fn a_proxied_workspace_has_no_webrtc() {
        let workspace = Container::own(WorkspaceId::new(), "w", false, PrivacyMode::Balanced);
        let socks = UpstreamProxy::Socks5 {
            host: "127.0.0.1".into(),
            port: 1080,
        };
        assert!(!Hardening::of(&workspace).no_webrtc);
        assert!(Hardening::of(&workspace.with_upstream_proxy(Some(UpstreamProxy::Tor))).no_webrtc);
        assert!(Hardening::of(&workspace.with_upstream_proxy(Some(socks))).no_webrtc);
    }

    #[test]
    fn lockdown_follows_the_workspace_switch() {
        let workspace = Container::own(WorkspaceId::new(), "w", false, PrivacyMode::Balanced);
        assert!(!Hardening::of(&workspace).lockdown);
        assert!(Hardening::of(&workspace.with_lockdown(true)).lockdown);
    }
}
