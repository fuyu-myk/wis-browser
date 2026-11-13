//! Logins survive a restart even when no page reloads (a cookie set by fetch):
//! each saved container's session cookies are snapshotted every minute once
//! its store has been restored.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, OnceCell};

use tauri::{AppHandle, Manager};
use wis_core::{BrowserState, ContainerId};

use crate::state::AppState;

const EVERY: Duration = Duration::from_secs(60);

pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        super::purge_persisted_sessions(&app, false).await;
        let mut tick = tokio::time::interval(EVERY);
        tick.tick().await;
        loop {
            tick.tick().await;
            let state = app.state::<AppState>();
            let saved = saved_stores(&*state.browser.lock().await);
            for store in state.restored_cookies.kept(&saved).await {
                persist_session_cookies(&app, store).await;
            }
        }
    });
}

/// Snapshot a saved container's in-memory session cookies and save them to
/// storage. Only a container restored this run is saved, so a store is never
/// saved over before its restore, nor a deleted container's written back.
/// No-op off macOS.
pub async fn persist_session_cookies(app: &AppHandle, container: ContainerId) {
    #[cfg(target_os = "macos")]
    {
        let restored = &app.state::<AppState>().restored_cookies;
        if !restored.is_restored(container).await || !super::persistence_enabled(app).await {
            return;
        }

        let bytes = crate::data::site_store::store_identity(container);
        let records = match super::snapshot_session_cookies_mac(app, bytes).await {
            Ok(r) => r,
            Err(err) => {
                log::warn!("session-cookie snapshot for {container} failed: {err}");
                return;
            }
        };
        if records.is_empty() {
            return;
        }

        let Some(sealed) = super::seal_cookies(&records) else {
            return;
        };
        if !restored.is_restored(container).await {
            return;
        }

        let storage = app.state::<AppState>().storage.clone();
        let _ =
            tokio::task::spawn_blocking(move || storage.save_session_cookies(container, &sealed))
                .await;
    }

    #[cfg(not(target_os = "macos"))]
    let _ = (app, container);
}

