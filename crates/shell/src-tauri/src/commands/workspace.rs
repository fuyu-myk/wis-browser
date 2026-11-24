use super::*;
use wis_core::{Container, ContainerId};

#[tauri::command]
pub async fn create_workspace(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    accent: AccentColor,
) -> WisResult<Workspace> {
    mutate(&app, &state, |s| Ok(s.with_new_workspace(name, accent))).await
}

/// Create a private workspace. Its tabs use a non-persistent
/// WebView data store and the workspace is never written to disk.
#[tauri::command]
pub async fn create_private_workspace(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    accent: AccentColor,
) -> WisResult<Workspace> {
    mutate(&app, &state, |s| {
        Ok(s.with_new_private_workspace(name, accent))
    })
    .await
}

#[tauri::command]
pub async fn rename_workspace(
    app: AppHandle,
    state: State<'_, AppState>,
    id: WorkspaceId,
    name: String,
) -> WisResult<Workspace> {
    mutate(&app, &state, |s| {
        let next = s.with_renamed_workspace(id, name)?;
        let renamed = next.workspace(id)?.clone();

        Ok((next, renamed))
    })
    .await
}

/// Deletes a workspace, and `container` with it when that is the saved
/// container only this workspace uses. Nothing is deleted when it is not.
#[tauri::command]
pub async fn delete_workspace(
    app: AppHandle,
    state: State<'_, AppState>,
    id: WorkspaceId,
    container: Option<ContainerId>,
) -> WisResult<()> {
    if let Some(container) = container {
        if state.browser.lock().await.container_only_for(id) != Some(container) {
            return Err(WisError::InvalidInput {
                message: "the workspace’s container changed, so nothing was deleted".into(),
            });
        }
        queue_removal(&app, container).await?;
    }
    remove_workspace(&app, &state, id).await?;
    if let Some(container) = container {
        delete_queued_container(&app, &state, container, Linked::Refused).await?;
    }
    Ok(())
}

/// Removes a workspace with only what it used: its private container, its
/// tabs' state, closed tabs and usage. A saved container stays.
pub(crate) async fn remove_workspace(
    app: &AppHandle,
    state: &State<'_, AppState>,
    id: WorkspaceId,
) -> WisResult<()> {
    let (tabs, container): (Vec<TabId>, _) = state
        .browser
        .lock()
        .await
        .workspace(id)
        .map(|w| (w.tab_order.clone(), Some(w.container_id)))
        .unwrap_or_default();

    let window = crate::chrome::multi_window::window_showing(app, state, id);
    let home = mutate_with(app, state, Persist::Immediate, |s| {
        let occupied = state.occupied_workspaces(crate::chrome::multi_window::is_live(app));
        crate::chrome::multi_window::removal(s, id, window.as_deref(), &occupied)
    })
    .await?;
    if let (Some(label), Some(home)) = (window, home) {
        if state.window_workspace(&label) == Some(id) {
            state.set_window_workspace(&label, home);
            emit_state_changed(app);
        }
    }
    state
        .left_behind
        .lock()
        .expect("left_behind poisoned")
        .forget(id);
    let dropped = {
        let browser = state.browser.lock().await;
        container.filter(|c| browser.container(*c).is_err())
    };
    if let Some(container) = dropped {
        forget_container(app, state, container).await;
    }

    #[cfg(target_os = "macos")]
    crate::extensions::release(app, id);

    // What `close_tab` drops for each tab it closes.
    for tab in tabs {
        crate::protection::uncloak::forget(state, &format!("tab-{}", tab.as_uuid()));
        crate::pages::source::forget(tab);
        crate::vault::signup::forget_field(&tab.as_uuid().to_string());
        crate::vault::capture::forget(state, tab).await;
        crate::vault::address_save::forget(state, tab).await;
        crate::vault::card_save::forget(state, tab).await;
        crate::tabs::audio::forget_tab(app, tab);
        crate::tabs::preview::forget(app, state, tab);
    }

    let storage = state.storage.clone();
    if let Err(err) =
        tokio::task::spawn_blocking(move || storage.clear_closed_tabs(Some(id), None)).await
    {
        log::warn!("clearing closed tabs for a deleted workspace panicked: {err}");
    }
    super::closed_tabs_changed(app);
    if let Err(err) = crate::data::usage::clear(app, Some(id), None).await {
        log::warn!("clearing a deleted workspace's usage: {err:?}");
    }
    crate::canvas::page::release_workspace(app, id).await;

    Ok(())
}

