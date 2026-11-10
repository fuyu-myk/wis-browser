//! A canvas tab's address follows the canvas it loads. Each load is written
//! into the tab, and a relaunch reopens the canvas shown last.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use tauri::{AppHandle, Manager};
use wis_core::{CanvasId, TabId, WorkspaceId};

use crate::state::AppState;

static DUE: LazyLock<Mutex<HashMap<String, (CanvasId, WorkspaceId)>>> =
    LazyLock::new(Default::default);

/// Called under the canvas memory lock as a tab loads a canvas.
pub(crate) fn loaded(label: &str, canvas: CanvasId, workspace: WorkspaceId) {
    DUE.lock()
        .expect("canvas addresses poisoned")
        .insert(label.to_owned(), (canvas, workspace));
}

pub(crate) fn due(label: &str) -> Option<(CanvasId, WorkspaceId)> {
    DUE.lock().expect("canvas addresses poisoned").remove(label)
}

/// For a tab that closed.
pub(crate) fn forget(label: &str) {
    due(label);
}

fn put_back(label: &str, canvas: CanvasId, workspace: WorkspaceId) {
    DUE.lock()
        .expect("canvas addresses poisoned")
        .entry(label.to_owned())
        .or_insert((canvas, workspace));
}

/// Writes the canvas the tab loaded last into its address, if one is due.
pub(crate) async fn follow(app: &AppHandle, label: &str) {
    let (Some((canvas, workspace)), Some(tab)) = (due(label), tab_of(label)) else {
        return;
    };
    let loading = {
        let state = app.state::<AppState>();
        let browser = state.browser.lock().await;
        browser.tab(tab).is_ok_and(|tab| tab.loading)
    };
    if loading {
        put_back(label, canvas, workspace);
        return;
    }

    let url = wis_core::canvas::board::canvas_url(canvas);
    crate::commands::note_in_page_navigation(app, tab, workspace, url, String::new()).await;
}

fn tab_of(label: &str) -> Option<TabId> {
    label
        .strip_prefix("tab-")
        .and_then(|id| uuid::Uuid::parse_str(id).ok())
        .map(TabId::from_uuid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_load_is_due_once_for_its_own_tab() {
        let label = format!("tab-{}", uuid::Uuid::new_v4());
        let workspace = WorkspaceId::new();
        let (first, last) = (CanvasId::new(), CanvasId::new());
        loaded(&label, first, workspace);
        loaded(&label, last, workspace);

        assert_eq!(due("tab-elsewhere"), None);
        assert_eq!(due(&label), Some((last, workspace)));
        assert_eq!(due(&label), None);
    }

    #[test]
    fn a_put_back_load_waits_unless_a_newer_one_came() {
        let label = format!("tab-{}", uuid::Uuid::new_v4());
        let workspace = WorkspaceId::new();
        let (older, newer) = (CanvasId::new(), CanvasId::new());
        put_back(&label, older, workspace);
        assert_eq!(due(&label), Some((older, workspace)));

        loaded(&label, newer, workspace);
        put_back(&label, older, workspace);
        assert_eq!(due(&label), Some((newer, workspace)));

        loaded(&label, newer, workspace);
        forget(&label);
        assert_eq!(due(&label), None);
    }

    #[test]
    fn only_tab_labels_name_a_tab() {
        let id = uuid::Uuid::new_v4();
        assert_eq!(tab_of(&format!("tab-{id}")), Some(TabId::from_uuid(id)));
        for refused in ["main", "tab-", "tab-nope", &id.to_string()] {
            assert_eq!(tab_of(refused), None, "{refused}");
        }
    }
}
