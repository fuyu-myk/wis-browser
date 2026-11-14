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
/// saved over before its restore, nor a deleted container's written back. An
/// empty snapshot drops the saved one (signed out) only while a page holds the
/// store: one no page holds may have lost its session. No-op off macOS.
pub async fn persist_session_cookies(app: &AppHandle, container: ContainerId) {
    #[cfg(target_os = "macos")]
    {
        let state = app.state::<AppState>();
        let restored = &state.restored_cookies;
        if !restored.is_restored(container).await || !super::persistence_enabled(app).await {
            return;
        }
        let lock = restored.lock_of(container);
        let _held = lock.lock().await;
        let saved = match snapshot(app, container).await {
            Ok(records) if records.is_empty() && live(app, container).await => {
                drop_snapshot(app, container, None).await
            }
            Ok(records) if records.is_empty() => Ok(()),
            Ok(records) => save(app, container, &records).await,
            Err(err) => Err(err),
        };
        if let Err(err) = saved {
            log::warn!("session cookies of {container} not saved: {err}");
        }
    }

    #[cfg(not(target_os = "macos"))]
    let _ = (app, container);
}

#[cfg(target_os = "macos")]
async fn snapshot(
    app: &AppHandle,
    container: ContainerId,
) -> Result<Vec<super::SessionCookie>, String> {
    let bytes = crate::data::site_store::store_identity(container);
    let snapshot = super::snapshot_session_cookies_mac(app, bytes);
    match tokio::time::timeout(SNAPSHOT_WAIT, snapshot).await {
        Ok(records) => records,
        Err(_) => Err("the snapshot timed out".to_string()),
    }
}

/// Seals and saves `records` unless the container stopped being restored or
/// staying signed in was turned off. The caller holds the container's lock.
#[cfg(target_os = "macos")]
async fn save(
    app: &AppHandle,
    container: ContainerId,
    records: &[super::SessionCookie],
) -> Result<(), String> {
    let sealed = super::seal_cookies(records).ok_or("the cookies could not be sealed")?;
    let state = app.state::<AppState>();
    if !state.restored_cookies.is_restored(container).await
        || !super::persistence_enabled(app).await
    {
        return Ok(());
    }
    let storage = state.storage.clone();
    tokio::task::spawn_blocking(move || storage.save_session_cookies(container, &sealed))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

/// What a cookie clear does to a container's saved snapshot.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AfterClear {
    Resync,
    Delete,
    /// The store may have lost its session.
    DeleteIfSavedSince(chrono::DateTime<chrono::Utc>),
}

#[cfg(any(target_os = "macos", test))]
fn after_clear(live: bool, since: Option<chrono::DateTime<chrono::Utc>>) -> AfterClear {
    match (live, since) {
        (_, None) => AfterClear::Delete,
        (true, Some(_)) => AfterClear::Resync,
        (false, Some(since)) => AfterClear::DeleteIfSavedSince(since),
    }
}

/// Clears a saved container's cookies with `clear` (all of them when `since`
/// is `None`) and brings its saved snapshot in line. Neither a restore nor a
/// snapshot runs in between.
#[cfg(target_os = "macos")]
pub async fn clearing_cookies<F: Future<Output = Result<(), String>>>(
    app: &AppHandle,
    container: ContainerId,
    since: Option<chrono::DateTime<chrono::Utc>>,
    clear: impl FnOnce() -> F,
) -> Result<(), String> {
    let lock = app.state::<AppState>().restored_cookies.lock_of(container);
    let _held = lock.lock().await;
    let cleared = clear().await;
    let live = cleared.is_ok() && live(app, container).await;
    let followed = match after_clear(live, since) {
        AfterClear::Resync => resync(app, container).await,
        AfterClear::Delete => drop_snapshot(app, container, None).await,
        AfterClear::DeleteIfSavedSince(since) => drop_snapshot(app, container, Some(since)).await,
    };
    cleared.and(followed)
}

/// Deletes one site's data from a saved container with `delete`, and that
/// site's cookies from its saved snapshot.
#[cfg(target_os = "macos")]
pub async fn deleting_site<F: Future<Output = Result<(), String>>>(
    app: &AppHandle,
    container: ContainerId,
    site: &str,
    delete: impl FnOnce() -> F,
) -> Result<(), String> {
    let lock = app.state::<AppState>().restored_cookies.lock_of(container);
    let _held = lock.lock().await;
    let deleted = delete().await;
    let followed = if deleted.is_ok() && live(app, container).await {
        resync(app, container).await
    } else {
        drop_site(app, container, site).await
    };
    deleted.and(followed)
}

