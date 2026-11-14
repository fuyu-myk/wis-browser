//! Browser extensions (macOS 15.4+): installed from a folder or `.zip` after a
//! review, and run in every regular workspace's tabs through WebKit's
//! extension controller. Elsewhere the commands say they are unavailable.

pub mod access;
#[cfg(target_os = "macos")]
mod actions;
#[cfg(target_os = "macos")]
mod adapters;
#[cfg(target_os = "macos")]
mod configuration;
#[cfg(target_os = "macos")]
pub(crate) use configuration::{storage_folder, storage_root};
#[cfg(target_os = "macos")]
mod crx;
#[cfg(target_os = "macos")]
mod grants;
#[cfg(target_os = "macos")]
mod host;
#[cfg(target_os = "macos")]
mod install;
#[cfg(any(target_os = "macos", test))]
mod lifecycle;
pub mod linking;
#[cfg(target_os = "macos")]
mod prompts;
#[cfg(target_os = "macos")]
mod reading;
#[cfg(target_os = "macos")]
mod stage;
pub mod store;
#[cfg(target_os = "macos")]
mod stored;
#[cfg(any(target_os = "macos", test))]
mod window_order;

#[cfg(target_os = "macos")]
pub(crate) use lifecycle::{
    changed_active_tabs, focus, leave, release, release_container, sync_active, tab_changed,
    tab_closed, tab_moved, tab_opened, TabChange,
};
pub mod updates;

use serde::Serialize;
use tauri::{AppHandle, State};
use wis_core::extensions::installed::ExtensionReview;
use wis_core::{WisError, WisResult};

use crate::state::AppState;

/// An extension's toolbar action for the active tab.
#[derive(Debug, Clone, Serialize)]
pub struct ExtensionAction {
    pub id: String,
    pub name: String,
    pub label: String,
    /// Empty when there is no badge.
    pub badge: String,
    pub enabled: bool,
    pub has_options: bool,
    /// A PNG data URL.
    pub icon: Option<String>,
    /// The active tab's host, when the extension runs only on allowed sites
    /// and wants this one.
    pub site: Option<SiteState>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SiteState {
    pub host: String,
    pub allowed: bool,
}

/// An extension copied in and waiting on its review.
#[derive(Debug, Clone, Serialize)]
pub struct StagedExtension {
    pub token: String,
    pub review: ExtensionReview,
}

#[cfg(not(target_os = "macos"))]
fn unavailable() -> WisError {
    WisError::InvalidInput {
        message: "extensions are not available on this platform yet".into(),
    }
}

#[cfg(target_os = "macos")]
fn require_support() -> WisResult<()> {
    if host::supported() {
        Ok(())
    } else {
        Err(WisError::InvalidInput {
            message: "extensions need macOS 15.4 or later".into(),
        })
    }
}

#[tauri::command]
pub fn extensions_supported() -> bool {
    #[cfg(target_os = "macos")]
    return host::supported();
    #[cfg(not(target_os = "macos"))]
    false
}

/// Asks for a folder or `.zip`, copies it in and returns its review; `None`
/// when the panel is cancelled.
#[tauri::command]
pub async fn extension_choose(app: AppHandle) -> WisResult<Option<StagedExtension>> {
    #[cfg(target_os = "macos")]
    {
        require_support()?;
        install::choose(app).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Err(unavailable())
    }
}

#[tauri::command]
pub async fn extension_install(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> WisResult<()> {
    #[cfg(target_os = "macos")]
    {
        require_support()?;
        install::install(app, state, token).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, state, token);
        Err(unavailable())
    }
}

#[tauri::command]
pub async fn extension_discard(token: String) -> WisResult<()> {
    #[cfg(target_os = "macos")]
    return install::discard(token).await;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = token;
        Err(unavailable())
    }
}

#[tauri::command]
pub async fn extension_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> WisResult<()> {
    #[cfg(target_os = "macos")]
    return install::remove(app, state, id).await;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, state, id);
        Err(unavailable())
    }
}