/// Set or clear a workspace's custom flat dot colour (validated hex).
#[tauri::command]
pub async fn set_workspace_custom_accent(
    app: AppHandle,
    state: State<'_, AppState>,
    id: WorkspaceId,
    color: Option<String>,
) -> WisResult<Workspace> {
    mutate(&app, &state, |s| {
        let next = s.with_workspace_custom_accent(id, color.clone())?;
        let updated = next.workspace(id)?.clone();

        Ok((next, updated))
    })
    .await
}

/// Set or clear a workspace's custom background (validated in core before it
/// enters state).
#[tauri::command]
pub async fn set_workspace_background(
    app: AppHandle,
    state: State<'_, AppState>,
    id: WorkspaceId,
    background: Option<wis_core::Background>,
) -> WisResult<Workspace> {
    crate::data::scene_files::check_picked(&app, background.as_ref()).await?;
    mutate(&app, &state, |s| {
        let next = s.with_workspace_background(id, background.clone())?;
        let updated = next.workspace(id)?.clone();

        Ok((next, updated))
    })
    .await
}

#[tauri::command]
pub async fn recolor_workspace(
    app: AppHandle,
    state: State<'_, AppState>,
    id: WorkspaceId,
    accent: AccentColor,
) -> WisResult<Workspace> {
    mutate(&app, &state, |s| {
        let next = s.with_recoloured_workspace(id, accent)?;
        let recoloured = next.workspace(id)?.clone();

        Ok((next, recoloured))
    })
    .await
}

/// Show workspace `id` in the calling window, validating it before the map is
/// touched. Only the main window's switch also persists the primary
/// ([`moves_primary`](crate::chrome::multi_window::moves_primary)); every
/// window then refetches its own active workspace.
#[tauri::command]
pub async fn set_active_workspace(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
    id: WorkspaceId,
) -> WisResult<()> {
    // One workspace per window: if another window already shows this workspace,
    // focus that window.
    if let Some(owner) = state.window_for_workspace(id, crate::chrome::multi_window::is_live(&app))
    {
        if owner != window.label() {
            crate::chrome::multi_window::focus_window(&app, &owner);
            return Ok(());
        }
    }

    if crate::chrome::multi_window::moves_primary(window.label()) {
        mutate_unit(&app, &state, |s| s.with_active_workspace(id)).await?;
    } else {
        state.browser.lock().await.workspace(id)?;
    }
    state.set_window_workspace(window.label(), id);
    emit_state_changed(&app);

    #[cfg(target_os = "macos")]
    crate::extensions::focus(&app, id);
    Ok(())
}

/// Change a container's privacy mode. Its proxy takes the new policy in
/// place, and the engine-level rule list on every open tab of its
/// workspaces is re-applied. Crossing Permissive rebuilds
/// them, as fingerprinting protection only takes effect in new webviews.
#[tauri::command]
pub async fn set_container_privacy_mode(
    app: AppHandle,
    state: State<'_, AppState>,
    id: ContainerId,
    mode: PrivacyMode,
) -> WisResult<Container> {
    let (container, rehardened, linked, pages) = mutate(&app, &state, |s| {
        let before = crate::protection::hardening::Hardening::of(s.container(id)?);
        let next = s.with_container_privacy_mode(id, mode)?;
        let updated = next.container(id)?.clone();
        let rehardened = crate::protection::hardening::Hardening::of(&updated) != before;
        let linked = crate::protection::hardening::linked(&next, updated.id);
        let pages = crate::protection::hardening::web_pages(&next, &linked);

        Ok((next, (updated, rehardened, linked, pages)))
    })
    .await?;

    let _ = state.update_proxy_policy(container.id, false).await;

    let specs = state.container_rule_specs(&container);
    let tab_labels = tab_labels(&state, &linked, |_| true).await;
    let total = tab_labels.len();
    let mut reattached = 0usize;
    for label in tab_labels {
        let Some(webview) = app.webviews().get(&label).cloned() else {
            continue;
        };
        match crate::protection::content_filter::replace_rule_lists(&webview, &specs) {
            Ok(()) => reattached += 1,
            Err(err) => log::warn!("content filter: re-attach for {label} skipped: {err}"),
        }
    }
    log::info!(
        "container {} privacy mode now {mode:?}: re-attached {reattached}/{total} tabs",
        container.id
    );
    if rehardened {
        crate::protection::hardening::rebuild_workspaces(&app, &state, &linked, pages);
    }

    Ok(container)
}

