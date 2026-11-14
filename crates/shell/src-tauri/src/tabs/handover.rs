//! Handing a tab's webview to another window, and keeping each window's
//! chrome to the webviews it holds.
//!
//! A hidden tab's webview stays in the window that built it. When another
//! window shows the tab (it opened the tab's workspace, or the tab moved
//! there), the webview goes to it: reparented on macOS, built afresh
//! elsewhere, and media it was playing plays on. Handovers, the popout's
//! moves, and the close and show checks that keep a window to its own
//! webviews, run on the main thread. The bounds check does not: a
//! late bounds push is overwritten by the holding window's own.

use tauri::{AppHandle, Emitter, Window};
use wis_core::{TabId, WisError, WisResult};

use crate::video_popout::POPOUT_WINDOW_LABEL;

/// A tab's webview now belongs to another window: `{ tab, window }`. Every
/// other window's chrome forgets it.
const ADOPTED_EVENT: &str = "wis-tab-adopted";

/// Whether the chrome of `caller` holds a webview living in `owner`.
fn holds(owner: &str, caller: &str, popout_origin: Option<&str>) -> bool {
    owner == caller || (owner == POPOUT_WINDOW_LABEL && popout_origin == Some(caller))
}

/// Whether the chrome of the window labelled `caller` holds `webview`.
pub(crate) fn held_by(app: &AppHandle, webview: &tauri::Webview, caller: &str) -> bool {
    let owner = webview.window().label().to_owned();
    let origin = crate::video_popout::origin_of(app, webview.label());
    holds(&owner, caller, origin.as_deref())
}

/// Runs `work` on the main thread and waits for it.
pub(crate) async fn on_main<T: Send + 'static>(
    app: &AppHandle,
    work: impl FnOnce() -> T + Send + 'static,
) -> WisResult<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(work());
    })
    .map_err(|err| WisError::InvalidInput {
        message: format!("run_on_main_thread: {err}"),
    })?;
    rx.await.map_err(|_| WisError::InvalidInput {
        message: "the main thread dropped the request".into(),
    })
}

/// What became of a tab's webview another window asked for.
pub(crate) enum Handover {
    /// The asking window holds it now.
    Kept,
    /// It was closed, for the asking window to build afresh.
    Closed,
}

enum Outcome {
    Held,
    Moved,
    Closed,
}

/// Hands the tab's webview to `window` at the given bounds, when the label is
/// the tab's own. `shows_tab` says whether that window shows the tab's
/// workspace, which a move needs.
pub(crate) async fn hand_over(
    app: &AppHandle,
    webview: tauri::Webview,
    tab: TabId,
    window: Window,
    shows_tab: bool,
    bounds: (f64, f64, f64, f64),
) -> WisResult<Handover> {
    if webview.label() != format!("tab-{}", tab.as_uuid()) {
        return Err(WisError::InvalidInput {
            message: "a tab's webview is labelled after the tab".into(),
        });
    }
    let asking = window.label().to_owned();
    let moving = app.clone();
    let outcome = on_main(app, move || {
        hand_over_here(&moving, &webview, &window, shows_tab, bounds)
    })
    .await??;
    match outcome {
        Outcome::Held => Ok(Handover::Kept),
        Outcome::Moved => {
            adopted(app, tab, &asking);
            Ok(Handover::Kept)
        }
        Outcome::Closed => {
            adopted(app, tab, &asking);
            Ok(Handover::Closed)
        }
    }
}

