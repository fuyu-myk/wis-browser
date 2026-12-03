//! Multi-window: one OS window per workspace.
//!
//! New Window / New Private Window spawn a separate top-level `WebviewWindow`
//! (`win-<uuid>`) that loads the same chrome bundle as the `main` window. The
//! window is bound to its workspace in [`AppState::window_workspaces`] *before*
//! it is built, so the chrome's first `get_browser_state` already resolves to
//! that workspace (see [`commands::get_browser_state`](crate::commands::get_browser_state)).
//! Secondary windows match the `default` capability via the `win-*` glob
//! in `capabilities/default.json`.
//!
//! The chrome bundle is window-agnostic: it reads its own label from
//! `getCurrentWindow()` and routes tab/overlay/peek/widget creation to that
//! window, so a freshly opened window behaves exactly like `main` over its own workspace.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use tauri::utils::config::WindowEffectsConfig;
use tauri::utils::{WindowEffect, WindowEffectState};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

#[cfg(target_os = "macos")]
use tauri::TitleBarStyle;
use wis_core::{AccentColor, WisError, WisResult, WorkspaceId};

use crate::state::AppState;

/// How long to wait for the main thread to finish building the window before
/// giving up.
const BUILD_TIMEOUT: Duration = Duration::from_secs(10);

/// Label prefix of secondary chrome windows. The `win-*` capability glob is
/// keyed off this, so it must stay in sync with `capabilities/default.json`.
const WINDOW_PREFIX: &str = "win-";

/// The chrome window's glass treatment, per platform. macOS uses the HUD
/// material (the dark vibrancy the liquid-glass chrome is tuned against);
/// Windows 11 uses Mica (Windows 10 silently gets no glass, since
/// `window-vibrancy`'s `apply_mica` errors there and Tauri swallows it); other
/// platforms get no effect, leaving the transparent window to show the chrome's
/// own backdrop. `state`/`radius` are macOS knobs and are ignored elsewhere.
pub fn chrome_window_effects() -> WindowEffectsConfig {
    #[cfg(target_os = "macos")]
    let effects = vec![WindowEffect::HudWindow];
    #[cfg(windows)]
    let effects = vec![WindowEffect::Mica];
    #[cfg(not(any(target_os = "macos", windows)))]
    let effects: Vec<WindowEffect> = Vec::new();

    WindowEffectsConfig {
        effects,
        state: Some(WindowEffectState::Active),
        radius: Some(14.0),
        color: None,
        interactive: false,
    }
}