/// Set (or clear) a container's upstream proxy. The running
/// proxy's policy is updated in place so open tabs route through the new
/// upstream on their next request without losing their connection. Gaining
/// or losing an upstream rebuilds the container's workspaces on macOS, as
/// their pages lose or regain WebRTC, and on Windows, whose webviews move to
/// the route's own folder.
#[tauri::command]
pub async fn set_container_upstream(
    app: AppHandle,
    state: State<'_, AppState>,
    id: ContainerId,
    upstream: Option<UpstreamProxy>,
) -> WisResult<Container> {
    let upstream = match upstream {
        Some(proxy) => {
            let proxy = proxy.normalized();
            proxy.validate()?;
            Some(proxy)
        }
        None => None,
    };

    state.browser.lock().await.container(id)?;
    state
        .resolve_upstream(upstream.clone())
        .await
        .map_err(WisError::from)?;

    let (container, rehardened, linked, pages) = mutate(&app, &state, |s| {
        let previous = s.container(id)?;
        let before = crate::protection::hardening::Hardening::of(previous);
        let was_proxied = previous.upstream_proxy.is_some();
        let next = s.with_container_upstream_proxy(id, upstream.clone())?;
        let updated = next.container(id)?.clone();
        let moves_folder = cfg!(windows) && updated.upstream_proxy.is_some() != was_proxied;
        let rehardened =
            crate::protection::hardening::Hardening::of(&updated) != before || moves_folder;
        let linked = crate::protection::hardening::linked(&next, updated.id);
        let mut pages = crate::protection::hardening::web_pages(&next, &linked);
        if moves_folder {
            pages.extend(canvas_tabs(&next, &linked));
        }

        Ok((next, (updated, rehardened, linked, pages)))
    })
    .await?;

    let policy = state.update_proxy_policy(container.id, true).await;
    if rehardened {
        #[cfg(target_os = "macos")]
        crate::extensions::release_container(&app, container.id);
        crate::protection::hardening::rebuild_workspaces(&app, &state, &linked, pages);
    }
    policy.map_err(WisError::from)?;
    if rehardened {
        log::info!("container {} upstream proxy updated", container.id);
        return Ok(container);
    }

    let reloading = tab_labels(&state, &linked, |tab| !is_chrome_url(tab.url.as_str())).await;
    for label in reloading {
        if let Some(webview) = app.webviews().get(&label).cloned() {
            let _ = webview.eval("window.location.reload()");
        }
    }

    log::info!("container {} upstream proxy updated", container.id);

    Ok(container)
}

/// Links a workspace to another saved container and rebuilds its pages in
/// that container's store.
#[tauri::command]
pub async fn set_workspace_container(
    app: AppHandle,
    state: State<'_, AppState>,
    id: WorkspaceId,
    container: wis_core::ContainerId,
) -> WisResult<Workspace> {
    relink(&app, &state, id, Some(container)).await
}

/// Gives a workspace a new container named after it and rebuilds its pages
/// in that container's store.
#[tauri::command]
pub async fn create_workspace_container(
    app: AppHandle,
    state: State<'_, AppState>,
    id: WorkspaceId,
) -> WisResult<Workspace> {
    relink(&app, &state, id, None).await
}

/// Adds a container with a default name, in the default privacy mode
/// and linked to no workspace.
#[tauri::command]
pub async fn create_container(app: AppHandle, state: State<'_, AppState>) -> WisResult<Container> {
    mutate(&app, &state, |s| Ok(s.with_new_container("New container"))).await
}

/// Deletes a container: its workspaces move to Global and reopen their pages
/// there, its session-cookie snapshot and extension data go now, and its site
/// data store or folders once its pages have moved (`container_data`).
#[tauri::command]
pub async fn delete_container(
    app: AppHandle,
    state: State<'_, AppState>,
    id: ContainerId,
) -> WisResult<()> {
    queue_removal(&app, id).await?;
    delete_queued_container(&app, &state, id, Linked::MoveToGlobal).await
}

