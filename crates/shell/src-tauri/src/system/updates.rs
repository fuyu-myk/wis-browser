//! Updates: checked at launch and every few hours, downloaded in the
//! background to the cache folder, then offered with a "restart to update"
//! notice. Restarting installs the cached package, which the updater checks
//! against the release key again first.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use wis_core::{WisError, WisResult};

pub(crate) const UPDATE_EVENT: &str = "wis-update-status";
const FIRST_CHECK: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const LIMIT: Duration = Duration::from_secs(30 * 60);
const FOLDER: &str = "updates";
const SUFFIX: &str = ".update";
const PART: &str = ".part";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Ready {
        version: String,
        notes: Option<String>,
        dismissed: bool,
    },
    Installing {
        version: String,
    },
    Failed {
        message: String,
    },
}

struct Pending {
    update: Update,
    path: PathBuf,
}

#[derive(Default)]
pub(crate) struct Updates {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    status: UpdateStatus,
    pending: Option<Pending>,
    checking: bool,
    fake: bool,
}

fn lock(updates: &Updates) -> MutexGuard<'_, Inner> {
    updates.inner.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts the checks. Debug builds check nothing, but with
/// `WIS_FAKE_UPDATE=<version>` they show that version as ready, to try the
/// notice; its Restart quits.
pub(crate) fn start(app: &AppHandle) {
    if cfg!(debug_assertions) {
        if let Some(version) = std::env::var("WIS_FAKE_UPDATE")
            .ok()
            .filter(|v| !v.is_empty())
        {
            let updates = app.state::<Updates>();
            let mut inner = lock(&updates);
            inner.fake = true;
            inner.status = UpdateStatus::Ready {
                version,
                notes: Some("A pretend update, from WIS_FAKE_UPDATE.".into()),
                dismissed: false,
            };
        }
        return;
    }

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(dir) = cache_dir(&app) {
            let _ = tauri::async_runtime::spawn_blocking(move || clear_cache(&dir)).await;
        }
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            check(&app).await;
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// Looks for a newer release and downloads it, unless one is ready or a
/// check is already running.
async fn check(app: &AppHandle) {
    let updates = app.state::<Updates>();
    {
        let mut inner = lock(&updates);
        if inner.checking || matches!(inner.status, UpdateStatus::Ready { .. }) {
            return;
        }

        inner.checking = true;
        inner.status = UpdateStatus::Checking;
    }
    emit(app, &UpdateStatus::Checking);

    let outcome = tokio::time::timeout(LIMIT, fetch(app))
        .await
        .unwrap_or_else(|_| Err("the update check took too long".to_string()));
    let status = {
        let mut inner = lock(&updates);
        inner.checking = false;
        inner.status = match outcome {
            Ok(Some((pending, status))) => {
                inner.pending = Some(pending);
                status
            }
            Ok(None) => UpdateStatus::UpToDate,
            Err(message) => {
                log::warn!("update check: {message}");
                UpdateStatus::Failed { message }
            }
        };
        inner.status.clone()
    };
    emit(app, &status);
}

async fn fetch(app: &AppHandle) -> Result<Option<(Pending, UpdateStatus)>, String> {
    // On Windows the installer ends the process without the usual exit.
    let hook = app.clone();
    let checked = app
        .updater_builder()
        .on_before_exit(move || {
            crate::flush_before_exit(&hook);
            crate::canvas::page::quit(&hook);
        })
        .build()
        .map_err(|err| err.to_string())?
        .check()
        .await
        .map_err(|err| format!("could not check for updates: {err}"))?;
    let Some(update) = checked else {
        return Ok(None);
    };
    let name = file_name(&update.version)
        .ok_or_else(|| "the update names a version Wis cannot use".to_string())?;
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|err| format!("could not download Wis {}: {err}", update.version))?;
    let dir = cache_dir(app)?;
    let path = dir.join(&name);
    tauri::async_runtime::spawn_blocking(move || keep(&dir, &name, &bytes))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| format!("could not keep the update: {err}"))?;
    let status = UpdateStatus::Ready {
        version: update.version.clone(),
        notes: update.body.clone().filter(|notes| !notes.trim().is_empty()),
        dismissed: false,
    };
    Ok(Some((Pending { update, path }, status)))
}

fn cache_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_cache_dir()
        .map(|dir| dir.join(FOLDER))
        .map_err(|err| err.to_string())
}

/// The cache file for `version`, or `None` for an unknown version.
fn file_name(version: &str) -> Option<String> {
    let usable = !version.is_empty()
        && version.len() <= 64
        && !version.starts_with('.')
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    usable.then(|| format!("wis-{version}{SUFFIX}"))
}

