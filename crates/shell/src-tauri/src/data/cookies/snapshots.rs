//! Logins survive a restart even when no page reloads (a cookie set by fetch):
//! each saved container's session cookies are snapshotted every minute once
//! its store has been restored.

use std::collections::HashSet;
use std::time::Duration;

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
            let stores = kept(&mut *state.restored_cookies.lock().await, &saved);
            for store in stores {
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
        if !is_restored(app, container).await || !super::persistence_enabled(app).await {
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
        if !is_restored(app, container).await {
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

#[cfg(target_os = "macos")]
async fn is_restored(app: &AppHandle, container: ContainerId) -> bool {
    app.state::<AppState>()
        .restored_cookies
        .lock()
        .await
        .contains(&container)
}

/// Restore a container's saved session cookies into its WebKit data store.
/// Call before the container's first page loads. No-op off macOS / when none.
pub async fn restore_session_cookies(app: &AppHandle, container: ContainerId) {
    #[cfg(target_os = "macos")]
    {
        if !super::persistence_enabled(app).await {
            return;
        }

        let storage = app.state::<AppState>().storage.clone();
        let json = tokio::task::spawn_blocking(move || {
            storage.load_session_cookies(container, super::SESSION_COOKIE_TTL_DAYS)
        })
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
        let Some(sealed) = json else { return };
        let Some(records) = super::open_cookies(&sealed) else {
            return;
        };
        if records.is_empty() {
            return;
        }

        let bytes = crate::data::site_store::store_identity(container);
        if let Err(err) = super::restore_session_cookies_mac(app, bytes, records).await {
            log::warn!("session-cookie restore for {container} failed: {err}");
        }
    }

    #[cfg(not(target_os = "macos"))]
    let _ = (app, container);
}

fn saved_stores(browser: &BrowserState) -> HashSet<ContainerId> {
    browser
        .containers
        .iter()
        .filter(|c| !c.is_private())
        .map(|c| c.id)
        .collect()
}

/// The restored stores still saved. A deleted container drops out, so its
/// cookies are never written back.
fn kept(restored: &mut HashSet<ContainerId>, saved: &HashSet<ContainerId>) -> Vec<ContainerId> {
    restored.retain(|id| saved.contains(id));
    restored.iter().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wis_core::AccentColor;

    #[test]
    fn a_deleted_workspace_s_store_drops_out() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let home = state.workspaces[0].container_id;
        let mut restored = HashSet::from([home, work.container_id]);
        let state = state.with_workspace_removed(work.id).expect("removed");

        assert_eq!(kept(&mut restored, &saved_stores(&state)), [home]);
        assert_eq!(restored, HashSet::from([home]), "and stays out");
    }

    #[test]
    fn a_private_store_is_never_snapshotted() {
        let (state, private) = BrowserState::new_with_defaults()
            .with_new_private_workspace("Private".into(), AccentColor::Mint);
        let mut restored = HashSet::from([private.container_id]);
        assert!(kept(&mut restored, &saved_stores(&state)).is_empty());
    }
}