/// Restore a container's saved session cookies into its WebKit data store.
/// Call before the container's first page loads. False when saved cookies
/// could not be put back. No-op off macOS / when none.
pub async fn restore_session_cookies(app: &AppHandle, container: ContainerId) -> bool {
    #[cfg(target_os = "macos")]
    {
        if !super::persistence_enabled(app).await {
            return true;
        }

        let storage = app.state::<AppState>().storage.clone();
        let json = tokio::task::spawn_blocking(move || {
            storage.load_session_cookies(container, super::SESSION_COOKIE_TTL_DAYS)
        })
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
        let Some(sealed) = json else { return true };
        let Some(records) = super::open_cookies(&sealed) else {
            return true;
        };
        if records.is_empty() {
            return true;
        }

        let bytes = crate::data::site_store::store_identity(container);
        let restoring = super::restore_session_cookies_mac(app, bytes, records);
        match tokio::time::timeout(RESTORE_WAIT, restoring).await {
            Ok(Ok(())) => true,
            Ok(Err(err)) => {
                log::warn!("session-cookie restore for {container} failed: {err}");
                false
            }
            Err(_) => {
                log::warn!("session-cookie restore for {container} timed out");
                false
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, container);
        true
    }
}

/// Tabs of a container wait this long at most for its restore.
#[cfg(target_os = "macos")]
const RESTORE_WAIT: Duration = Duration::from_secs(5);

fn saved_stores(browser: &BrowserState) -> HashSet<ContainerId> {
    browser
        .containers
        .iter()
        .filter(|c| !c.is_private())
        .map(|c| c.id)
        .collect()
}

/// The containers whose saved session cookies were restored this run, once
/// each. A tab opened while its container's restore runs waits for it. A
/// restore that did not finish is never saved over.
#[derive(Default)]
pub struct RestoredCookies(Mutex<HashMap<ContainerId, Arc<OnceCell<bool>>>>);

impl RestoredCookies {
    pub async fn once<F: Future<Output = bool>>(
        &self,
        container: ContainerId,
        restore: impl FnOnce() -> F,
    ) {
        let cell = {
            let mut cells = self.0.lock().await;
            let cell = cells.entry(container).or_default();
            if cell.get() == Some(&false) {
                *cell = Arc::default();
            }
            cell.clone()
        };
        cell.get_or_init(restore).await;
    }

    pub async fn is_restored(&self, container: ContainerId) -> bool {
        self.0
            .lock()
            .await
            .get(&container)
            .is_some_and(|cell| cell.get() == Some(&true))
    }

    pub async fn forget(&self, container: ContainerId) {
        self.0.lock().await.remove(&container);
    }

    /// The restored stores still saved. A deleted container drops out, so its
    /// cookies are never written back.
    async fn kept(&self, saved: &HashSet<ContainerId>) -> Vec<ContainerId> {
        let mut cells = self.0.lock().await;
        cells.retain(|id, _| saved.contains(id));
        cells
            .iter()
            .filter(|(_, cell)| cell.get() == Some(&true))
            .map(|(id, _)| *id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use wis_core::AccentColor;

    async fn restore(restored: &RestoredCookies, container: ContainerId) {
        restored.once(container, || async { true }).await;
    }

    #[tokio::test]
    async fn a_deleted_workspace_s_store_drops_out() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let (state, own) = state.with_new_container_for(work.id).expect("own");
        let home = state.workspaces[0].container_id;
        let restored = RestoredCookies::default();
        restore(&restored, home).await;
        restore(&restored, own.id).await;
        let state = state.with_workspace_removed(work.id).expect("removed");

        assert_eq!(restored.kept(&saved_stores(&state)).await, [home]);
        assert!(!restored.is_restored(own.id).await, "and stays out");
    }

    #[tokio::test]
    async fn a_private_store_is_never_snapshotted() {
        let (state, private) = BrowserState::new_with_defaults()
            .with_new_private_workspace("Private".into(), AccentColor::Mint);
        let restored = RestoredCookies::default();
        restore(&restored, private.container_id).await;
        assert!(restored.kept(&saved_stores(&state)).await.is_empty());
    }

    #[tokio::test]
    async fn a_second_tab_waits_for_the_restore_in_flight() {
        let restored = RestoredCookies::default();
        let container = ContainerId::new();
        let order = Mutex::new(Vec::new());
        let note = |what| order.lock().unwrap().push(what);
        let (done, finishing) = tokio::sync::oneshot::channel::<()>();

        let first = restored.once(container, || async {
            finishing.await.ok();
            note("restored");
            true
        });
        let second = async {
            tokio::task::yield_now().await;
            restored
                .once(container, || async {
                    note("restored again");
                    true
                })
                .await;
            note("second tab loads");
        };
        let finish = async {
            tokio::task::yield_now().await;
            tokio::task::yield_now().await;
            assert!(
                !restored.is_restored(container).await,
                "not saved mid-restore"
            );
            done.send(()).ok();
        };
        tokio::join!(first, second, finish);

        assert_eq!(*order.lock().unwrap(), ["restored", "second tab loads"]);
        assert!(restored.is_restored(container).await);
        restored.forget(container).await;
        assert!(!restored.is_restored(container).await);
    }

    #[tokio::test]
    async fn a_restore_that_did_not_finish_is_never_saved_over() {
        let restored = RestoredCookies::default();
        let container = ContainerId::new();
        restored.once(container, || async { false }).await;
        let saved = HashSet::from([container]);

        assert!(!restored.is_restored(container).await);
        assert!(restored.kept(&saved).await.is_empty());

        restored.once(container, || async { true }).await;
        assert!(
            restored.is_restored(container).await,
            "the next tab retries"
        );
        assert_eq!(restored.kept(&saved).await, [container]);
    }
}
