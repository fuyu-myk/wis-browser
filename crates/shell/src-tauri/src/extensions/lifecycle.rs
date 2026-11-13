//! Keeps the extension hosts in step with tabs, windows and routes.

#[cfg(target_os = "macos")]
use tauri::AppHandle;

#[cfg(target_os = "macos")]
use super::host;
use super::tab_label;

/// Tells the container's extensions about a tab once its webview exists.
#[cfg(target_os = "macos")]
pub(crate) fn tab_opened(
    webview: &tauri::Webview,
    container: wis_core::ContainerId,
    workspace: wis_core::WorkspaceId,
) {
    if !host::supported() {
        return;
    }
    let label = webview.label().to_string();
    let opened =
        webview.with_webview(move |w| host::open_tab(container, workspace, label, w.inner()));
    if let Err(err) = opened {
        log::warn!("extensions could not see a new tab: {err}");
    }
}

/// Called on the main thread as a tab's webview is torn down. The extension
/// window it leaves empty closes too, unless a window shows its workspace.
#[cfg(target_os = "macos")]
pub(crate) fn tab_closed(app: &AppHandle, label: &str) {
    if !host::supported() {
        return;
    }
    let Some((container, workspace)) = host::close_tab(label) else {
        return;
    };
    if !crate::chrome::multi_window::shown_workspaces(app, None).contains(&workspace) {
        host::release_from(container, workspace);
    }
}

/// Moves a tab's webview to the workspace's extension window.
#[cfg(target_os = "macos")]
pub(crate) fn tab_moved(app: &AppHandle, label: String, workspace: wis_core::WorkspaceId) {
    if !host::LIVE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Err(err) = app.run_on_main_thread(move || host::move_tab(&label, workspace)) {
        log::warn!("extensions missed a tab moving: {err}");
    }
}

/// What changed about a tab, for the extensions watching it.
#[cfg(target_os = "macos")]
pub(crate) enum TabChange {
    Title,
    Started,
    Finished,
}

#[cfg(target_os = "macos")]
pub(crate) fn tab_changed(app: &AppHandle, label: &str, change: TabChange) {
    if !host::LIVE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let label = label.to_string();
    if let Err(err) = app.run_on_main_thread(move || host::tab_changed(&label, change)) {
        log::warn!("extensions missed a tab change: {err}");
    }
}

/// Closes a workspace's extension window, as its OS window closed or the
/// workspace was deleted. The container's extensions stop with its last window.
#[cfg(target_os = "macos")]
pub(crate) fn release(app: &AppHandle, workspace: wis_core::WorkspaceId) {
    if !host::LIVE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Err(err) = app.run_on_main_thread(move || host::release_workspace(workspace)) {
        log::warn!("extensions of {workspace} were not stopped: {err}");
    }
}

/// Closes a workspace's extension window in the container it left.
#[cfg(target_os = "macos")]
pub(crate) fn leave(
    app: &AppHandle,
    workspace: wis_core::WorkspaceId,
    container: wis_core::ContainerId,
) {
    if !host::LIVE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Err(err) = app.run_on_main_thread(move || host::release_from(container, workspace)) {
        log::warn!("extensions of {workspace} were not stopped: {err}");
    }
}

/// Stops a container's extensions, to start again on its new route.
#[cfg(target_os = "macos")]
pub(crate) fn release_container(app: &AppHandle, container: wis_core::ContainerId) {
    if !host::LIVE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Err(err) = app.run_on_main_thread(move || host::release_container(container)) {
        log::warn!("extensions of {container} were not stopped: {err}");
    }
}

/// Tells the extensions which workspace's window is in front.
#[cfg(target_os = "macos")]
pub(crate) fn focus(app: &AppHandle, workspace: wis_core::WorkspaceId) {
    host::note_front(workspace);
    if !host::LIVE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Err(err) = app.run_on_main_thread(move || host::focus(workspace)) {
        log::warn!("extensions missed a window focus: {err}");
    }
}

/// Each workspace's active tab, when an extension host is running and some
/// workspace's active tab changed.
#[cfg(target_os = "macos")]
pub(crate) fn changed_active_tabs(
    previous: &wis_core::state::BrowserState,
    next: &wis_core::state::BrowserState,
) -> Option<Vec<(wis_core::WorkspaceId, Option<String>)>> {
    if !host::LIVE.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    active_tab_changes(previous, next)
}

#[cfg(any(target_os = "macos", test))]
fn active_tab_changes(
    previous: &wis_core::state::BrowserState,
    next: &wis_core::state::BrowserState,
) -> Option<Vec<(wis_core::WorkspaceId, Option<String>)>> {
    let before = |id| {
        previous
            .workspaces
            .iter()
            .find(|w| w.id == id)
            .map(|w| w.active_tab_id)
    };
    let changed: Vec<_> = next
        .workspaces
        .iter()
        .filter(|w| before(w.id) != Some(w.active_tab_id))
        .map(|w| (w.id, w.active_tab_id.map(tab_label)))
        .collect();
    (!changed.is_empty()).then_some(changed)
}

#[cfg(target_os = "macos")]
pub(crate) fn sync_active(app: &AppHandle, actives: Vec<(wis_core::WorkspaceId, Option<String>)>) {
    if let Err(err) = app.run_on_main_thread(move || host::set_active(actives)) {
        log::warn!("extensions could not follow the active tab: {err}");
    }
}

#[cfg(test)]
mod tests {
    use wis_core::state::BrowserState;

    use super::active_tab_changes;

    #[test]
    fn only_workspaces_whose_active_tab_moved_are_passed_on() {
        let before = BrowserState::new_first_run();
        assert_eq!(active_tab_changes(&before, &before), None);

        let mut after = before.clone();
        let workspace = after.workspaces[0].id;
        let tab = wis_core::TabId::new();
        after.workspaces[0].active_tab_id = Some(tab);
        assert_eq!(
            active_tab_changes(&before, &after),
            Some(vec![(workspace, Some(format!("tab-{}", tab.as_uuid())))])
        );
    }
}