/// Spawn a chrome window bound to `workspace_id` and return its label. The bind
/// is registered before the build so the chrome's first state read resolves to
/// this workspace; a failed build rolls the bind back.
pub async fn spawn_window(
    app: &AppHandle,
    state: &AppState,
    workspace_id: WorkspaceId,
) -> WisResult<String> {
    {
        let browser = state.browser.lock().await;
        if browser.workspace(workspace_id).is_err() {
            return Err(WisError::InvalidInput {
                message: format!("cannot open a window for unknown workspace {workspace_id}"),
            });
        }
    }

    let label = format!("{WINDOW_PREFIX}{}", uuid::Uuid::new_v4());
    state.set_window_workspace(&label, workspace_id);

    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let app_for_build = app.clone();
    let label_for_build = label.clone();
    // Restore this workspace's last window geometry, if any (else default size,
    // OS-placed).
    let geo = state.window_geometry_for(workspace_id);
    let dispatch = app.run_on_main_thread(move || {
        let mut builder = WebviewWindowBuilder::new(
            &app_for_build,
            &label_for_build,
            WebviewUrl::App("index.html".into()),
        )
        .title("Wis")
        .min_inner_size(800.0, 600.0)
        .resizable(true)
        .transparent(true)
        .decorations(cfg!(target_os = "macos"))
        .accept_first_mouse(true)
        .disable_drag_drop_handler()
        .effects(chrome_window_effects());

        #[cfg(target_os = "macos")]
        {
            builder = builder
                .title_bar_style(TitleBarStyle::Overlay)
                .hidden_title(true);
        }
        builder = match geo {
            Some(g) => builder.inner_size(g.width, g.height).position(g.x, g.y),
            None => builder.inner_size(1280.0, 800.0),
        };
        let built = builder.build();
        match built {
            Ok(window) => {
                #[cfg(target_os = "macos")]
                crate::disable_chrome_window_shadow(&window);

                #[cfg(windows)]
                if let Err(err) = window.hide_menu() {
                    log::warn!("hide native menu bar for {label_for_build} failed: {err}");
                }

                // Frame-level focus repair; see `win_focus`. Runs on the main
                // thread (this closure is a main-thread dispatch).
                #[cfg(windows)]
                if let Some(win) = app_for_build.get_window(&label_for_build) {
                    crate::platform::win_focus::install(&win);
                }

                let app_for_event = app_for_build.clone();
                let label_for_event = label_for_build.clone();
                window.on_window_event(move |event| match event {
                    tauri::WindowEvent::CloseRequested { api, .. } => {
                        if super::window_close::hold(&app_for_event, &label_for_event) {
                            api.prevent_close();
                        } else {
                            crate::platform::webview_close::terminate_window_pages(
                                &app_for_event,
                                &label_for_event,
                            );
                        }
                    }
                    tauri::WindowEvent::Destroyed => {
                        prompts_closed_with(&app_for_event, &label_for_event);
                        let shown = app_for_event
                            .state::<AppState>()
                            .window_closed(&label_for_event);
                        if let Some(id) = shown {
                            release_shown(&app_for_event, &label_for_event, id);
                        }
                    }
                    tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                        record_window_geometry(&app_for_event, &label_for_event);
                    }
                    _ => {}
                });
                let _ = tx.send(Ok(()));
            }
            Err(err) => {
                let _ = tx.send(Err(err.to_string()));
            }
        }
    });

    let outcome = dispatch
        .map_err(|err| err.to_string())
        .and_then(|()| {
            rx.recv_timeout(BUILD_TIMEOUT)
                .map_err(|err| err.to_string())
        })
        .and_then(|res| res);

    if let Err(message) = outcome {
        state.clear_window_workspace(&label);
        return Err(WisError::InvalidInput {
            message: format!("new window build failed: {message}"),
        });
    }

    log::info!("opened window {label} for workspace {workspace_id}");
    Ok(label)
}

/// Bring an existing window to the front (deminiaturize, then focus). Used when
/// an action would otherwise duplicate a workspace a window already shows.
///
/// Resolved via [`get_window`](Manager::get_window): these windows host child
/// webviews (tabs/overlays/panels added with `add_child`), so they are
/// multi-webview windows that [`get_webview_window`](Manager::get_webview_window)
/// does not return.
pub fn focus_window(app: &AppHandle, label: &str) {
    if let Some(win) = app.get_window(label) {
        let _ = win.unminimize();
        let _ = win.set_focus();
    } else {
        log::warn!("focus_window: no window labelled {label}");
    }
}

/// What the window labelled `label`, closed while showing `workspace`, lets
/// go: the workspace's extensions, its container's private store and pages
/// once no other window shows the container, and the private workspaces whose
/// pages it held.
pub(crate) fn release_shown(app: &AppHandle, label: &str, workspace: WorkspaceId) {
    let (app_for_release, closed) = (app.clone(), label.to_owned());
    tauri::async_runtime::spawn(async move {
        let state = app_for_release.state::<AppState>();
        let ending = {
            let browser = state.browser.lock().await;
            let (others, held) = closing(&app_for_release, &closed);
            if let Some(container) = unshown_container(&browser, workspace, &others) {
                crate::protection::private_store::release(&app_for_release, container);
                crate::protection::uncloak::clear(&state, container);
            }
            crate::chrome::private_sessions::ending(&browser, Some(workspace), &held, &others)
        };
        for private in ending {
            if let Err(err) =
                crate::commands::remove_workspace(&app_for_release, &state, private).await
            {
                log::warn!("ending private workspace {private}: {err:?}");
            }
        }
    });

    #[cfg(target_os = "macos")]
    crate::extensions::release(app, workspace);
}

/// The workspaces open windows show, except for `closed`'s. The main window
/// keeps its binding once closed.
pub(crate) fn shown_workspaces(app: &AppHandle, closed: Option<&str>) -> Vec<WorkspaceId> {
    let bound = bindings(
        &app.state::<AppState>()
            .window_workspaces
            .lock()
            .expect("window_workspaces poisoned"),
    );
    shown_by_others(app, bound, closed)
}