async fn queue_removal(app: &AppHandle, id: ContainerId) -> WisResult<()> {
    if crate::data::container_data::queue(app, id).await {
        return Ok(());
    }
    Err(WisError::PersistenceFailed {
        reason: "the container's data could not be queued for removal".into(),
    })
}

/// What deleting a container does with workspaces still linked to it.
#[derive(Clone, Copy, PartialEq)]
enum Linked {
    MoveToGlobal,
    Refused,
}

async fn delete_queued_container(
    app: &AppHandle,
    state: &State<'_, AppState>,
    id: ContainerId,
    linked: Linked,
) -> WisResult<()> {
    let removed = mutate_with(app, state, Persist::Immediate, |s| {
        let (next, moved) = without_container(s, id, linked)?;
        let mut pages = crate::protection::hardening::web_pages(&next, &moved);
        if cfg!(windows) {
            pages.extend(canvas_tabs(&next, &moved));
        }

        Ok((next, (moved, pages)))
    })
    .await;
    let (moved, pages) = match removed {
        Err(WisError::ContainerNotFound { id: gone }) if gone == id => {
            log::info!("container {id} was deleted elsewhere");
            return Ok(());
        }
        removed => removed?,
    };
    crate::chrome::popup::close_all(app);

    let held: Vec<String> = state
        .webview_containers
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .filter(|(_, owner)| **owner == id)
        .map(|(label, _)| label.clone())
        .collect();
    #[cfg(target_os = "macos")]
    for workspace in &moved {
        crate::extensions::leave(app, *workspace, id);
    }

    crate::protection::hardening::rebuild_workspaces(app, state, &moved, pages);
    forget_container(app, state, id).await;

    #[cfg(target_os = "macos")]
    crate::extensions::forget_container(app, id);

    crate::data::cookies::snapshots::forget_snapshot(app, id).await;
    crate::data::container_data::remove_soon(app, id, held);
    log::info!(
        "container {id} deleted; {} workspaces moved to Global",
        moved.len()
    );

    Ok(())
}

/// The state without container `id`, and the workspaces moved to Global.
fn without_container(
    s: &BrowserState,
    id: ContainerId,
    linked: Linked,
) -> WisResult<(BrowserState, Vec<WorkspaceId>)> {
    if linked == Linked::Refused && s.workspaces_in(id).next().is_some() {
        return Err(WisError::InvalidInput {
            message: "the workspace was deleted, but its container is in use now, so it was \
                      kept"
                .into(),
        });
    }
    s.with_container_removed(id)
}

/// Drops what the app holds for a container that is gone.
async fn forget_container(app: &AppHandle, state: &AppState, container: ContainerId) {
    crate::protection::private_store::release(app, container);
    #[cfg(target_os = "macos")]
    crate::data::kept_stores::release(app, container);
    crate::data::favicons::release_private(container);
    crate::protection::uncloak::forget_container(state, container);
    state.restored_cookies.forget(container).await;
    state.proxies.lock().await.remove(&container);
}

/// Renames a container; Global cannot be renamed.
#[tauri::command]
pub async fn rename_container(
    app: AppHandle,
    state: State<'_, AppState>,
    id: ContainerId,
    name: String,
) -> WisResult<Container> {
    mutate(&app, &state, |s| {
        let next = s.with_renamed_container(id, &name)?;
        let renamed = next.container(id)?.clone();
        Ok((next, renamed))
    })
    .await
}