/// Deletes a deleted container's saved snapshot, after any save in flight.
pub async fn forget_snapshot(app: &AppHandle, container: ContainerId) {
    let state = app.state::<AppState>();
    let lock = state.restored_cookies.lock_of(container);
    let _held = lock.lock().await;
    let storage = state.storage.clone();
    match tokio::task::spawn_blocking(move || storage.delete_session_cookies(container)).await {
        Ok(Ok(())) => {}
        Ok(Err(err)) => log::warn!("container {container}'s session cookies stay: {err}"),
        Err(err) => log::warn!("deleting container {container}'s session cookies panicked: {err}"),
    }
}

/// Restored this run, with a page holding the store, so its session is the
/// one the snapshot was taken from.
#[cfg(target_os = "macos")]
async fn live(app: &AppHandle, container: ContainerId) -> bool {
    let state = app.state::<AppState>();
    if !state.restored_cookies.is_restored(container).await {
        return false;
    }
    let labels = super::tab_labels(
        &state
            .webview_containers
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        container,
        crate::canvas::page::is_canvas_tab,
    );
    labels.iter().any(|label| app.get_webview(label).is_some())
}

/// Saves the live store's session cookies over the snapshot; when none are
/// left, or they cannot be read or saved, the snapshot goes.
#[cfg(target_os = "macos")]
async fn resync(app: &AppHandle, container: ContainerId) -> Result<(), String> {
    if !super::persistence_enabled(app).await {
        return drop_snapshot(app, container, None).await;
    }
    let saved = match snapshot(app, container).await {
        Ok(records) if !records.is_empty() => save(app, container, &records).await,
        Ok(_) => return drop_snapshot(app, container, None).await,
        Err(err) => Err(err),
    };
    match saved {
        Ok(()) => Ok(()),
        Err(err) => {
            log::warn!("session cookies of {container} not resynced: {err}");
            drop_snapshot(app, container, None).await
        }
    }
}

/// Takes `site`'s cookies out of the saved snapshot; one that cannot be read
/// or sealed again is dropped.
#[cfg(target_os = "macos")]
async fn drop_site(app: &AppHandle, container: ContainerId, site: &str) -> Result<(), String> {
    let storage = app.state::<AppState>().storage.clone();
    let loaded = tokio::task::spawn_blocking(move || {
        storage.load_session_cookies(container, super::SESSION_COOKIE_TTL_DAYS)
    })
    .await
    .map_err(|err| err.to_string())
    .and_then(|loaded| loaded.map_err(|err| err.to_string()));
    let sealed = match loaded {
        Ok(Some(sealed)) => sealed,
        Ok(None) => return Ok(()),
        Err(err) => {
            log::warn!("session cookies of {container} unreadable: {err}");
            return drop_snapshot(app, container, None).await;
        }
    };
    let Some(records) = super::open_cookies(&sealed) else {
        return drop_snapshot(app, container, None).await;
    };
    let before = records.len();
    let kept = super::without_site(records, site);
    if kept.len() == before {
        return Ok(());
    }

    let resealed = (!kept.is_empty())
        .then(|| super::seal_cookies(&kept))
        .flatten();
    let Some(resealed) = resealed else {
        return drop_snapshot(app, container, None).await;
    };
    let storage = app.state::<AppState>().storage.clone();
    let saved =
        tokio::task::spawn_blocking(move || storage.save_session_cookies(container, &resealed))
            .await;
    match saved {
        Ok(Ok(())) => Ok(()),
        _ => drop_snapshot(app, container, None).await,
    }
}

/// Deletes the saved snapshot (only if saved at or after `since`, when given).
#[cfg(target_os = "macos")]
async fn drop_snapshot(
    app: &AppHandle,
    container: ContainerId,
    since: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<(), String> {
    let storage = app.state::<AppState>().storage.clone();
    let dropped = tokio::task::spawn_blocking(move || match since {
        None => storage.delete_session_cookies(container),
        Some(since) => storage.delete_session_cookies_saved_since(container, since),
    })
    .await;
    match dropped {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) => {
            log::warn!("session-cookie snapshot for {container} stayed: {err}");
            Err(SNAPSHOT_STAYED.to_string())
        }
        Err(err) => {
            log::warn!("session-cookie snapshot for {container} stayed: {err}");
            Err(SNAPSHOT_STAYED.to_string())
        }
    }
}