/// What the window `closed` leaves: the workspaces other windows show, and
/// those it was left holding, read together.
fn closing(app: &AppHandle, closed: &str) -> (Vec<WorkspaceId>, Vec<WorkspaceId>) {
    let state = app.state::<AppState>();
    let (bound, held) = {
        let map = state
            .window_workspaces
            .lock()
            .expect("window_workspaces poisoned");
        let held = state
            .left_behind
            .lock()
            .expect("left_behind poisoned")
            .take_window(closed);
        (bindings(&map), held)
    };
    (shown_by_others(app, bound, Some(closed)), held)
}

fn bindings(map: &HashMap<String, WorkspaceId>) -> Vec<(String, WorkspaceId)> {
    map.iter()
        .map(|(label, shown)| (label.clone(), *shown))
        .collect()
}

fn shown_by_others(
    app: &AppHandle,
    bound: Vec<(String, WorkspaceId)>,
    closed: Option<&str>,
) -> Vec<WorkspaceId> {
    bound
        .into_iter()
        .filter(|(label, _)| Some(label.as_str()) != closed && app.get_window(label).is_some())
        .map(|(_, shown)| shown)
        .collect()
}

/// The container of the workspace a closed window showed, unless a window
/// still shows a workspace in it.
fn unshown_container(
    browser: &wis_core::BrowserState,
    closed: WorkspaceId,
    shown: &[WorkspaceId],
) -> Option<wis_core::ContainerId> {
    let container = browser.workspace(closed).ok()?.container_id;
    let still_shown = shown.iter().any(|ws| {
        browser
            .workspace(*ws)
            .is_ok_and(|w| w.container_id == container)
    });
    (!still_shown).then_some(container)
}

/// Snapshot a window's geometry (logical px) into the per-workspace cache and
/// schedule a debounced persist. Called from move/resize events (which fire in
/// bursts during a drag), so the write is coalesced via a generation counter:
/// only the last event of a burst reaches storage. A fullscreen window is
/// skipped, so it reopens at its windowed size.
pub fn record_window_geometry(app: &AppHandle, label: &str) {
    use std::sync::atomic::Ordering;

    let state = app.state::<AppState>();
    let Some(workspace_id) = state.window_workspace(label) else {
        return;
    };

    let Some(win) = app.get_window(label) else {
        return;
    };
    if win.is_fullscreen().unwrap_or(false) {
        return;
    }

    let (Ok(scale), Ok(pos), Ok(size)) =
        (win.scale_factor(), win.outer_position(), win.inner_size())
    else {
        return;
    };

    let pos = pos.to_logical::<f64>(scale);
    let size = size.to_logical::<f64>(scale);
    state.set_window_geometry(
        workspace_id,
        crate::state::WindowGeometry {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
        },
    );

    let generation = state.geometry_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let state = app.state::<AppState>();
        if state.geometry_gen.load(Ordering::SeqCst) == generation {
            state.persist_window_geometry();
        }
    });
}

/// Open a new OS window showing an existing (free) workspace. Returns the new
/// window's label. One workspace per window: if another window already shows
/// `workspace_id` (e.g. the picker raced a sibling that just claimed it), focus
/// that window and return its label rather than duplicating the workspace.
#[tauri::command]
pub async fn new_window(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: WorkspaceId,
) -> WisResult<String> {
    if let Some(owner) = state.window_for_workspace(workspace_id, is_live(&app)) {
        focus_window(&app, &owner);
        return Ok(owner);
    }

    spawn_window(&app, &state, workspace_id).await
}

/// Open `url` in a brand-new window of its own workspace. The workspace and
/// its first tab are created in one transition. A window that fails to build
/// will be removed by the rollback.
///
/// `private` makes the workspace private. Otherwise it shares the container of
/// the calling window's workspace, and is private when that one is.
#[tauri::command]
pub async fn open_url_in_new_window(
    app: AppHandle,
    state: State<'_, AppState>,
    window: tauri::Window,
    url: String,
    name: String,
    accent: AccentColor,
    private: bool,
) -> WisResult<String> {
    let opener = state.window_workspace(window.label());
    let workspace_id = crate::commands::mutate(&app, &state, |s| {
        let (next, workspace) = match opener {
            _ if private => s.with_new_private_workspace(name.clone(), accent),
            Some(from) => s.with_new_workspace_from(name.clone(), accent, from),
            None => s.with_new_workspace(name.clone(), accent),
        };
        let (next, _tab) = next.with_new_loose_tab(workspace.id, &url)?;
        Ok((next, workspace.id))
    })
    .await?;

    match spawn_window(&app, &state, workspace_id).await {
        Ok(label) => Ok(label),
        Err(err) => {
            if let Err(rollback) =
                crate::commands::remove_workspace(&app, &state, workspace_id).await
            {
                log::warn!(
                    "open_url_in_new_window: rolling back {workspace_id} failed: {rollback:?}"
                );
            }
            Err(err)
        }
    }
}

