//! Each saved container's store, held from its first page in a run until the
//! container goes. WebKit holds stores weakly, and a released store drops its
//! network session and the session cookies with it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

use objc2_06::rc::Retained;
use objc2_06::MainThreadMarker;
use objc2_web_kit::WKWebsiteDataStore;
use tauri::{AppHandle, Manager};
use wis_core::ContainerId;

use crate::state::AppState;

thread_local! {
    // Main thread only, like the WebKit objects it holds.
    static KEPT: RefCell<HashMap<ContainerId, Retained<WKWebsiteDataStore>>> =
        RefCell::new(HashMap::new());
    // When each container was last released, counted in releases.
    static RELEASED: RefCell<HashMap<ContainerId, u64>> = RefCell::new(HashMap::new());
}

/// Releases so far, counted when each is asked for.
static RELEASES: AtomicU64 = AtomicU64::new(0);

/// The containers whose store is held, readable from any thread.
static HELD: LazyLock<Mutex<HashSet<ContainerId>>> = LazyLock::new(Mutex::default);

/// Whether the container's store is held.
pub(crate) fn is_held(container: ContainerId) -> bool {
    HELD.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&container)
}

/// Holds a saved container's store for the rest of the run.
pub(crate) async fn hold(app: &AppHandle, container: ContainerId) {
    let asked = RELEASES.load(Ordering::SeqCst);
    let saved = app
        .state::<AppState>()
        .browser
        .lock()
        .await
        .container(container)
        .is_ok_and(|c| !c.is_private());
    if !saved {
        return;
    }

    let (tx, rx) = tokio::sync::oneshot::channel();
    let queued = app.run_on_main_thread(move || {
        let mtm = MainThreadMarker::new().expect("run_on_main_thread runs on the main thread");
        let released = RELEASED.with_borrow(|released| released.get(&container).copied());
        if !released_since(released, asked) {
            KEPT.with_borrow_mut(|kept| {
                kept.entry(container)
                    .or_insert_with(|| crate::data::site_store::container_store(container, mtm));
            });
            HELD.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(container);
        }
        let _ = tx.send(());
    });
    match queued {
        Ok(()) => {
            let _ = rx.await;
        }
        Err(err) => log::warn!("the store of {container} is not held: {err}"),
    }
}

/// Lets a deleted container's store go with its last page.
pub(crate) fn release(app: &AppHandle, container: ContainerId) {
    let release = RELEASES.fetch_add(1, Ordering::SeqCst) + 1;
    let forget = move || {
        RELEASED.with_borrow_mut(|released| released.insert(container, release));
        HELD.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&container);
        KEPT.with_borrow_mut(|kept| kept.remove(&container));
    };
    if MainThreadMarker::new().is_some() {
        forget();
    } else if let Err(err) = app.run_on_main_thread(forget) {
        log::warn!("the store of {container} was not let go: {err}");
    }
}

fn released_since(released: Option<u64>, asked: u64) -> bool {
    released.is_some_and(|release| release > asked)
}

#[cfg(test)]
mod tests {
    use super::released_since;

    #[test]
    fn a_hold_queued_behind_a_release_keeps_nothing_but_a_later_one_does() {
        assert!(!released_since(None, 0), "never released");
        assert!(
            released_since(Some(3), 2),
            "released after the hold was asked for"
        );
        assert!(!released_since(Some(3), 3), "asked for after the release");
        assert!(!released_since(Some(3), 7), "a restore brought it back");
    }
}