fn keep(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    clear_cache(dir);
    let part = dir.join(format!("{name}{PART}"));
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, dir.join(name))
}

fn clear_cache(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let ours = name.starts_with("wis-") && (name.ends_with(SUFFIX) || name.ends_with(PART));
        if ours {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn emit(app: &AppHandle, status: &UpdateStatus) {
    if let Err(err) = app.emit(UPDATE_EVENT, status) {
        log::warn!("update status: {err}");
    }
}

#[tauri::command]
pub(crate) fn update_status(updates: State<'_, Updates>) -> UpdateStatus {
    lock(&updates).status.clone()
}

/// Checks now (Settings), unless one is ready or running; the outcome arrives
/// as an [`UPDATE_EVENT`].
#[tauri::command]
pub(crate) fn update_check_now(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    tauri::async_runtime::spawn(async move { check(&app).await });
}

/// The card stays hidden until the next launch; Settings still offers it.
#[tauri::command]
pub(crate) fn update_dismiss(app: AppHandle, updates: State<'_, Updates>) {
    let status = {
        let mut inner = lock(&updates);
        if let UpdateStatus::Ready { dismissed, .. } = &mut inner.status {
            *dismissed = true;
        }
        inner.status.clone()
    };
    emit(&app, &status);
}

/// Installs the downloaded update and restarts into it. A second call while
/// one installs does nothing.
#[tauri::command]
pub(crate) async fn update_restart(app: AppHandle, updates: State<'_, Updates>) -> WisResult<()> {
    let (pending, version) = {
        let mut inner = lock(&updates);
        if inner.fake {
            drop(inner);
            log::info!("WIS_FAKE_UPDATE: quitting instead of restarting");
            app.exit(0);
            return Ok(());
        }

        let version = match &inner.status {
            UpdateStatus::Ready { version, .. } => version.clone(),
            UpdateStatus::Installing { .. } => return Ok(()),
            _ => String::new(),
        };
        let pending = inner.pending.take().ok_or_else(|| WisError::InvalidInput {
            message: "no update is ready".into(),
        })?;
        inner.status = UpdateStatus::Installing {
            version: version.clone(),
        };
        (pending, version)
    };
    emit(&app, &UpdateStatus::Installing { version });

    let Pending { update, path } = pending;
    let installed = tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(&path).map_err(|err| err.to_string())?;
        let result = update.install(bytes).map_err(|err| err.to_string());
        let _ = std::fs::remove_file(&path);
        result
    })
    .await
    .map_err(|err| err.to_string())
    .and_then(|result| result);
    if let Err(message) = installed {
        let status = UpdateStatus::Failed {
            message: format!("could not install the update: {message}"),
        };
        lock(&updates).status = status.clone();
        emit(&app, &status);
        return Err(WisError::PersistenceFailed {
            reason: "could not install the update".into(),
        });
    }

    app.request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_from_the_manifest_becomes_a_file_name_only_when_safe() {
        assert_eq!(file_name("0.5.0").as_deref(), Some("wis-0.5.0.update"));
        assert_eq!(
            file_name("1.0.0-beta.2+7").as_deref(),
            Some("wis-1.0.0-beta.2+7.update")
        );
        for bad in [
            "",
            "../0.5.0",
            "0.5/0",
            ".hidden",
            "0.5.0 ",
            &"9".repeat(65),
        ] {
            assert_eq!(file_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn keeping_an_update_clears_the_others_and_leaves_other_files() {
        let dir = std::env::temp_dir().join(format!("wis-update-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["wis-0.4.0.update", "wis-0.4.9.update.part", "notes.txt"] {
            std::fs::write(dir.join(name), b"old").unwrap();
        }
        keep(&dir, "wis-0.5.0.update", b"new").unwrap();
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["notes.txt", "wis-0.5.0.update"]);
        assert_eq!(std::fs::read(dir.join("wis-0.5.0.update")).unwrap(), b"new");
        clear_cache(&dir);
        assert!(!dir.join("wis-0.5.0.update").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_chrome_reads_the_status_by_its_state() {
        let ready = UpdateStatus::Ready {
            version: "0.5.0".into(),
            notes: None,
            dismissed: false,
        };
        assert_eq!(
            serde_json::to_value(ready).unwrap(),
            serde_json::json!({"state": "ready", "version": "0.5.0", "notes": null, "dismissed": false})
        );
        assert_eq!(
            serde_json::to_value(UpdateStatus::UpToDate).unwrap(),
            serde_json::json!({"state": "up_to_date"})
        );
        assert_eq!(
            serde_json::to_value(UpdateStatus::Installing {
                version: "0.5.0".into()
            })
            .unwrap(),
            serde_json::json!({"state": "installing", "version": "0.5.0"})
        );
    }
}