/// Reopen the multi-window layout saved at the previous exit: a separate window
/// for each persisted workspace that had one, minus whatever a window already
/// shows (the main window's own, primarily). Runs **once per process** (guarded
/// by `session_restored`) so a chrome reload never re-spawns; the main window
/// calls it on boot. Private and deleted workspaces resolve to nothing
/// and are skipped.
#[tauri::command]
pub async fn restore_session_windows(app: AppHandle, state: State<'_, AppState>) -> WisResult<()> {
    use std::sync::atomic::Ordering;

    if state
        .session_restored
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(());
    }

    let saved = state.storage.load_windowed_workspaces().unwrap_or_default();

    for id in saved {
        if state.window_for_workspace(id, is_live(&app)).is_some() {
            continue;
        }

        let exists = {
            let browser = state.browser.lock().await;
            matches!(browser.is_private(id), Ok(false))
        };
        if !exists {
            continue;
        }

        if let Err(err) = spawn_window(&app, &state, id).await {
            log::warn!("session restore: window for {id} failed: {err}");
        }
    }

    Ok(())
}

/// Persistent workspaces that no window is currently showing, for the New Window
/// picker (one workspace per window, so an occupied workspace is excluded; the
/// calling window's own workspace is occupied too). Private workspaces
/// are never offered.
#[tauri::command]
pub async fn free_workspaces(
    app: AppHandle,
    state: State<'_, AppState>,
) -> WisResult<Vec<wis_core::Workspace>> {
    let occupied = state.occupied_workspaces(is_live(&app));
    let browser = state.browser.lock().await;
    Ok(browser
        .workspaces
        .iter()
        .filter(|w| matches!(browser.is_private(w.id), Ok(false)) && !occupied.contains(&w.id))
        .cloned()
        .collect())
}

/// The workspace a window goes to when the one it shows is deleted, read from
/// the state after the removal: the primary unless another window shows it,
/// else the first workspace no window shows. Private workspaces are never
/// taken; `None` means every workspace is in another window.
pub(crate) fn rehome_target(
    after: &wis_core::BrowserState,
    occupied: &HashSet<WorkspaceId>,
) -> Option<WorkspaceId> {
    let free = |w: &&wis_core::Workspace| {
        matches!(after.is_private(w.id), Ok(false)) && !occupied.contains(&w.id)
    };
    after
        .workspaces
        .iter()
        .filter(free)
        .find(|w| w.id == after.active_workspace_id)
        .or_else(|| after.workspaces.iter().find(free))
        .map(|w| w.id)
}

/// Where the window showing a deleted workspace goes, applied to the state
/// after the removal: `rehome_target`, else a new empty workspace, private
/// when the deleted one was.
pub(crate) fn rehome(
    after: wis_core::BrowserState,
    private: bool,
    occupied: &HashSet<WorkspaceId>,
) -> WisResult<(wis_core::BrowserState, WorkspaceId)> {
    if let Some(home) = rehome_target(&after, occupied) {
        return Ok((after, home));
    }
    let (next, workspace) = if private {
        after.with_new_private_workspace("Private".into(), AccentColor::Ink)
    } else {
        after.with_new_workspace("New Space".into(), AccentColor::Primary)
    };
    let (next, _) = next.with_new_tab(workspace.id, "about:blank")?;
    Ok((next, workspace.id))
}

