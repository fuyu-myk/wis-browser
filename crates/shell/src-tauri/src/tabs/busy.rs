//! Tabs doing work in the background: a download they started still running,
//! the camera, microphone or screen in use, or data still being sent
//! ([`crate::tabs::sending`]). The chrome's sleep sweep and the archive spare
//! them; the set goes out as [`BUSY_EVENT`] whenever it changes.

use std::collections::BTreeSet;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use wis_core::{DownloadStatus, TabId, WisResult};

use crate::data::downloads::DownloadItem;
use crate::state::AppState;

const BUSY_EVENT: &str = "wis-tab-busy";

#[derive(Debug, Default)]
pub struct TabBusy {
    downloads: BTreeSet<TabId>,
    capturing: BTreeSet<TabId>,
    sending: BTreeSet<TabId>,
    /// Counts the changes, so the chrome keeps the newest of snapshots sent
    /// from different threads.
    seq: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BusySnapshot {
    seq: u64,
    ids: Vec<TabId>,
}

impl TabBusy {
    pub fn ids(&self) -> BTreeSet<TabId> {
        let mut ids = self.downloads.clone();
        ids.extend(&self.capturing);
        ids.extend(&self.sending);
        ids
    }

    /// Applies `change`; returns whether the busy set changed.
    fn update(&mut self, change: impl FnOnce(&mut Self)) -> bool {
        let before = self.ids();
        change(self);
        let changed = self.ids() != before;
        if changed {
            self.seq += 1;
        }
        changed
    }

    fn snapshot(&self) -> BusySnapshot {
        BusySnapshot {
            seq: self.seq,
            ids: self.ids().into_iter().collect(),
        }
    }

    /// Takes the tabs downloading now; returns whether the busy set changed.
    fn set_downloads(&mut self, tabs: BTreeSet<TabId>) -> bool {
        self.update(|busy| busy.downloads = tabs)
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
            .then(|| busy.snapshot())
    };
    if let Some(snapshot) = changed {
        emit(app, snapshot);
    }
}

/// Notes whether a tab is using the camera, microphone or screen.
#[cfg(target_os = "macos")]
pub fn set_capturing(app: &AppHandle, tab: TabId, on: bool) {
    let state = app.state::<AppState>();
    let changed = {
        let mut busy = state.tab_busy.lock().expect("tab_busy poisoned");
        if busy.capturing.contains(&tab) == on {
            return;
        }
        let changed = busy.update(|busy| {
            if on {
                busy.capturing.insert(tab);
            } else {
                busy.capturing.remove(&tab);
            }
        });
        changed.then(|| busy.snapshot())
    };
    if let Some(snapshot) = changed {
        emit(app, snapshot);
    }
}

/// Every couple of seconds, brings the tabs sending data up to date and lets
/// go of tabs whose web view is gone.
#[cfg(target_os = "macos")]
pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(2));
        loop {
            tick.tick().await;
            refresh_sending(&app);
        }
    });
}

#[cfg(target_os = "macos")]
fn refresh_sending(app: &AppHandle) {
    let live: std::collections::HashSet<String> = app
        .webviews()
        .into_keys()
        .filter(|label| label.starts_with("tab-"))
        .collect();
    let sending = crate::tabs::sending::busy_tabs(&live);
    let alive: BTreeSet<TabId> = live
        .iter()
        .filter_map(|label| tab_of_label(label))
        .collect();
    let state = app.state::<AppState>();
    let changed = {
        let mut busy = state.tab_busy.lock().expect("tab_busy poisoned");
        let changed = busy.update(|busy| {
            busy.sending = sending;
            busy.capturing.retain(|tab| alive.contains(tab));
        });
        changed.then(|| busy.snapshot())
    };
    if let Some(snapshot) = changed {
        emit(app, snapshot);
    }
}

fn emit(app: &AppHandle, snapshot: BusySnapshot) {
    if let Err(err) = app.emit(BUSY_EVENT, snapshot) {
        log::warn!("emit {BUSY_EVENT} failed: {err}");
    }
}

/// The tabs busy now, for the chrome's first render.
#[tauri::command]
pub async fn tab_busy_state(state: State<'_, AppState>) -> WisResult<BusySnapshot> {
    Ok(state.tab_busy.lock().expect("tab_busy poisoned").snapshot())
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
    fn a_tab_stays_busy_while_any_work_of_its_goes_on() {
        let mut busy = TabBusy::default();
        let a = tab();
        assert!(busy.set_downloads(BTreeSet::from([a])));
        assert!(!busy.update(|b| {
            b.capturing.insert(a);
        }));
        assert!(!busy.set_downloads(BTreeSet::new()));
        assert!(!busy.update(|b| b.sending = BTreeSet::from([a])));
        assert!(!busy.update(|b| {
            b.capturing.remove(&a);
        }));
        assert!(busy.update(|b| b.sending.clear()));
        assert!(busy.ids().is_empty());
    }

    #[test]
    fn each_change_counts_up_so_an_older_snapshot_is_known() {
        let mut busy = TabBusy::default();
        let a = tab();
        assert_eq!(busy.snapshot().seq, 0);
        busy.set_downloads(BTreeSet::from([a]));
        busy.set_downloads(BTreeSet::from([a]));
        let snapshot = busy.snapshot();
        assert_eq!((snapshot.seq, snapshot.ids), (1, vec![a]));
        busy.set_downloads(BTreeSet::new());
        assert_eq!(busy.snapshot().seq, 2);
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