#[tauri::command]
pub async fn extension_set_container(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    container_id: wis_core::ContainerId,
    enabled: bool,
) -> WisResult<()> {
    #[cfg(target_os = "macos")]
    {
        if state
            .browser
            .lock()
            .await
            .container(container_id)?
            .is_private()
        {
            return Err(WisError::InvalidInput {
                message: "a private container runs only what is allowed in private".into(),
            });
        }
        install::change(app, state, move |list| {
            wis_core::extensions::installed::with_container_switch(list, &id, container_id, enabled)
        })
        .await
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, state, id, container_id, enabled);
        Err(unavailable())
    }
}

#[tauri::command]
pub async fn extension_set_pinned(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    pinned: bool,
) -> WisResult<()> {
    #[cfg(target_os = "macos")]
    return install::change(app, state, move |list| {
        wis_core::extensions::installed::with_pinned(list, &id, pinned)
    })
    .await;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, state, id, pinned);
        Err(unavailable())
    }
}

#[tauri::command]
pub async fn extension_set_private(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    allowed: bool,
) -> WisResult<()> {
    #[cfg(target_os = "macos")]
    return install::change(app, state, move |list| {
        wis_core::extensions::installed::with_private_allowed(list, &id, allowed)
    })
    .await;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, state, id, allowed);
        Err(unavailable())
    }
}

/// The actions of the extensions running in the calling window's container,
/// for its workspace's active tab, in installed order.
#[tauri::command]
pub async fn extension_actions(
    app: AppHandle,
    window: tauri::Window,
    state: State<'_, AppState>,
) -> WisResult<Vec<ExtensionAction>> {
    #[cfg(target_os = "macos")]
    {
        if !host::supported() {
            return Ok(Vec::new());
        }
        let Some(workspace) = state.window_workspace(window.label()) else {
            return Ok(Vec::new());
        };
        let (ids, container) = {
            let browser = state.browser.lock().await;
            match browser.container_of(workspace) {
                Ok(c) => (
                    wis_core::extensions::installed::wanted_in(&browser.settings.extensions, c),
                    Some(c.id),
                ),
                Err(_) => (Vec::new(), None),
            }
        };
        let Some(container) = container.filter(|_| !ids.is_empty()) else {
            return Ok(Vec::new());
        };

        let proxy_port = state
            .ensure_container_proxy(container)
            .await
            .map_err(WisError::from)?;
        ensure_host(&app, &state, workspace, container, proxy_port).await;
        on_main(&window, move |_| actions::list(container, workspace, &ids)).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, window, state);
        Ok(Vec::new())
    }
}

/// Runs an extension's action on the active tab; a popup it opens anchors to
/// the button at `x, y, width, height` in window points.
#[tauri::command]
pub async fn extension_run(
    window: tauri::Window,
    state: State<'_, AppState>,
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> WisResult<()> {
    #[cfg(target_os = "macos")]
    {
        require_support()?;
        if !wis_core::extensions::installed::is_extension_id(&id)
            || ![x, y, width, height].iter().all(|n| n.is_finite())
        {
            return Err(WisError::InvalidInput {
                message: "not an extension action".into(),
            });
        }
        let (workspace, container) = window_container(&window, &state).await?;
        let dark = match state.browser.lock().await.settings.theme {
            wis_core::ThemeMode::Dark => Some(true),
            wis_core::ThemeMode::Light => Some(false),
            wis_core::ThemeMode::System => None,
        };
        let rect = (x, y, width, height);
        let ran = on_main(&window, move |window| {
            window
                .ns_view()
                .is_ok_and(|view| actions::run(container, workspace, &id, view, rect, dark))
        })
        .await?;
        if ran {
            Ok(())
        } else {
            Err(WisError::InvalidInput {
                message: "that extension is not running in this container".into(),
            })
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, state, id, x, y, width, height);
        Err(unavailable())
    }
}

/// Closes an extension popup on screen. Names the extension whose popup the
/// click found open or just closed, so its button does not reopen it.
#[tauri::command]
pub async fn extension_dismiss_popup(window: tauri::Window) -> WisResult<Option<String>> {
    #[cfg(target_os = "macos")]
    {
        if !host::supported() {
            return Ok(None);
        }
        on_main(&window, |_| actions::dismiss_popup()).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        Ok(None)
    }
}

#[tauri::command]
pub async fn extension_open_options(
    window: tauri::Window,
    state: State<'_, AppState>,
    id: String,
) -> WisResult<()> {
    #[cfg(target_os = "macos")]
    {
        require_support()?;
        let (_, container) = window_container(&window, &state).await?;
        on_main(&window, move |_| match host::context_of(container, &id) {
            Some(context) => actions::open_options(&context),
            None => Err("turn the extension on in this container to open its options".into()),
        })
        .await?
        .map_err(|message| WisError::InvalidInput { message })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, state, id);
        Err(unavailable())
    }
}