/// Deleting `id`: the state after the removal and, when `window` shows it,
/// that window's new home. The home becomes the primary only for the main
/// window ([`moves_primary`]).
pub(crate) fn removal(
    s: &wis_core::BrowserState,
    id: WorkspaceId,
    window: Option<&str>,
    occupied: &HashSet<WorkspaceId>,
) -> WisResult<(wis_core::BrowserState, Option<WorkspaceId>)> {
    let private = matches!(s.is_private(id), Ok(true));
    let next = s.with_workspace_removed(id)?;
    let Some(label) = window else {
        return Ok((next, None));
    };
    let (next, home) = rehome(next, private, occupied)?;
    let next = if moves_primary(label) {
        next.with_active_workspace(home)?
    } else {
        next
    };
    Ok((next, Some(home)))
}

/// Ends the page prompts a closed window was showing.
pub(crate) fn prompts_closed_with(app: &AppHandle, window: &str) {
    crate::protection::permissions::refuse_pending_in(app, window);
    crate::system::app_launch::drop_pending_in(app, window);
    crate::system::page_dialogs::window_gone(app, window);
}

/// The window that keeps its binding once closed. It reopens on that
/// workspace only when no other window was open at quit (`window_layout`).
pub(crate) const MAIN_WINDOW: &str = "main";

/// Whether a binding still counts. Every other window drops its binding when
/// it closes, and binds before it is built.
fn binding_counts(label: &str, main_open: bool) -> bool {
    label != MAIN_WINDOW || main_open
}

/// Whether a workspace switch in window `label` moves the persisted primary,
/// the workspace the main window relaunches on.
pub(crate) fn moves_primary(label: &str) -> bool {
    label == MAIN_WINDOW
}

/// [`binding_counts`] for the running app.
pub(crate) fn is_live(app: &AppHandle) -> impl Fn(&str) -> bool + '_ {
    move |label| binding_counts(label, app.get_window(MAIN_WINDOW).is_some())
}

