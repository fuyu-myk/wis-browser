//! Encrypted profile backup: export selected categories to a passphrase-
//! encrypted `.wisbackup` file, and import one back. The payload shape,
//! boundary validation, and re-mint discipline live in [`wis_core::library::backup`];
//! this module adds the passphrase KDF, the container ([`file`]: the payload,
//! then each canvas image as its own record, see [`images`]) and the native
//! file panels. Files of the first format ([`legacy`]) still import. Import
//! returns the validated, re-minted payload and the frontend applies it
//! through the existing settings commands, so a merge reuses their validation
//! and side effects (menu rebuild, theme apply, ...).

mod bundle;
mod file;
mod images;
mod legacy;

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use wis_core::canvas::board::{canvas_name, CanvasRecord};
use wis_core::library::backup::{
    BackupPayload, BookmarkBackup, CanvasBackup, HistoryBackup, ProfileBackup, WorkspaceBookmarks,
    WorkspaceCanvases, WorkspaceHistory,
};
use wis_core::library::backup_checks::{self, Held};
use wis_core::library::backup_containers::GlobalBackup;
use wis_core::library::backup_scenes::rename_scenes;
use wis_core::{
    Tab, UserSettings, WisError, WisResult, Workspace, WorkspaceId, GLOBAL_CONTAINER_ID,
};
use wis_secrets::password_vault::Cost;

use crate::commands::mutate_immediate;
use crate::state::AppState;
use crate::system::panels::{run_open_panel, run_save_panel};

use bundle::{costly_key, open_backup, passphrase_key, write_backup, MAX_PAYLOAD_BYTES};

/// Per-workspace history is capped on export to bound the bundle size.
const HISTORY_BACKUP_LIMIT: u32 = backup_checks::MAX_BACKUP_HISTORY as u32;

/// Which categories an export includes. Defaults to nothing; the frontend sets
/// the toggles the user turned on.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct BackupOptions {
    #[serde(default)]
    pub settings: bool,
    /// Workspaces + their tabs + bookmarks.
    #[serde(default)]
    pub profile: bool,
    /// Browsing history (only meaningful alongside `profile`).
    #[serde(default)]
    pub history: bool,
    /// Saved passwords (Touch ID required to decrypt them for the bundle).
    #[serde(default)]
    pub vault: bool,
    /// Canvases (only meaningful alongside `profile`).
    #[serde(default)]
    pub canvases: bool,
}

/// What an import applied, for the frontend to surface + finish (it applies the
/// returned settings through the existing settings commands).
#[derive(Debug, Serialize)]
pub struct ImportSummary {
    pub settings: Option<UserSettings>,
    pub held: Option<Held>,
    pub workspaces_added: usize,
    pub containers_added: usize,
    pub bookmarks_added: usize,
    pub history_added: usize,
    pub canvases_added: usize,
    pub images_added: usize,
    pub images_incomplete: bool,
    pub scene_files_added: usize,
    pub scene_files_skipped: usize,
    pub passwords_added: usize,
    pub addresses_added: usize,
    pub cards_added: usize,
    pub vault_skipped: bool,
    pub global_kept: bool,
}

