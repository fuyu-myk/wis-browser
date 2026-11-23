//! The end of a download the engine runs. On macOS a download whose web view
//! closes under it still finishes, but Tauri drops a closed web view's
//! download events, so the patched wry reports each end by destination and
//! that alone ends the listed download, matched exactly.

#[cfg(target_os = "macos")]
use std::path::Path;

use tauri::AppHandle;
use url::Url;
#[cfg(target_os = "macos")]
use wis_core::DownloadStatus;

#[cfg(target_os = "macos")]
use super::{finish_where, DownloadItem};

/// The web view's own report of a download's end. On macOS it only tells
/// Save as of a download that never started; [`watch`] ends the rest.
#[cfg(target_os = "macos")]
pub(super) fn finished(app: &AppHandle, url: &Url, success: bool) {
    crate::pages::save_url::finished_untracked(app, url, success);
}

#[cfg(not(target_os = "macos"))]
pub(super) fn finished(app: &AppHandle, url: &Url, success: bool) {
    super::on_finished(app, url, success);
}

/// Ends each listed download as the engine reports it, by its destination.
#[cfg(target_os = "macos")]
pub(crate) fn watch(app: &AppHandle) {
    let app = app.clone();
    if !wry::on_download_ended(move |path, success| {
        finish_where(&app, |item| writing_to(item, Path::new(path)), success);
    }) {
        log::warn!("download end hook was already set");
    }
}

#[cfg(target_os = "macos")]
fn writing_to(item: &DownloadItem, path: &Path) -> bool {
    item.stop.is_none() && item.status == DownloadStatus::InProgress && item.path == path
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use super::*;

    fn item(path: &str, stop: bool) -> DownloadItem {
        let url = Url::parse("https://example.com/a.zip").unwrap();
        let stop = stop.then(Arc::default);
        DownloadItem::in_progress(&url, PathBuf::from(path), None, false, stop, None)
    }

    #[test]
    fn an_engine_download_still_running_ends_by_its_path() {
        assert!(writing_to(&item("/d/a.zip", false), Path::new("/d/a.zip")));
        assert!(!writing_to(&item("/d/a.zip", false), Path::new("/d/b.zip")));
    }

    #[test]
    fn a_fetch_wis_runs_or_a_download_already_over_is_left_alone() {
        assert!(!writing_to(&item("/d/a.zip", true), Path::new("/d/a.zip")));
        let mut done = item("/d/a.zip", false);
        done.status = DownloadStatus::Completed;
        assert!(!writing_to(&done, Path::new("/d/a.zip")));
    }
}
