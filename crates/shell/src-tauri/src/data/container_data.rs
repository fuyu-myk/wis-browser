//! Removing a deleted container's stored site data: its website data store
//! (macOS) or its engine folders (Windows, Linux). A store still in use
//! waits for the container's pages to close or move to another container, and
//! what is left stays queued in `meta` to be removed at the next launch,
//! before any page opens. An id the state still uses is taken off the queue.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tauri::{AppHandle, Manager};
use wis_core::{BrowserState, ContainerId, GLOBAL_CONTAINER_ID};

use crate::state::AppState;

/// The containers whose stored data is still to be removed, as a JSON list.
const QUEUE_META: &str = "removed_container_data";

/// Serialises the queue's read, change and write.
static QUEUE: Mutex<()> = Mutex::new(());

/// How long a deleted container's pages get to close or move.
const MOVE_WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(250);
const TRIES: u32 = 5;
const RETRY: Duration = Duration::from_secs(2);
/// How long WebKit gets to answer a removal.
#[cfg(target_os = "macos")]
const ANSWER_WAIT: Duration = Duration::from_secs(30);

/// The queue with `container` added.
fn queued_with(saved: Option<&str>, container: ContainerId) -> Vec<ContainerId> {
    let mut queue = read(saved);
    if !queue.contains(&container) {
        queue.push(container);
    }
    queue
}

/// The queue without `container`.
fn queued_without(saved: Option<&str>, container: ContainerId) -> Vec<ContainerId> {
    read(saved)
        .into_iter()
        .filter(|c| *c != container)
        .collect()
}

fn read(saved: Option<&str>) -> Vec<ContainerId> {
    saved
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default()
}

fn still_used(state: &BrowserState, id: ContainerId) -> bool {
    id == GLOBAL_CONTAINER_ID || state.container(id).is_ok()
}

fn in_use(
    registry: &HashMap<String, ContainerId>,
    pages: &[String],
    live: impl Fn(&str) -> bool,
    container: ContainerId,
) -> bool {
    pages
        .iter()
        .any(|label| live(label) && registry.get(label).is_none_or(|owner| *owner == container))
}

/// Changes the queue; false when it could not be read or saved.
fn change_queue(state: &AppState, change: impl FnOnce(Option<&str>) -> Vec<ContainerId>) -> bool {
    let _guard = QUEUE.lock().unwrap_or_else(PoisonError::into_inner);
    let saved = match state.storage.get_meta(QUEUE_META) {
        Ok(saved) => saved,
        Err(err) => {
            log::warn!("container data queue did not read: {err}");
            return false;
        }
    };
    let next = change(saved.as_deref());
    let written = serde_json::to_string(&next)
        .map_err(|err| err.to_string())
        .and_then(|json| {
            state
                .storage
                .set_meta(QUEUE_META, &json)
                .map_err(|err| err.to_string())
        });
    match written {
        Ok(()) => true,
        Err(err) => {
            log::warn!("container data queue was not saved: {err}");
            false
        }
    }
}

async fn change_queue_off_thread(
    app: &AppHandle,
    change: impl FnOnce(Option<&str>) -> Vec<ContainerId> + Send + 'static,
) -> bool {
    let app = app.clone();
    match tokio::task::spawn_blocking(move || change_queue(&app.state::<AppState>(), change)).await
    {
        Ok(changed) => changed,
        Err(err) => {
            log::warn!("changing the container data queue panicked: {err}");
            false
        }
    }
}

/// Queues a container's stored data for removal; false when it could not be removed.
pub(crate) async fn queue(app: &AppHandle, container: ContainerId) -> bool {
    change_queue_off_thread(app, move |saved| queued_with(saved, container)).await
}

async fn unqueue(app: &AppHandle, container: ContainerId) -> bool {
    change_queue_off_thread(app, move |saved| queued_without(saved, container)).await
}

/// Which removal pass runs. A container's extension storage is only removed at
/// launch when nothing is using it.
#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Launch,
    Running,
}

/// Removes the deleted container's stored data once `pages`, the labels of
/// the webviews it had, have closed or moved to another container.
pub(crate) fn remove_soon(app: &AppHandle, container: ContainerId, pages: Vec<String>) {
    if cfg!(target_os = "linux") {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        wait_until_moved(&app, container, &pages).await;
        for _ in 0..TRIES {
            if remove_and_unqueue(&app, container, Pass::Running).await {
                return;
            }
            tokio::time::sleep(RETRY).await;
        }
        log::info!("container {container}'s data is removed at the next launch");
    });
}

/// Removes the store every Linux canvas tab once shared; each uses its
/// container's in-memory context.
#[cfg(target_os = "linux")]
pub(crate) fn remove_shared_canvas_store(app: &AppHandle) {
    let Ok(base) = app.path().app_local_data_dir() else {
        return;
    };
    let folder = base.join("webviews").join("canvas");
    tauri::async_runtime::spawn_blocking(move || match std::fs::remove_dir_all(&folder) {
        Ok(()) => log::info!("removed the shared canvas store"),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => log::warn!("the shared canvas store stays ({:?})", err.kind()),
    });
}