/// The live window showing `id`. A closed main window's binding to it is
/// dropped, as the workspace no longer needs that window at the next launch.
pub(crate) fn window_showing(app: &AppHandle, state: &AppState, id: WorkspaceId) -> Option<String> {
    let live = state.window_for_workspace(id, is_live(app));
    if app.get_window(MAIN_WINDOW).is_none() && state.window_workspace(MAIN_WINDOW) == Some(id) {
        state.clear_window_workspace(MAIN_WINDOW);
    }
    live
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use wis_core::{AccentColor, BrowserState};

    use super::{binding_counts, moves_primary, rehome, rehome_target, removal, unshown_container};

    #[test]
    fn only_the_main_window_s_switches_move_the_workspace_it_relaunches_on() {
        assert!(moves_primary("main"));
        assert!(!moves_primary("win-2"));
    }

    #[test]
    fn only_the_closed_main_window_s_binding_stops_counting() {
        assert!(binding_counts("win-2", false), "a window still being built");
        assert!(binding_counts("main", true));
        assert!(
            !binding_counts("main", false),
            "kept only for the next launch"
        );
    }

    #[test]
    fn a_closed_window_lets_its_container_go_only_once_no_window_shows_it() {
        let (state, [first, second, third]) = three_workspaces();
        let (state, _) = state.with_new_container_for(third).expect("own");
        let shared = state.workspace(first).expect("first").container_id;
        assert_eq!(
            state.workspace(second).expect("second").container_id,
            shared
        );

        assert_eq!(unshown_container(&state, first, &[third]), Some(shared));
        assert_eq!(
            unshown_container(&state, first, &[second]),
            None,
            "another window shows a workspace in it"
        );
        assert_eq!(
            unshown_container(&state, first, &[first]),
            None,
            "the workspace is shown again"
        );
        let deleted = wis_core::WorkspaceId::new();
        assert_eq!(unshown_container(&state, deleted, &[]), None);
    }

    fn three_workspaces() -> (BrowserState, [wis_core::WorkspaceId; 3]) {
        let state = BrowserState::new_with_defaults();
        let first = state.active_workspace_id;
        let (state, second) = state.with_new_workspace("Second".into(), AccentColor::Mint);
        let (state, third) = state.with_new_workspace("Third".into(), AccentColor::Rose);
        (state, [first, second.id, third.id])
    }

    #[test]
    fn a_window_whose_workspace_is_deleted_takes_the_primary_when_free() {
        let (state, [first, second, _]) = three_workspaces();
        let after = state.with_workspace_removed(second).unwrap();
        assert_eq!(rehome_target(&after, &HashSet::from([second])), Some(first));
    }

    #[test]
    fn it_never_takes_a_workspace_another_window_shows() {
        let (state, [first, second, third]) = three_workspaces();
        let after = state.with_workspace_removed(second).unwrap();
        let occupied = HashSet::from([first, second]);
        assert_eq!(rehome_target(&after, &occupied), Some(third));
    }

    #[test]
    fn it_never_takes_a_private_workspace() {
        let state = BrowserState::new_with_defaults();
        let first = state.active_workspace_id;
        let (state, private) = state.with_new_private_workspace("Private".into(), AccentColor::Ink);
        let (state, doomed) = state.with_new_workspace("Doomed".into(), AccentColor::Sun);
        let after = state.with_workspace_removed(doomed.id).unwrap();
        let occupied = HashSet::from([first, doomed.id]);
        assert_eq!(rehome_target(&after, &occupied), None);
        let after = after.with_active_workspace(private.id).unwrap();
        assert_eq!(
            rehome_target(&after, &HashSet::from([doomed.id])),
            Some(first)
        );
    }

    #[test]
    fn it_has_nowhere_to_go_when_every_workspace_has_a_window() {
        let (state, [first, second, third]) = three_workspaces();
        let after = state.with_workspace_removed(second).unwrap();
        let occupied = HashSet::from([first, second, third]);
        assert_eq!(rehome_target(&after, &occupied), None);
    }

    #[test]
    fn the_primary_wins_over_an_earlier_free_workspace() {
        let (state, [_, second, third]) = three_workspaces();
        let state = state.with_active_workspace(third).unwrap();
        let after = state.with_workspace_removed(second).unwrap();
        assert_eq!(rehome_target(&after, &HashSet::from([second])), Some(third));
    }

    #[test]
    fn a_full_house_gets_a_new_empty_workspace() {
        let (state, [first, second, third]) = three_workspaces();
        let after = state.with_workspace_removed(second).unwrap();
        let occupied = HashSet::from([first, second, third]);
        let (next, home) = rehome(after, false, &occupied).unwrap();
        let workspace = next.workspace(home).unwrap();
        assert!(!next.is_private(home).unwrap());
        assert_eq!(workspace.tab_order.len(), 1);
        assert_eq!(next.workspaces.len(), 3);
    }

    #[test]
    fn a_private_window_with_nowhere_to_go_stays_private() {
        let (state, [first, second, third]) = three_workspaces();
        let after = state.with_workspace_removed(second).unwrap();
        let occupied = HashSet::from([first, second, third]);
        let (next, home) = rehome(after, true, &occupied).unwrap();
        assert!(next.is_private(home).unwrap());
    }

    #[test]
    fn a_free_workspace_is_taken_without_creating_one() {
        let (state, [first, second, _]) = three_workspaces();
        let after = state.with_workspace_removed(second).unwrap();
        let (next, home) = rehome(after, false, &HashSet::from([second])).unwrap();
        assert_eq!(home, first);
        assert_eq!(next.workspaces.len(), 2);
    }

    #[test]
    fn deleting_main_s_workspace_makes_main_s_new_home_the_primary() {
        let (state, [first, second, third]) = three_workspaces();
        let state = state.with_active_workspace(second).unwrap();
        let occupied = HashSet::from([first, second]);
        let (next, home) = removal(&state, second, Some("main"), &occupied).unwrap();
        assert_eq!(home, Some(third));
        assert_eq!(next.active_workspace_id, third);
        assert!(next.workspace(second).is_err());
    }

    #[test]
    fn deleting_another_window_s_workspace_rehomes_it_and_keeps_main_s_primary() {
        let (state, [first, second, third]) = three_workspaces();
        let occupied = HashSet::from([first, second]);
        let (next, home) = removal(&state, second, Some("win-2"), &occupied).unwrap();
        assert_eq!(home, Some(third));
        assert_eq!(next.active_workspace_id, first);
        assert!(next.workspace(second).is_err());
    }

    #[test]
    fn deleting_a_workspace_no_window_shows_moves_nothing() {
        let (state, [first, second, _]) = three_workspaces();
        let (next, home) = removal(&state, second, None, &HashSet::from([first])).unwrap();
        assert_eq!(home, None);
        assert_eq!(next.active_workspace_id, first);
        assert!(next.workspace(second).is_err());
    }
}
