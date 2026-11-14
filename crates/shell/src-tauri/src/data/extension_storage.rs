//! Extension storage that containers deleted before their removal took it
//! along left behind, swept once at launch (macOS).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

use wis_core::ContainerId;
use wis_storage::Storage;

use crate::state::AppState;

/// Set once the sweep has finished, or once a profile recovered from
/// corruption, whose state may lack containers that still have storage.
pub(crate) const SWEPT_META: &str = "extension_storage_swept";

/// Marks a profile recovered from corruption: its state may lack containers
/// created since its backup, so nothing is ever swept for it.
pub(crate) fn keep_all(storage: &dyn Storage) {
    if let Err(err) = storage.set_meta(SWEPT_META, "kept after a recovery") {
        log::warn!("a recovered profile could not keep its extension storage marked: {err}");
    }
}

/// The extension identities of every container the state or its storage
/// knows.
fn live_identities(
    in_state: impl Iterator<Item = ContainerId>,
    stored: Option<Vec<String>>,
) -> Result<HashSet<[u8; 16]>, String> {
    let stored = stored.ok_or("the storage does not list its containers")?;
    let mut live: HashSet<[u8; 16]> = in_state
        .map(crate::data::site_store::extension_store_identity)
        .collect();
    for id in stored {
        let id = uuid::Uuid::parse_str(&id).map_err(|_| "a stored container id does not read")?;
        live.insert(crate::data::site_store::extension_store_identity(
            ContainerId::from_uuid(id),
        ));
    }
    Ok(live)
}

/// The folder names under WebKit's `WebExtensions` that name, as WebKit
/// writes it, an identity no container in `live` has.
fn orphans(names: Vec<String>, live: &HashSet<[u8; 16]>) -> Vec<String> {
    names
        .into_iter()
        .filter(|name| {
            uuid::Uuid::parse_str(name).is_ok_and(|id| {
                id.to_string().to_ascii_uppercase() == *name && !live.contains(id.as_bytes())
            })
        })
        .collect()
}

/// Removes, once, the extension storage no container owns. `loaded` says the
/// profile came from disk.
pub(crate) async fn sweep_once(app: &AppHandle, loaded: bool) {
    if !loaded {
        return;
    }

    match swept(app).await {
        Ok(true) => return,
        Ok(false) => {}
        Err(err) => {
            log::warn!("extension storage sweep skipped: {err}");
            return;
        }
    }

    match sweep(app).await {
        Ok(None) => {}
        Ok(Some(removed)) => {
            if removed > 0 {
                log::info!("removed {removed} folders of extension storage no container owns");
            }
            if let Err(err) = mark_swept(app).await {
                log::warn!("extension storage sweep runs again next launch: {err}");
            }
        }
        Err(err) => log::warn!("extension storage left behind stays: {err}"),
    }
}

/// How many folders went, or `None` when this macOS has no extensions.
async fn sweep(app: &AppHandle) -> Result<Option<usize>, String> {
    let Some(root) = storage_root(app).await? else {
        return Ok(None);
    };
    let names = folders_in(&root).await?;
    let reading = app.clone();
    let stored = tokio::task::spawn_blocking(move || {
        reading.state::<AppState>().storage.stored_container_ids()
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())?;
    let in_state: Vec<ContainerId> = app
        .state::<AppState>()
        .browser
        .lock()
        .await
        .containers
        .iter()
        .map(|c| c.id)
        .collect();
    let live = live_identities(in_state.into_iter(), stored)?;

    let (mut removed, mut failed) = (0, 0);
    for name in orphans(names, &live) {
        match tokio::fs::remove_dir_all(root.join(&name)).await {
            Ok(()) => removed += 1,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                log::warn!("extension storage {name} stays ({:?})", err.kind());
                failed += 1;
            }
        }
    }
    if failed > 0 {
        return Err(format!("{failed} folders could not be removed"));
    }

    Ok(Some(removed))
}

/// WebKit's `WebExtensions` folder, when this macOS has extensions.
async fn storage_root(app: &AppHandle) -> Result<Option<PathBuf>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let root = match objc2_06::MainThreadMarker::new() {
            Some(mtm) => crate::extensions::storage_root(mtm),
            None => Err("not on the main thread".to_owned()),
        };
        let _ = tx.send(root);
    })
    .map_err(|err| err.to_string())?;
    rx.await
        .map_err(|_| "the main thread dropped the request".to_owned())?
}

/// The names of the real folders in `root`, links left out. An entry whose
/// kind does not read fails the listing.
async fn folders_in(root: &Path) -> Result<Vec<String>, String> {
    let mut entries = match tokio::fs::read_dir(root).await {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(format!("the folder could not be read ({:?})", err.kind())),
    };
    let mut names = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| format!("the folder could not be read ({:?})", err.kind()))?
    {
        let kind = entry
            .file_type()
            .await
            .map_err(|err| format!("an entry could not be read ({:?})", err.kind()))?;
        if let (true, Some(name)) = (kind.is_dir(), entry.file_name().to_str()) {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

async fn swept(app: &AppHandle) -> Result<bool, String> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || app.state::<AppState>().storage.get_meta(SWEPT_META))
        .await
        .map_err(|err| err.to_string())?
        .map(|value| value.is_some())
        .map_err(|err| err.to_string())
}

async fn mark_swept(app: &AppHandle) -> Result<(), String> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || app.state::<AppState>().storage.set_meta(SWEPT_META, "1"))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_webkit_named_for_no_container_are_left_behind() {
        let live = [0x11u8; 16];
        let gone = [0xabu8; 16];
        let named = |id: [u8; 16]| uuid::Uuid::from_bytes(id).to_string().to_ascii_uppercase();
        let names = vec![
            named(live),
            named(gone),
            named(gone).to_lowercase(),
            "Default".to_owned(),
            "not a uuid".to_owned(),
        ];
        assert_eq!(orphans(names, &HashSet::from([live])), [named(gone)]);
    }

    #[test]
    fn every_container_the_state_or_its_storage_knows_is_live() {
        let (in_state, unread) = (ContainerId::new(), ContainerId::new());
        let stored = vec![unread.as_uuid().to_string()];
        let live = live_identities([in_state].into_iter(), Some(stored)).expect("known");
        let identity = crate::data::site_store::extension_store_identity;
        assert_eq!(live, HashSet::from([identity(in_state), identity(unread)]));

        assert!(
            live_identities([in_state].into_iter(), None).is_err(),
            "unknown storage"
        );
        let garbled = Some(vec!["not an id".to_owned()]);
        assert!(live_identities([in_state].into_iter(), garbled).is_err());
    }

    #[tokio::test]
    async fn only_real_folders_are_listed() {
        let root = std::env::temp_dir().join(format!("wis-ext-sweep-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("A")).expect("folder");
        std::fs::write(root.join("B"), b"file").expect("file");
        std::os::unix::fs::symlink(root.join("A"), root.join("C")).expect("link");

        let listed = folders_in(&root).await;
        std::fs::remove_dir_all(&root).expect("cleanup");
        assert_eq!(listed, Ok(vec!["A".to_owned()]));
        assert_eq!(
            folders_in(&root).await,
            Ok(Vec::new()),
            "a missing folder lists nothing"
        );
    }
}