/// Removes what earlier deletions left. At launch, before any page opens.
/// `loaded` says the profile came from disk.
pub(crate) fn remove_queued(app: &AppHandle, loaded: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let reading = app.clone();
        let saved = tokio::task::spawn_blocking(move || {
            reading.state::<AppState>().storage.get_meta(QUEUE_META)
        })
        .await;
        let queue = match saved {
            Ok(Ok(saved)) => read(saved.as_deref()),
            Ok(Err(err)) => {
                log::warn!("container data queue did not read: {err}");
                return;
            }
            Err(err) => {
                log::warn!("reading the container data queue panicked: {err}");
                return;
            }
        };
        for container in queue {
            remove_and_unqueue(&app, container, Pass::Launch).await;
        }

        #[cfg(target_os = "macos")]
        crate::data::extension_storage::sweep_once(&app, loaded).await;
        #[cfg(not(target_os = "macos"))]
        let _ = loaded;
    });
}

async fn wait_until_moved(app: &AppHandle, container: ContainerId, pages: &[String]) {
    let state = app.state::<AppState>();
    let deadline = tokio::time::Instant::now() + MOVE_WAIT;
    while tokio::time::Instant::now() < deadline {
        let waiting = {
            let registry = state
                .webview_containers
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            in_use(
                &registry,
                pages,
                |label| app.get_webview(label).is_some(),
                container,
            )
        };
        if !waiting {
            return;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// True once the container's data is gone, or the state still uses it,
/// and it is off the queue, or its extension storage waits for the next
/// launch.
async fn remove_and_unqueue(app: &AppHandle, container: ContainerId, pass: Pass) -> bool {
    let state = app.state::<AppState>();
    if still_used(&*state.browser.lock().await, container) {
        log::warn!("container {container} is in use; its data stays");
        unqueue(app, container).await;
        return true;
    }

    crate::data::cookies::snapshots::forget_snapshot(app, container).await;
    if let Err(err) = remove(app, container).await {
        log::warn!("container {container}'s data was not removed yet: {err}");
        return false;
    }

    #[cfg(target_os = "macos")]
    match mac::extension_folder(app, container).await {
        Ok(None) => {}
        Ok(Some(_)) if pass == Pass::Running => {
            log::info!("container {container}'s extension storage goes at the next launch");
            return true;
        }
        Ok(Some(folder)) => {
            if still_used(&*state.browser.lock().await, container) {
                log::warn!("container {container} is in use; its extension storage stays");
                unqueue(app, container).await;
                return true;
            }
            match tokio::fs::remove_dir_all(&folder).await {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    log::warn!(
                        "container {container}'s extension storage stays ({:?})",
                        err.kind()
                    );
                    return false;
                }
            }
        }
        Err(err) => {
            log::warn!("container {container}'s extension storage stays queued: {err}");
            return true;
        }
    }

    #[cfg(not(target_os = "macos"))]
    let _ = pass;

    unqueue(app, container).await;
    true
}

#[cfg(target_os = "macos")]
async fn remove(app: &AppHandle, container: ContainerId) -> Result<(), String> {
    let identity = crate::data::site_store::store_identity(container);
    tokio::time::timeout(ANSWER_WAIT, mac::remove_store(app, identity))
        .await
        .map_err(|_| "WebKit did not answer".to_owned())?
}

#[cfg(any(windows, target_os = "linux"))]
async fn remove(app: &AppHandle, container: ContainerId) -> Result<(), String> {
    let folders = [false, true]
        .map(|proxied| crate::commands::container_webview_data_dir(app, container, proxied));
    tokio::task::spawn_blocking(move || {
        for folder in folders {
            match std::fs::remove_dir_all(&folder) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(format!("a folder stays ({:?})", err.kind())),
            }
        }
        Ok(())
    })
    .await
    .map_err(|err| err.to_string())?
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;
    use std::ptr::NonNull;
    use std::rc::Rc;

    use block2_06::RcBlock;
    use objc2_06::MainThreadMarker;
    use objc2_foundation::{NSArray, NSError, NSUUID};
    use objc2_web_kit::WKWebsiteDataStore;
    use tauri::AppHandle;
    use tokio::sync::oneshot;

    type Done = Rc<Cell<Option<oneshot::Sender<Result<(), String>>>>>;

    /// The deleted container's extension storage folder, when one is on disk.
    /// An error keeps the container queued.
    pub(super) async fn extension_folder(
        app: &AppHandle,
        container: wis_core::ContainerId,
    ) -> Result<Option<std::path::PathBuf>, String> {
        let (tx, rx) = oneshot::channel();
        app.run_on_main_thread(move || {
            let folder = match MainThreadMarker::new() {
                Some(mtm) => crate::extensions::storage_folder(container, mtm),
                None => Err("not on the main thread".to_owned()),
            };
            let _ = tx.send(folder);
        })
        .map_err(|err| err.to_string())?;
        let asked = rx
            .await
            .map_err(|_| "the main thread dropped the request".to_owned())?;
        let Some(folder) = asked? else {
            return Ok(None);
        };
        match tokio::fs::symlink_metadata(&folder).await {
            Ok(found) if found.is_dir() => Ok(Some(folder)),
            Ok(_) => Err("it is not a plain folder".into()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(format!("it could not be looked at ({:?})", err.kind())),
        }
    }

    fn finish(done: &Done, result: Result<(), String>) {
        if let Some(tx) = done.take() {
            let _ = tx.send(result);
        }
    }

    /// Removes the persistent store named `identity`, when there is one.
    pub(super) async fn remove_store(app: &AppHandle, identity: [u8; 16]) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        app.run_on_main_thread(move || {
            let done: Done = Rc::new(Cell::new(Some(tx)));
            let Some(mtm) = MainThreadMarker::new() else {
                finish(&done, Err("not on the main thread".into()));
                return;
            };
            let listed = done.clone();
            let fetched = RcBlock::new(move |ids: NonNull<NSArray<NSUUID>>| {
                // SAFETY: WebKit hands over a live array for the length of the call.
                let ids = unsafe { ids.as_ref() };
                if !ids.iter().any(|id| id.as_bytes() == identity) {
                    finish(&listed, Ok(()));
                    return;
                }

                let removing = listed.clone();
                let removed = RcBlock::new(move |error: *mut NSError| {
                    // SAFETY: WebKit passes null or a live error for the length of the call.
                    let result = match unsafe { error.as_ref() } {
                        None => Ok(()),
                        Some(error) => Err(error.localizedDescription().to_string()),
                    };
                    finish(&removing, result);
                });
                // SAFETY: main thread (WebKit calls back there); macOS 14+.
                unsafe {
                    WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(
                        &NSUUID::from_bytes(identity),
                        &removed,
                        mtm,
                    );
                }
            });
            // SAFETY: main thread; macOS 14+.
            unsafe { WKWebsiteDataStore::fetchAllDataStoreIdentifiers(&fetched, mtm) };
        })
        .map_err(|err| err.to_string())?;
        rx.await
            .map_err(|_| "WebKit dropped the request".to_owned())?
    }
}

#[cfg(test)]
mod tests {
    use wis_core::AccentColor;

    use super::*;

    #[test]
    fn a_container_is_queued_once_and_taken_off_alone() {
        let (a, b) = (ContainerId::new(), ContainerId::new());
        let once = serde_json::to_string(&queued_with(None, a)).expect("json");
        let twice = serde_json::to_string(&queued_with(Some(&once), a)).expect("json");
        assert_eq!(read(Some(&twice)), [a]);

        let both = serde_json::to_string(&queued_with(Some(&twice), b)).expect("json");
        assert_eq!(queued_without(Some(&both), a), [b]);
    }

    #[test]
    fn an_unreadable_queue_reads_as_empty() {
        assert!(read(Some("not json")).is_empty());
        assert!(read(None).is_empty());
    }

    #[test]
    fn data_the_state_still_uses_is_never_removed() {
        let state = BrowserState::new_with_defaults();
        let (state, banking) = state.with_new_container("Banking");
        assert!(still_used(&state, GLOBAL_CONTAINER_ID));
        assert!(still_used(&state, banking.id));

        let (gone, _) = state.with_container_removed(banking.id).expect("removed");
        assert!(!still_used(&gone, banking.id));
        let (state, private) = gone.with_new_private_workspace("Private".into(), AccentColor::Ink);
        assert!(still_used(&state, private.container_id));
    }

    #[test]
    fn a_container_from_before_containers_goes_though_its_workspace_stays() {
        let mut state = BrowserState::new_with_defaults();
        let first = state.workspaces[0].id;
        let own = wis_core::Container::own(first, "Personal", false, Default::default());
        state.containers.push(own.clone());
        let state = state
            .with_workspace_container(first, own.id)
            .expect("linked");
        assert!(still_used(&state, own.id));

        let (gone, moved) = state.with_container_removed(own.id).expect("removed");
        assert_eq!(moved, [first]);
        assert!(
            !still_used(&gone, own.id),
            "its data goes, though the id is the workspace's"
        );
    }

    #[test]
    fn a_page_is_in_use_until_it_closes_or_joins_another_container() {
        let (gone, global) = (ContainerId::new(), GLOBAL_CONTAINER_ID);
        let pages = vec!["tab-a".to_owned()];
        let mut registry = HashMap::new();
        let live = |label: &str| label == "tab-a";

        assert!(in_use(&registry, &pages, live, gone), "live, unregistered");
        registry.insert("tab-a".to_owned(), gone);
        assert!(in_use(&registry, &pages, live, gone), "still on it");
        registry.insert("tab-a".to_owned(), global);
        assert!(!in_use(&registry, &pages, live, gone), "rebuilt in Global");
        assert!(!in_use(&HashMap::new(), &pages, |_| false, gone), "closed");
        assert!(!in_use(&registry, &[], live, gone), "it had none");
    }
}