/// The workspace the window shows, and its container.
#[cfg(target_os = "macos")]
async fn window_container(
    window: &tauri::Window,
    state: &AppState,
) -> WisResult<(wis_core::WorkspaceId, wis_core::ContainerId)> {
    let workspace =
        state
            .window_workspace(window.label())
            .ok_or_else(|| WisError::InvalidInput {
                message: "this window has no workspace".into(),
            })?;
    let container = state.browser.lock().await.container_of(workspace)?.id;
    Ok((workspace, container))
}

/// Runs `work` on the main thread with the window, and waits for its answer.
#[cfg(target_os = "macos")]
async fn on_main<T: Send + 'static>(
    window: &tauri::Window,
    work: impl FnOnce(&tauri::Window) -> T + Send + 'static,
) -> WisResult<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let target = window.clone();
    window
        .run_on_main_thread(move || {
            let _ = tx.send(work(&target));
        })
        .map_err(|err| WisError::InvalidInput {
            message: format!("run_on_main_thread: {err}"),
        })?;
    rx.await.map_err(|_| WisError::InvalidInput {
        message: "the main thread dropped the request".into(),
    })
}

/// The extensions that run in each container, by id.
#[cfg(target_os = "macos")]
fn wanted_by_container(
    state: &wis_core::state::BrowserState,
) -> std::collections::HashMap<wis_core::ContainerId, Vec<String>> {
    state
        .containers
        .iter()
        .map(|c| {
            (
                c.id,
                wis_core::extensions::installed::wanted_in(&state.settings.extensions, c),
            )
        })
        .collect()
}

#[cfg(target_os = "macos")]
type Builder = tauri::webview::WebviewBuilder<tauri::Wry>;

/// Tells each window which tabs to rebuild after the installed extensions
/// change, with the session each had.
#[cfg(target_os = "macos")]
pub const EXTENSIONS_CHANGED_EVENT: &str = "wis-extensions-changed";

/// Tabs to rebuild when the installed extensions change: the web pages of
/// the containers whose set of running extensions changed.
#[cfg(any(target_os = "macos", test))]
fn rebuild_targets(
    before: &[wis_core::extensions::installed::InstalledExtension],
    state: &wis_core::state::BrowserState,
) -> Vec<wis_core::TabId> {
    use wis_core::extensions::installed::wanted_in;
    let changed: std::collections::HashSet<_> = state
        .containers
        .iter()
        .filter(|c| wanted_in(before, c) != wanted_in(&state.settings.extensions, c))
        .map(|c| c.id)
        .collect();
    state
        .tabs
        .iter()
        .filter(|t| {
            state
                .container_of(t.workspace_id)
                .is_ok_and(|c| changed.contains(&c.id))
        })
        .filter(|t| matches!(t.url.scheme(), "http" | "https"))
        .map(|t| t.id)
        .collect()
}

#[cfg(any(target_os = "macos", test))]
fn tab_label(id: wis_core::TabId) -> String {
    format!("tab-{}", id.as_uuid())
}