#[cfg(target_os = "macos")]
const SNAPSHOT_STAYED: &str = "the saved sign-ins could not be removed";

/// Restore a container's saved session cookies into its WebKit data store.
/// Call before the container's first page loads. False when saved cookies
/// could not be put back. No-op off macOS / when none.
pub async fn restore_session_cookies(app: &AppHandle, container: ContainerId) -> bool {
    #[cfg(target_os = "macos")]
    {
        if !super::persistence_enabled(app).await {
            return true;
        }

        let lock = app.state::<AppState>().restored_cookies.lock_of(container);
        let _held = lock.lock().await;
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

/// A snapshot holds its container's lock, so one WebKit never answers
/// cannot stall that container's clears.
#[cfg(target_os = "macos")]
const SNAPSHOT_WAIT: Duration = Duration::from_secs(5);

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
pub struct RestoredCookies {
    cells: Mutex<HashMap<ContainerId, Arc<OnceCell<bool>>>>,
    /// One per container, held across a restore, a snapshot and its save, a
    /// clear with its change to the saved snapshot, and a deleted container's
    /// snapshot drop, so none of them interleave.
    locks: std::sync::Mutex<HashMap<ContainerId, Arc<Mutex<()>>>>,
}

impl RestoredCookies {
    pub async fn once<F: Future<Output = bool>>(
        &self,
        container: ContainerId,
        restore: impl FnOnce() -> F,
    ) {
        let cell = {
            let mut cells = self.cells.lock().await;
            let cell = cells.entry(container).or_default();
            if cell.get() == Some(&false) {
                *cell = Arc::default();
            }
            cell.clone()
        };
        cell.get_or_init(restore).await;
    }

    pub fn lock_of(&self, container: ContainerId) -> Arc<Mutex<()>> {
        self.locks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(container)
            .or_default()
            .clone()
    }

    pub async fn is_restored(&self, container: ContainerId) -> bool {
        self.cells
            .lock()
            .await
            .get(&container)
            .is_some_and(|cell| cell.get() == Some(&true))
    }

    pub async fn forget(&self, container: ContainerId) {
        self.cells.lock().await.remove(&container);
    }

    /// The restored stores still saved. A deleted container drops out, so its
    /// cookies are never written back.
    async fn kept(&self, saved: &HashSet<ContainerId>) -> Vec<ContainerId> {
        self.locks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|id, lock| saved.contains(id) || Arc::strong_count(lock) > 1);
        let mut cells = self.cells.lock().await;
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

    #[test]
    fn a_cleared_store_s_snapshot_follows_it() {
        let since = chrono::Utc::now();
        assert_eq!(after_clear(true, None), AfterClear::Delete);
        assert_eq!(after_clear(false, None), AfterClear::Delete);
        assert_eq!(after_clear(true, Some(since)), AfterClear::Resync);
        assert_eq!(
            after_clear(false, Some(since)),
            AfterClear::DeleteIfSavedSince(since),
            "with no live session the snapshot goes only if saved within the range"
        );
    }

    #[tokio::test]
    async fn a_container_s_lock_is_shared_and_kept_while_held() {
        let restored = RestoredCookies::default();
        let (a, b) = (ContainerId::new(), ContainerId::new());
        assert!(Arc::ptr_eq(&restored.lock_of(a), &restored.lock_of(a)));
        assert!(!Arc::ptr_eq(&restored.lock_of(a), &restored.lock_of(b)));

        let held = restored.lock_of(a);
        restored.kept(&HashSet::new()).await;
        assert!(
            Arc::ptr_eq(&held, &restored.lock_of(a)),
            "a held lock stays"
        );
        let gone = Arc::downgrade(&restored.lock_of(b));
        restored.kept(&HashSet::new()).await;
        assert!(
            gone.upgrade().is_none(),
            "a deleted container's free lock goes"
        );
    }

    #[tokio::test]
    async fn a_deleted_container_s_store_drops_out() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let (state, own) = state.with_new_container_for(work.id).expect("own");
        let home = state.workspaces[0].container_id;
        let restored = RestoredCookies::default();
        restore(&restored, home).await;
        restore(&restored, own.id).await;
        let state = state.with_workspace_removed(work.id).expect("removed");
        let mut kept = restored.kept(&saved_stores(&state)).await;
        kept.sort_by_key(|id| *id == own.id);
        assert_eq!(kept, [home, own.id], "the container outlives its workspace");

        let (state, _) = state.with_container_removed(own.id).expect("deleted");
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