/// Export the selected categories to a passphrase-encrypted `.wisbackup` file.
/// Resolves `false` on cancel.
#[tauri::command]
pub async fn export_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    passphrase: String,
    options: BackupOptions,
    vault_password: Option<String>,
) -> WisResult<bool> {
    let vault_password = vault_password.map(zeroize::Zeroizing::new);
    backup_checks::check_passphrase(&passphrase)?;

    let (credentials, addresses, cards) = if options.vault {
        crate::vault::passwords::authorize_vault(
            &state,
            "Include your saved passwords, addresses and cards in this backup",
            vault_password.as_deref().map(String::as_str),
        )
        .await?;
        (
            Some(crate::vault::passwords::credentials_in_clear(&state).await?),
            Some(crate::vault::addresses::export_addresses(&state).await?),
            Some(crate::vault::cards::export_cards(&state).await?),
        )
    } else {
        (None, None, None)
    };
    let (settings, global) = if options.settings {
        let browser = state.browser.lock().await;
        let global = GlobalBackup::from(browser.container(GLOBAL_CONTAINER_ID)?);
        (Some(browser.settings.clone()), Some(global))
    } else {
        (None, None)
    };
    let scene_files = if options.profile {
        Some(crate::data::scene_files::for_backup(&app).await?).filter(|files| !files.is_empty())
    } else {
        None
    };
    let payload = BackupPayload {
        settings,
        global,
        profile: if options.profile {
            Some(build_profile(&state, options.history, options.canvases).await?)
        } else {
            None
        },
        credentials,
        addresses,
        cards,
        scene_files,
    };
    if payload.is_empty() {
        return Err(WisError::InvalidInput {
            message: "select at least one category to back up".to_string(),
        });
    }
    if let Some(profile) = &payload.profile {
        backup_checks::check_counts(profile)?;
    }

    let plaintext = sealed_json(&payload)?;
    if plaintext.len() > MAX_PAYLOAD_BYTES {
        return Err(WisError::InvalidInput {
            message: "this backup would be too large to restore: leave out history or canvases"
                .to_string(),
        });
    }
    let named = payload
        .profile
        .as_ref()
        .map(|profile| images::named_by(&profile.canvases))
        .unwrap_or_default();
    drop(payload);

    let Some(path) = run_save_panel(&app, &suggested_name())? else {
        return Ok(false);
    };
    let writing = move || {
        let salt = wis_secrets::random_salt();
        let key = costly_key(&passphrase, &salt, Cost::DEFAULT)?;
        write_backup(
            &path,
            key,
            Cost::DEFAULT,
            salt,
            &plaintext,
            &named,
            crate::canvas::images::backed_up,
        )
    };
    tokio::task::spawn_blocking(writing)
        .await
        .map_err(|err| WisError::PersistenceFailed {
            reason: format!("writing the backup panicked: {err}"),
        })??;

    Ok(true)
}

/// Open a `.wisbackup` file, decrypt it with `passphrase`, apply the profile
/// graph (workspaces/tabs into state, bookmarks/history into storage) by
/// **merging** (re-minted ids, same-named workspaces skipped), and return a
/// summary. This includes the settings for the frontend to apply through the
/// settings commands, and what is held until the user agrees. `None` on cancel.
/// A wrong passphrase or a tampered file surfaces as a decrypt error (AEAD).
#[tauri::command]
pub async fn import_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    passphrase: String,
    vault_password: Option<String>,
) -> WisResult<Option<ImportSummary>> {
    let vault_password = vault_password.map(zeroize::Zeroizing::new);
    let Some(path) = run_open_panel(&app, &["wisbackup", "json"])? else {
        return Ok(None);
    };

    let opening = move || open_backup(&path, |cost, salt| passphrase_key(&passphrase, cost, salt));
    let (plaintext, records) = tokio::task::spawn_blocking(opening).await.map_err(|err| {
        WisError::PersistenceFailed {
            reason: format!("reading the backup panicked: {err}"),
        }
    })??;

    let payload: BackupPayload = serde_json::from_slice(&plaintext).map_err(unreadable_payload)?;
    drop(plaintext);
    payload.validate()?;
    let mut payload = payload.cleaned().reminted();
    let scene_files = payload.scene_files.take();
    let mut payload = if cfg!(target_os = "macos") {
        payload
    } else {
        payload.without_lockdown()
    };

    let mut summary = ImportSummary {
        settings: payload.settings.clone(),
        held: None,
        workspaces_added: 0,
        containers_added: 0,
        bookmarks_added: 0,
        history_added: 0,
        canvases_added: 0,
        images_added: 0,
        images_incomplete: false,
        scene_files_added: 0,
        scene_files_skipped: 0,
        passwords_added: 0,
        addresses_added: 0,
        cards_added: 0,
        vault_skipped: false,
        global_kept: false,
    };

    let creds = payload.credentials.unwrap_or_default();
    let addresses = payload.addresses.unwrap_or_default();
    let cards = payload.cards.unwrap_or_default();
    if !creds.is_empty() || !addresses.is_empty() || !cards.is_empty() {
        if crate::vault::store::uses_password() && !crate::vault::store::has_key() {
            summary.vault_skipped = true;
        } else {
            crate::vault::passwords::authorize_vault(
                &state,
                "Restore your saved passwords, addresses and cards",
                vault_password.as_deref().map(String::as_str),
            )
            .await?;
            summary.passwords_added =
                crate::vault::passwords::seal_credentials(&state, creds).await?;
            summary.addresses_added =
                crate::vault::addresses::import_addresses(&state, addresses).await?;
            summary.cards_added = crate::vault::cards::import_cards(&state, cards).await?;
        }
    }

    if let (Some(files), Some(profile)) = (scene_files, payload.profile.as_mut()) {
        let restored = crate::data::scene_files::from_backup(&app, files).await;
        profile.workspaces = rename_scenes(&profile.workspaces, &restored.renamed);
        summary.scene_files_added = restored.added;
        summary.scene_files_skipped = restored.skipped;
    }
    let imported = payload
        .profile
        .as_ref()
        .map(|profile| profile.workspaces.clone())
        .unwrap_or_default();
    let mut held_containers = Vec::new();
    let global_backed = payload.global.is_some();
    if let Some(global) = payload.global {
        let live = state.browser.lock().await;
        let here = live.container(GLOBAL_CONTAINER_ID)?;
        held_containers.extend(backup_checks::hold_global(here, global));
    }
    if let Some(profile) = payload.profile {
        let applied = apply_profile(&app, &state, profile, &mut summary).await?;
        held_containers.extend(applied.held);
        summary.global_kept = applied.global_differs && !global_backed;
        summary.bookmarks_added = applied.bookmarks;
        summary.history_added = applied.history;
        summary.canvases_added = applied.canvases;
        if let (Some(mut records), false) = (records, applied.images.is_empty()) {
            let named = applied.images;
            let restoring =
                move || images::read_images(&mut records, &named, crate::canvas::images::restore);
            let restored = tokio::task::spawn_blocking(restoring)
                .await
                .map_err(|err| WisError::PersistenceFailed {
                    reason: format!("restoring canvas images panicked: {err}"),
                })?;
            summary.images_added = restored.added;
            summary.images_incomplete = restored.incomplete;
        }
    }
    let (patch, changes) = match summary.settings.take() {
        Some(mut settings) => {
            let live = state.browser.lock().await;
            settings.link_routes = wis_core::library::backup::link_routes_onto(
                std::mem::take(&mut settings.link_routes),
                &imported,
                &live,
            );
            let (safe, patch, changes) = backup_checks::hold_settings(&live.settings, settings);
            summary.settings = Some(safe);
            (patch, changes)
        }
        None => Default::default(),
    };
    summary.held = backup_checks::held(patch, changes, held_containers);

    Ok(Some(summary))
}