/// Links the workspace to `container`, or to a new one when `None`.
async fn relink(
    app: &AppHandle,
    state: &State<'_, AppState>,
    id: WorkspaceId,
    container: Option<wis_core::ContainerId>,
) -> WisResult<Workspace> {
    if let Some(container) = container {
        let route = state
            .browser
            .lock()
            .await
            .container(container)?
            .upstream_proxy
            .clone();
        state
            .resolve_upstream(route)
            .await
            .map_err(WisError::from)?;
    }

    let (workspace, left, pages) = mutate(app, state, |s| {
        let before = s.workspace(id)?.container_id;
        let next = match container {
            Some(container) => s.with_workspace_container(id, container)?,
            None => s.with_new_container_for(id)?.0,
        };
        let container = next.workspace(id)?.container_id;
        let left = Some(before).filter(|c| *c != container);
        let mut pages = crate::protection::hardening::web_pages(&next, &[id]);
        if cfg!(windows) {
            pages.extend(canvas_tabs(&next, &[id]));
        }
        let workspace = next.workspace(id)?.clone();

        Ok((next, (workspace, left, pages)))
    })
    .await?;

    if let Some(left) = left {
        #[cfg(target_os = "macos")]
        crate::extensions::leave(app, id, left);

        #[cfg(not(target_os = "macos"))]
        let _ = left;

        crate::protection::hardening::rebuild_workspaces(app, state, &[id], pages);
        log::info!("workspace {id} now in container {}", workspace.container_id);
    }

    Ok(workspace)
}

/// The workspaces' canvas tabs, whose Windows webviews keep the container's
/// folder.
fn canvas_tabs(state: &BrowserState, workspaces: &[WorkspaceId]) -> Vec<TabId> {
    state
        .tabs
        .iter()
        .filter(|tab| workspaces.contains(&tab.workspace_id))
        .filter(|tab| crate::canvas::page::is_canvas_url(&tab.url))
        .map(|tab| tab.id)
        .collect()
}

async fn tab_labels(
    state: &AppState,
    workspaces: &[WorkspaceId],
    wanted: impl Fn(&Tab) -> bool,
) -> Vec<String> {
    state
        .browser
        .lock()
        .await
        .tabs
        .iter()
        .filter(|tab| workspaces.contains(&tab.workspace_id) && wanted(tab))
        .map(|tab| format!("tab-{}", tab.id.as_uuid()))
        .collect()
}

/// Whether a URL is a chrome page (no native webview / not reloadable as a site).
pub(crate) fn is_chrome_url(url: &str) -> bool {
    url.starts_with("about:")
}

/// Probe an upstream proxy for reachability (TCP connect, plus a SOCKS5
/// handshake) so Settings can show a connection status. Does not change any
/// workspace; returns `Ok(())` when reachable, or an error message. Built-in
/// Tor is "probed" by bootstrapping the embedded client.
#[tauri::command]
pub async fn test_upstream(state: State<'_, AppState>, upstream: UpstreamProxy) -> WisResult<()> {
    let upstream = upstream.normalized();
    upstream.validate()?;
    match upstream {
        UpstreamProxy::Tor => {
            // Probe the client's currently listening port.
            let port = state
                .ensure_tor()
                .await
                .map_err(|e| WisError::InvalidInput {
                    message: e.to_string(),
                })?;
            wis_network::probe_upstream(&UpstreamProxy::Socks5 {
                host: "127.0.0.1".to_string(),
                port,
            })
            .await
            .map_err(|reason| WisError::InvalidInput { message: reason })
        }
        other => wis_network::probe_upstream(&other)
            .await
            .map_err(|reason| WisError::InvalidInput { message: reason }),
    }
}

/// Whether the built-in Tor client is compiled into this build.
#[tauri::command]
pub fn tor_available() -> bool {
    cfg!(feature = "tor")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_container_deleted_elsewhere_reads_as_gone_and_one_in_use_is_kept() {
        let (state, work) = BrowserState::new_with_defaults().with_new_container("Work");
        assert!(matches!(
            without_container(&state, ContainerId::new(), Linked::Refused),
            Err(WisError::ContainerNotFound { .. })
        ));

        let (next, moved) = without_container(&state, work.id, Linked::Refused).expect("unused");
        assert!(moved.is_empty());
        assert!(next.container(work.id).is_err());

        let workspace = state.workspaces[0].id;
        let used = state
            .with_workspace_container(workspace, work.id)
            .expect("linked");
        assert!(matches!(
            without_container(&used, work.id, Linked::Refused),
            Err(WisError::InvalidInput { message }) if message.contains("in use")
        ));
        let (next, moved) = without_container(&used, work.id, Linked::MoveToGlobal).expect("moved");
        assert_eq!(moved, [workspace]);
        assert!(next.container(work.id).is_err());
    }
}
