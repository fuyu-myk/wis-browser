//! Tabs doing work in the background: a download they started still running.
//! The chrome's sleep sweep and the archive spare them; the set goes out as
//! [`BUSY_EVENT`] whenever it changes.

use std::collections::BTreeSet;

use tauri::{AppHandle, Emitter, Manager, State};
use wis_core::{DownloadStatus, TabId, WisResult};

use crate::data::downloads::DownloadItem;
use crate::state::AppState;

const BUSY_EVENT: &str = "wis-tab-busy";

#[derive(Debug, Default)]
pub struct TabBusy {
    downloads: BTreeSet<TabId>,
}

impl TabBusy {
    pub fn ids(&self) -> BTreeSet<TabId> {
        self.downloads.clone()
    }

    /// Takes the tabs downloading now; returns whether the busy set changed.
    fn set_downloads(&mut self, tabs: BTreeSet<TabId>) -> bool {
        let changed = tabs != self.downloads;
        self.downloads = tabs;
        changed
    }
}

pub fn tab_of_label(label: &str) -> Option<TabId> {
    label
        .strip_prefix("tab-")
        .and_then(|id| uuid::Uuid::parse_str(id).ok())
        .map(TabId::from_uuid)
}

fn downloading(items: &[DownloadItem]) -> BTreeSet<TabId> {
    items
        .iter()
        .filter(|item| item.status == DownloadStatus::InProgress)
        .filter_map(|item| item.tab)
        .collect()
}

/// Brings the downloading tabs up to date with the download list, under its
/// lock so a refresh that read an older list cannot land after a newer one.
pub fn refresh_downloads(app: &AppHandle) {
    let state = app.state::<AppState>();
    let changed = {
        let items = state.downloads.lock().expect("downloads poisoned");
        let mut busy = state.tab_busy.lock().expect("tab_busy poisoned");
        busy.set_downloads(downloading(&items))
    };
    if changed {
        emit(app, &state);
    }
}

fn emit(app: &AppHandle, state: &AppState) {
    let ids = state.tab_busy.lock().expect("tab_busy poisoned").ids();
    if let Err(err) = app.emit(BUSY_EVENT, ids) {
        log::warn!("emit {BUSY_EVENT} failed: {err}");
    }
}

/// The tabs busy now, for the chrome's first render.
#[tauri::command]
pub async fn tab_busy_state(state: State<'_, AppState>) -> WisResult<Vec<TabId>> {
    let ids = state.tab_busy.lock().expect("tab_busy poisoned").ids();
    Ok(ids.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab() -> TabId {
        TabId::new()
    }

    fn download(tab: Option<TabId>, status: DownloadStatus) -> DownloadItem {
        let url = url::Url::parse("https://example.com/a.zip").unwrap();
        let mut item = DownloadItem::in_progress(&url, "a.zip".into(), None, false, None, tab);
        item.status = status;
        item
    }

    #[test]
    fn a_tab_label_names_its_tab_and_no_other_label_does() {
        let id = tab();
        assert_eq!(tab_of_label(&format!("tab-{}", id.as_uuid())), Some(id));
        assert_eq!(tab_of_label(&format!("peek-{}", id.as_uuid())), None);
        assert_eq!(tab_of_label("tab-not-a-uuid"), None);
        assert_eq!(tab_of_label("main"), None);
    }

    #[test]
    fn a_tab_is_busy_while_a_download_of_its_runs() {
        let (a, b, c) = (tab(), tab(), tab());
        let items = [
            download(Some(a), DownloadStatus::InProgress),
            download(Some(b), DownloadStatus::Completed),
            download(Some(c), DownloadStatus::Failed),
            download(None, DownloadStatus::InProgress),
            download(Some(a), DownloadStatus::InProgress),
        ];
        assert_eq!(downloading(&items), BTreeSet::from([a]));
    }

    #[test]
    fn the_set_changes_only_when_its_tabs_do() {
        let mut busy = TabBusy::default();
        let a = tab();
        assert!(busy.set_downloads(BTreeSet::from([a])));
        assert!(!busy.set_downloads(BTreeSet::from([a])));
        assert_eq!(busy.ids(), BTreeSet::from([a]));
        assert!(busy.set_downloads(BTreeSet::new()));
        assert!(busy.ids().is_empty());
    }
}