/// The payload as JSON in one buffer of exactly its size, wiped on drop.
fn sealed_json(payload: &BackupPayload) -> WisResult<zeroize::Zeroizing<Vec<u8>>> {
    struct Measure(usize);
    impl std::io::Write for Measure {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let failed = |err: serde_json::Error| WisError::InvalidInput {
        message: format!("serialize backup: {err}"),
    };
    let mut size = Measure(0);
    serde_json::to_writer(&mut size, payload).map_err(failed)?;
    let mut json = zeroize::Zeroizing::new(Vec::with_capacity(size.0));
    serde_json::to_writer(&mut *json, payload).map_err(failed)?;
    Ok(json)
}

/// What a merged profile wrote, the images its canvases name and the
/// container changes waiting for the user.
#[derive(Default)]
struct Applied {
    bookmarks: usize,
    history: usize,
    canvases: usize,
    images: BTreeMap<String, Vec<WorkspaceId>>,
    held: Vec<backup_checks::HeldContainer>,
    global_differs: bool,
}

/// Merge a re-minted profile: splice its containers and its non-clashing
/// workspaces and tabs into the live state, then write those workspaces'
/// bookmarks + history to storage. Sets `summary.workspaces_added` and
/// `summary.containers_added`.
async fn apply_profile(
    app: &AppHandle,
    state: &State<'_, AppState>,
    profile: ProfileBackup,
    summary: &mut ImportSummary,
) -> WisResult<Applied> {
    let (added, made, held, global_differs) = mutate_immediate(app, state, |s| {
        let merged = backup_checks::merged(s.clone(), &profile)?;
        let outcome = (
            merged.added,
            merged.made,
            merged.held,
            merged.global_differs,
        );
        Ok((merged.state, outcome))
    })
    .await?;
    summary.workspaces_added = added.len();
    summary.containers_added = made;
    if added.is_empty() {
        return Ok(Applied {
            held,
            ..Applied::default()
        });
    }

    let added: std::collections::HashSet<WorkspaceId> = added.into_iter().collect();
    let bookmarks: Vec<WorkspaceBookmarks> = profile
        .bookmarks
        .into_iter()
        .filter(|wb| added.contains(&wb.workspace))
        .collect();
    let history: Vec<WorkspaceHistory> = profile
        .history
        .into_iter()
        .filter(|wh| added.contains(&wh.workspace))
        .collect();
    let canvases: Vec<WorkspaceCanvases> = profile
        .canvases
        .into_iter()
        .filter(|wc| added.contains(&wc.workspace))
        .collect();
    let images = images::named_by(&canvases);

    let storage = state.storage.clone();
    run_blocking(move || {
        let mut bm_count = 0usize;
        for wb in &bookmarks {
            // Re-create folders in order, mapping the export's folder indexes to
            // the new storage rowids.
            let mut folder_ids: Vec<i64> = Vec::with_capacity(wb.folders.len());
            for name in &wb.folders {
                folder_ids.push(storage.create_bookmark_folder(wb.workspace, name)?.id);
            }
            for bm in &wb.bookmarks {
                let folder = bm.folder.and_then(|i| folder_ids.get(i).copied());
                storage.add_bookmark(wb.workspace, folder, &bm.url, &bm.title, None, bm.pinned)?;
                bm_count += 1;
            }
        }
        let mut hist_count = 0usize;
        for wh in &history {
            for e in &wh.entries {
                storage.record_visit(wh.workspace, &e.url, &e.title)?;
                hist_count += 1;
            }
        }
        let mut canvas_count = 0usize;
        for set in &canvases {
            for canvas in &set.canvases {
                storage.insert_canvas(&CanvasRecord {
                    id: canvas.id,
                    workspace_id: set.workspace,
                    name: canvas_name(&canvas.name).map_err(|err| {
                        wis_storage::StorageError::DataCorruption(err.to_string())
                    })?,
                    doc: canvas.doc.clone(),
                    created_at: canvas.created_at,
                    updated_at: canvas.updated_at,
                })?;
                canvas_count += 1;
            }
        }
        Ok((bm_count, hist_count, canvas_count))
    })
    .await
    .map(|(bookmarks, history, canvases)| Applied {
        bookmarks,
        history,
        canvases,
        images,
        held,
        global_differs,
    })
}

/// Snapshot the workspace graph for export: non-private workspaces and their
/// tabs and every saved container from the live state, plus each workspace's
/// bookmarks (and history, when `include_history`) from storage.
async fn build_profile(
    state: &State<'_, AppState>,
    include_history: bool,
    include_canvases: bool,
) -> WisResult<ProfileBackup> {
    let (workspaces, containers, tabs, ws_ids) = {
        let browser = state.browser.lock().await;
        let workspaces: Vec<Workspace> = browser
            .workspaces
            .iter()
            .filter(|w| matches!(browser.is_private(w.id), Ok(false)))
            .cloned()
            .collect();
        let ws_ids: Vec<WorkspaceId> = workspaces.iter().map(|w| w.id).collect();
        let containers: Vec<wis_core::Container> = browser
            .containers
            .iter()
            .filter(|c| !c.is_private())
            .cloned()
            .collect();
        let tabs: Vec<Tab> = browser
            .tabs
            .iter()
            .filter(|t| ws_ids.contains(&t.workspace_id))
            .cloned()
            .collect();

        (workspaces, containers, tabs, ws_ids)
    };

    let ws_ids_for_canvases = ws_ids.clone();
    let storage = state.storage.clone();
    let (bookmarks, history) = run_blocking(move || {
        let mut bookmarks = Vec::new();
        let mut history = Vec::new();
        for ws_id in ws_ids {
            let folders = storage.list_bookmark_folders(ws_id)?;
            let marks = storage.list_bookmarks(ws_id)?;
            if !folders.is_empty() || !marks.is_empty() {
                let index: HashMap<i64, usize> =
                    folders.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
                bookmarks.push(WorkspaceBookmarks {
                    workspace: ws_id,
                    folders: folders.iter().map(|f| f.name.clone()).collect(),
                    bookmarks: marks
                        .iter()
                        .map(|b| BookmarkBackup {
                            folder: b.folder_id.and_then(|fid| index.get(&fid).copied()),
                            url: b.url.clone(),
                            title: b.title.clone(),
                            pinned: b.pinned,
                        })
                        .collect(),
                });
            }

            if include_history {
                let query = wis_storage::HistoryQuery {
                    search: String::new(),
                    workspace_id: Some(ws_id),
                    limit: HISTORY_BACKUP_LIMIT,
                    offset: 0,
                };
                let entries = storage.query_history(&query)?;
                if !entries.is_empty() {
                    history.push(WorkspaceHistory {
                        workspace: ws_id,
                        entries: entries
                            .iter()
                            .map(|e| HistoryBackup {
                                url: e.url.clone(),
                                title: e.title.clone(),
                            })
                            .collect(),
                    });
                }
            }
        }

        Ok((bookmarks, history))
    })
    .await?;

    let canvases = if include_canvases {
        collect_canvases(state, ws_ids_for_canvases).await?
    } else {
        Vec::new()
    };

    Ok(ProfileBackup {
        workspaces,
        containers,
        containers_unlisted: false,
        tabs,
        bookmarks,
        history,
        canvases,
    })
}

/// Each workspace's canvases, with their newest documents written first.
async fn collect_canvases(
    state: &State<'_, AppState>,
    ws_ids: Vec<WorkspaceId>,
) -> WisResult<Vec<WorkspaceCanvases>> {
    // Pending documents first, so the backup holds the latest of each.
    let flushing = state.storage.clone();
    tokio::task::spawn_blocking(move || crate::canvas::page::flush_now(flushing.as_ref()))
        .await
        .map_err(|err| WisError::PersistenceFailed {
            reason: format!("writing canvases panicked: {err}"),
        })??;

    let storage = state.storage.clone();
    run_blocking(move || {
        let mut sets = Vec::new();
        for ws_id in ws_ids {
            let mut canvases = Vec::new();
            for summary in storage.list_canvases(ws_id)? {
                if let Some(canvas) = storage.load_canvas(ws_id, summary.id)? {
                    canvases.push(CanvasBackup {
                        id: canvas.id,
                        name: canvas.name,
                        doc: canvas.doc,
                        created_at: canvas.created_at,
                        updated_at: canvas.updated_at,
                    });
                }
            }
            if !canvases.is_empty() {
                sets.push(WorkspaceCanvases {
                    workspace: ws_id,
                    canvases,
                });
            }
        }

        Ok(sets)
    })
    .await
}

/// Run a synchronous storage operation off the async runtime.
async fn run_blocking<T, F>(op: F) -> WisResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> wis_storage::StorageResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(op)
        .await
        .map_err(|err| WisError::PersistenceFailed {
            reason: format!("backup task panicked: {err}"),
        })?
        .map_err(|err| WisError::PersistenceFailed {
            reason: err.to_string(),
        })
}