/// Starts the extensions that run in the workspace's container, unless they
/// are running; true once they have loaded or are still loading.
#[cfg(target_os = "macos")]
async fn ensure_host(
    app: &AppHandle,
    state: &AppState,
    workspace: wis_core::WorkspaceId,
    container: wis_core::ContainerId,
    proxy_port: u16,
) -> bool {
    if !host::supported() {
        return false;
    }

    let found = {
        let browser = state.browser.lock().await;
        match (browser.workspace(workspace), browser.container(container)) {
            (Ok(w), Ok(c)) => Some((
                wis_core::extensions::installed::wanted_in(&browser.settings.extensions, c),
                c.is_private(),
                w.active_tab_id.map(tab_label),
                access::access_by_extension(&browser.settings.extensions),
            )),
            _ => None,
        }
    };
    let Some((wanted, private, active, grants)) = found else {
        return false;
    };
    if wanted.is_empty() {
        return false;
    }
    let Some(dir) = install::extensions_path(app) else {
        return false;
    };
    if !private {
        state
            .restored_cookies
            .once(container, || {
                crate::data::cookies::restore_session_cookies(app, container)
            })
            .await;
    }

    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let ensured = {
        let browser = state.browser.lock().await;
        let Ok(current) = browser.container(container) else {
            return false;
        };
        if browser.workspace(workspace).map(|w| w.container_id).ok() != Some(container) {
            return false;
        }

        let pages = host::Pages {
            container: current.id,
            private,
            no_webrtc: crate::protection::hardening::Hardening::of(current).no_webrtc,
        };
        app.run_on_main_thread(move || {
            grants::init(grants);
            host::ensure(workspace, pages, proxy_port, dir, wanted, active, ready_tx);
        })
    };
    if let Err(err) = ensured {
        log::warn!("extensions not started: {err}");
        return false;
    }

    let ready = tokio::time::timeout(std::time::Duration::from_secs(5), ready_rx).await;
    !matches!(ready, Ok(Ok(false)) | Ok(Err(_)))
}

/// Gives a regular workspace's new tab its extensions, when any are
/// installed; true when it did. Anything going wrong opens the tab without
/// them, short of losing the builder to a main thread that is gone.
#[cfg(target_os = "macos")]
pub(crate) async fn with_extensions(
    app: &AppHandle,
    state: &AppState,
    workspace: wis_core::WorkspaceId,
    container: wis_core::ContainerId,
    proxy_port: u16,
    builder: Builder,
) -> WisResult<(Builder, bool)> {
    if !ensure_host(app, state, workspace, container, proxy_port).await {
        return Ok((builder, false));
    }

    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let config = objc2_06::MainThreadMarker::new()
            .and_then(|mtm| host::tab_configuration(container, mtm));
        let _ = tx.send(match config {
            Some(config) => (builder.with_webview_configuration(config), true),
            None => (builder, false),
        });
    })
    .map_err(|err| WisError::InvalidInput {
        message: format!("run_on_main_thread: {err}"),
    })?;
    rx.await.map_err(|_| WisError::InvalidInput {
        message: "the tab builder was dropped".into(),
    })
}

#[cfg(target_os = "macos")]
static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// Tells the windows an extension's action changed in a container, such as
/// its badge, so pinned buttons can redraw.
#[cfg(target_os = "macos")]
pub const ACTIONS_CHANGED_EVENT: &str = "wis-extension-actions-changed";

#[cfg(target_os = "macos")]
fn notify_actions_changed(container: wis_core::ContainerId) {
    use tauri::Emitter;

    let Some(app) = APP.get() else {
        return;
    };
    for workspace in host::workspaces_of(container) {
        if let Err(err) = app.emit(ACTIONS_CHANGED_EVENT, workspace) {
            log::warn!("extension action change not sent: {err}");
        }
    }
}