/// On the main thread.
fn hand_over_here(
    app: &AppHandle,
    webview: &tauri::Webview,
    window: &Window,
    shows_tab: bool,
    bounds: (f64, f64, f64, f64),
) -> WisResult<Outcome> {
    use tauri::Manager;

    if held_by(app, webview, window.label()) {
        return Ok(Outcome::Held);
    }
    if !shows_tab {
        return Err(WisError::InvalidInput {
            message: "the window does not show this tab's workspace".into(),
        });
    }
    if app.get_window(window.label()).is_none() {
        return Err(WisError::InvalidInput {
            message: "the window asking for the tab has closed".into(),
        });
    }

    #[cfg(target_os = "macos")]
    if reparent(app, webview, window, bounds) {
        return Ok(Outcome::Moved);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = bounds;

    crate::commands::destroy_tab_webview(app, webview).map_err(|err| WisError::InvalidInput {
        message: format!("handing the tab over failed: {err}"),
    })?;
    Ok(Outcome::Closed)
}

/// Moves the webview into `window`, hidden at the given bounds. False when
/// it could not move. On the main thread.
#[cfg(target_os = "macos")]
fn reparent(
    app: &AppHandle,
    webview: &tauri::Webview,
    window: &Window,
    (x, y, width, height): (f64, f64, f64, f64),
) -> bool {
    crate::video_popout::mark_media(webview);
    crate::video_popout::fold(app, webview.label());
    if let Err(err) = webview.hide() {
        log::warn!("hiding {} to hand it over failed: {err}", webview.label());
    }
    if let Err(err) = webview.reparent(window) {
        log::warn!("handing {} over failed: {err}", webview.label());
        return false;
    }
    crate::chrome::pane_container::wrap(webview);
    crate::chrome::pane_container::set_bounds(webview, x, y, width, height);
    crate::chrome::widget_panel::promote_panels_to_front(app, window.label());
    crate::chrome::overlay::promote_overlays_to_front(app, window.label());
    crate::video_popout::resume_media(webview);
    true
}

fn adopted(app: &AppHandle, tab: TabId, window: &str) {
    let payload = serde_json::json!({ "tab": tab, "window": window });
    if let Err(err) = app.emit(ADOPTED_EVENT, payload) {
        log::warn!("emit {ADOPTED_EVENT} failed: {err}");
    }
}

/// Closes a tab's webview when the window labelled `caller` holds it.
pub(crate) async fn close_held(
    app: &AppHandle,
    webview: tauri::Webview,
    caller: String,
) -> WisResult<()> {
    let closing = app.clone();
    on_main(app, move || {
        if !held_by(&closing, &webview, &caller) {
            return Ok(());
        }
        crate::commands::destroy_tab_webview(&closing, &webview)
    })
    .await?
    .map_err(|err| WisError::InvalidInput {
        message: format!("close webview failed: {err}"),
    })
}

/// Shows or hides a tab's webview for the window whose chrome holds it; a
/// call from any other window is ignored.
#[tauri::command]
pub async fn set_tab_webview_shown(
    app: AppHandle,
    window: Window,
    label: String,
    shown: bool,
) -> WisResult<()> {
    let Some(webview) = tab_webview(&app, &label)? else {
        return Ok(());
    };
    let (showing, caller) = (app.clone(), window.label().to_owned());
    on_main(&app, move || {
        if !held_by(&showing, &webview, &caller) {
            return Ok(());
        }
        if shown {
            webview.show()
        } else {
            webview.hide()
        }
    })
    .await?
    .map_err(|err| WisError::InvalidInput {
        message: format!("showing the tab failed: {err}"),
    })
}

/// The live webview of a `tab-` label.
pub(crate) fn tab_webview(app: &AppHandle, label: &str) -> WisResult<Option<tauri::Webview>> {
    use tauri::Manager;

    if !label.starts_with("tab-") {
        return Err(WisError::InvalidInput {
            message: "expected a tab webview label".into(),
        });
    }
    Ok(app.webviews().get(label).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_holds_its_own_webviews_and_its_popped_out_one() {
        assert!(holds("main", "main", None));
        assert!(!holds("win-2", "main", None), "handed to another window");
        assert!(holds(POPOUT_WINDOW_LABEL, "main", Some("main")));
        assert!(!holds(POPOUT_WINDOW_LABEL, "main", Some("win-2")));
        assert!(!holds(POPOUT_WINDOW_LABEL, "main", None));
    }
}