fn malformed() -> WisError {
    WisError::InvalidInput {
        message: "the backup file is malformed".to_string(),
    }
}

/// Suggested file name, e.g. `Wis Backup 2026-06-24.wisbackup`.
fn suggested_name() -> String {
    let stamp = chrono::Local::now().format("%Y-%m-%d");
    format!(
        "{}.wisbackup",
        wis_core::sanitize_filename(&format!("Wis Backup {stamp}"))
    )
}

fn unreadable_payload(err: serde_json::Error) -> WisError {
    use serde_json::error::Category;
    let message = match err.classify() {
        Category::Data => "backup holds something this version of Wis cannot \
            read; if a newer Wis made it, update Wis and try again"
            .to_string(),
        Category::Syntax | Category::Eof | Category::Io => {
            format!("backup contents are unreadable: {err}")
        }
    };
    WisError::InvalidInput { message }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message_for(json: &[u8], category: serde_json::error::Category) -> String {
        let err = serde_json::from_slice::<BackupPayload>(json).unwrap_err();
        assert_eq!(err.classify(), category);
        match unreadable_payload(err) {
            WisError::InvalidInput { message } => message,
            other => panic!("expected InvalidInput, got {other:?}"),
        }
    }

    #[test]
    fn a_value_this_build_lacks_is_named_as_a_newer_backup_and_never_quoted() {
        use serde_json::error::Category;

        let quoted = message_for(br#"{"settings":"hunter2"}"#, Category::Data);
        assert!(quoted.contains("newer"), "{quoted}");
        assert!(!quoted.contains("hunter2"), "{quoted}");
        let variant = message_for(br#"{"settings":{"layout":"spiral"}}"#, Category::Data);
        assert!(
            variant.contains("newer") && !variant.contains("spiral"),
            "{variant}"
        );

        let cut = message_for(br#"{"settings":"#, Category::Eof);
        assert!(
            cut.contains("unreadable") && cut.contains("EOF while parsing"),
            "{cut}"
        );
        let syntax = message_for(br#"{"settings":}"#, Category::Syntax);
        assert!(syntax.contains("unreadable"), "{syntax}");
    }

    #[test]
    fn the_backup_json_fills_one_buffer_of_exactly_its_size() {
        let payload = BackupPayload {
            addresses: Some(vec![wis_core::vault::address::Address {
                city: "London".into(),
                ..Default::default()
            }]),
            ..Default::default()
        };
        let json = sealed_json(&payload).unwrap();
        assert_eq!(*json, serde_json::to_vec(&payload).unwrap());
        assert_eq!(json.capacity(), json.len());
    }
}