/// At launch: keeps the app for events, and removes extension folders no
/// longer installed, such as one whose removal could not delete it.
#[cfg(target_os = "macos")]
pub(crate) fn start(app: &AppHandle) {
    use tauri::Manager;

    let _ = APP.set(app.clone());
    if host::supported() {
        updates::schedule(app.clone());
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let installed = {
            let state = app.state::<AppState>();
            let browser = state.browser.lock().await;
            browser
                .settings
                .extensions
                .iter()
                .map(|e| e.id.clone())
                .collect()
        };
        install::sweep_orphans(app, installed).await;
    });
}

/// Clears a deleted saved container's extension data, when any extension was
/// ever installed.
#[cfg(target_os = "macos")]
pub(crate) fn forget_container(app: &AppHandle, container: wis_core::ContainerId) {
    if !host::supported() || !install::extensions_path(app).is_some_and(|d| d.is_dir()) {
        return;
    }
    let keep = std::collections::HashSet::new();
    if let Err(err) = app.run_on_main_thread(move || stored::clear_data(vec![container], keep)) {
        log::warn!("extension data of {container} was not cleared: {err}");
    }
}

#[cfg(test)]
mod tests {
    use wis_core::extensions::installed::{with_container_switch, InstalledExtension};
    use wis_core::state::BrowserState;
    use wis_core::workspaces::workspace::AccentColor;

    use super::rebuild_targets;

    #[test]
    fn only_the_web_tabs_of_changed_workspaces_are_rebuilt() {
        let state = BrowserState::new_first_run();
        let regular = state.workspaces[0].id;
        let (state, web) = state.with_new_tab(regular, "https://example.com/").unwrap();
        let (state, chrome) = state.with_new_tab(regular, "about:settings").unwrap();
        let (state, canvas) = state
            .with_new_tab(regular, "wis-canvas://localhost/")
            .unwrap();
        let (state, private) =
            state.with_new_private_workspace("Private".into(), AccentColor::default());
        let (state, hidden) = state
            .with_new_tab(private.id, "https://example.org/")
            .unwrap();

        let ext = InstalledExtension {
            id: "0123456789abcdef0123456789abcdef".into(),
            ..Default::default()
        };
        let installed = state.with_extensions(vec![ext.clone()]);
        let targets = rebuild_targets(&[], &installed);
        assert!(targets.contains(&web.id));
        for skipped in [chrome.id, canvas.id, hidden.id] {
            assert!(!targets.contains(&skipped));
        }

        let allowed = installed.with_extensions(vec![InstalledExtension {
            allow_private: true,
            ..ext.clone()
        }]);
        assert_eq!(rebuild_targets(&[ext], &allowed), vec![hidden.id]);
    }

    #[test]
    fn a_container_s_switch_rebuilds_every_workspace_in_it() {
        let state = BrowserState::new_first_run();
        let home = state.workspaces[0].id;
        let shared = state.container_of(home).unwrap().id;
        let (state, work) = state.with_new_workspace("Work".into(), AccentColor::default());
        let (state, other) = state.with_new_workspace("Other".into(), AccentColor::default());
        let (state, _) = state.with_new_container_for(other.id).unwrap();
        let state = state.with_workspace_container(work.id, shared).unwrap();
        let (state, at_home) = state.with_new_tab(home, "https://example.com/").unwrap();
        let (state, at_work) = state.with_new_tab(work.id, "https://example.net/").unwrap();
        let (state, _) = state
            .with_new_tab(other.id, "https://example.org/")
            .unwrap();

        let id = "0123456789abcdef0123456789abcdef";
        let before = state.with_extensions(vec![InstalledExtension {
            id: id.into(),
            ..Default::default()
        }]);
        let off = with_container_switch(&before.settings.extensions, id, shared, false).unwrap();
        let mut targets =
            rebuild_targets(&before.settings.extensions, &before.with_extensions(off));
        targets.sort();
        let mut expected = vec![at_home.id, at_work.id];
        expected.sort();
        assert_eq!(targets, expected);
    }
}
