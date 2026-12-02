//! All CRUD against the SQLite schema.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, Transaction};
use url::Url;
use uuid::Uuid;
use wis_core::{
    AccentColor, BrowserState, Container, ContainerId, ContainerKind, EssentialPin, FaviconRef,
    PrivacyMode, Tab, TabFolder, TabFolderId, TabId, UserSettings, Workspace, WorkspaceId,
    GLOBAL_CONTAINER_ID,
};

use crate::error::{StorageError, StorageResult};
use crate::sqlite::convert::{enum_from_text, enum_to_text};
use crate::sqlite::salvage;

const META_ACTIVE_WORKSPACE: &str = "active_workspace_id";
const META_WINDOWED_WORKSPACES: &str = "windowed_workspaces";
const SETTINGS_KEY: &str = "user_settings";

// ===========================================================================
// SAVE
// ===========================================================================

pub fn save(tx: &Transaction<'_>, state: &BrowserState) -> StorageResult<()> {
    clear_all(tx)?;

    let persisted: Vec<&Workspace> = state
        .workspaces
        .iter()
        .filter(|w| !matches!(state.is_private(w.id), Ok(true)))
        .collect();

    let saved = state.containers.iter().filter(|c| !c.is_private());
    for (position, container) in saved.enumerate() {
        insert_container(tx, container, position as i64)?;
    }

    for (position, workspace) in persisted.iter().enumerate() {
        let container = state.container(workspace.container_id).map_err(|_| {
            StorageError::DataCorruption(format!(
                "workspace {} links to missing container {}",
                workspace.id, workspace.container_id
            ))
        })?;
        insert_workspace(tx, workspace, container, position as i64)?;

        for pin in &workspace.essentials {
            insert_essential(tx, workspace.id, pin)?;
        }

        for (tab_position, tab_id) in workspace.tab_order.iter().enumerate() {
            let tab = state.tabs.iter().find(|t| t.id == *tab_id).ok_or_else(|| {
                StorageError::DataCorruption(format!(
                    "workspace {} references missing tab {tab_id}",
                    workspace.id
                ))
            })?;
            insert_tab(tx, tab, tab_position as i64)?;
        }
    }

    save_settings(tx, &state.settings)?;

    let persisted_active = persisted
        .iter()
        .any(|w| w.id == state.active_workspace_id)
        .then_some(state.active_workspace_id)
        .or_else(|| persisted.first().map(|w| w.id));
    if let Some(active) = persisted_active {
        upsert_meta(tx, META_ACTIVE_WORKSPACE, &uuid_string(active.into()))?;
    }

    Ok(())
}

fn clear_all(tx: &Transaction<'_>) -> StorageResult<()> {
    for table in ["essentials", "tabs", "workspaces", "containers", "settings"] {
        tx.execute(&format!("DELETE FROM {table}"), [])?;
    }

    Ok(())
}

/// Persist the workspaces that had their own window at exit (see the [`Storage`](crate::Storage)
/// trait). Serialised as a JSON array under the `windowed_workspaces` meta key.
pub fn save_windowed_workspaces(conn: &Connection, ids: &[WorkspaceId]) -> StorageResult<()> {
    let json = serde_json::to_string(ids)?;
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![META_WINDOWED_WORKSPACES, json],
    )?;

    Ok(())
}

/// Read the workspaces to reopen in their own windows on launch. A missing or
/// unparsable entry yields an empty list (restore just the main window).
pub fn load_windowed_workspaces(conn: &Connection) -> StorageResult<Vec<WorkspaceId>> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![META_WINDOWED_WORKSPACES],
            |row| row.get(0),
        )
        .map(Some)
        .or_else(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })?;

    Ok(value
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default())
}

/// Set an arbitrary app-managed meta key (see the `Storage` trait).
pub fn set_meta(conn: &Connection, key: &str, value: &str) -> StorageResult<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;

    Ok(())
}

/// Read a meta key; `None` when absent.
pub fn get_meta(conn: &Connection, key: &str) -> StorageResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .map(Some)
        .or_else(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })?)
}

fn insert_container(
    tx: &Transaction<'_>,
    container: &Container,
    position: i64,
) -> StorageResult<()> {
    let upstream_proxy_json = container
        .upstream_proxy
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    tx.execute(
        "INSERT INTO containers (id, position, name, kind, privacy_mode, upstream_proxy, lockdown)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            uuid_string(container.id.into()),
            position,
            container.name,
            enum_to_text(&container.kind)?,
            enum_to_text(&container.privacy_mode)?,
            upstream_proxy_json,
            container.lockdown,
        ],
    )?;
    Ok(())
}

/// The workspace's protection are written from its container, and
/// read back only to rebuild a lost one.
fn insert_workspace(
    tx: &Transaction<'_>,
    workspace: &Workspace,
    container: &Container,
    position: i64,
) -> StorageResult<()> {
    let pane_tree_json = workspace
        .pane_tree
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let upstream_proxy_json = container
        .upstream_proxy
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let tab_folders_json = if workspace.tab_folders.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&workspace.tab_folders)?)
    };
    let background_json = workspace
        .background
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let background_drafts_json = if workspace.background_drafts.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&workspace.background_drafts)?)
    };
    tx.execute(
        "INSERT INTO workspaces (id, position, name, accent, icon, privacy_mode, active_tab_id, pane_tree, upstream_proxy, tab_folders, background, custom_accent, background_drafts, lockdown, container_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            uuid_string(workspace.id.into()),
            position,
            workspace.name,
            enum_to_text(&workspace.accent)?,
            workspace.icon,
            enum_to_text(&container.privacy_mode)?,
            workspace.active_tab_id.map(|id| uuid_string(id.into())),
            pane_tree_json,
            upstream_proxy_json,
            tab_folders_json,
            background_json,
            workspace.custom_accent,
            background_drafts_json,
            container.lockdown,
            uuid_string(workspace.container_id.into()),
        ],
    )?;

    Ok(())
}

fn insert_tab(tx: &Transaction<'_>, tab: &Tab, position: i64) -> StorageResult<()> {
    tx.execute(
        "INSERT INTO tabs (id, workspace_id, position, url, title, favicon_hash,
                           pinned, muted, created_at, last_active_at, zoom, folder_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            uuid_string(tab.id.into()),
            uuid_string(tab.workspace_id.into()),
            position,
            tab.url,
            tab.title,
            tab.favicon.as_ref().map(|f| f.hash.clone()),
            tab.pinned,
            tab.muted,
            tab.created_at,
            tab.last_active_at,
            None::<f64>,
            tab.folder_id.map(|id| uuid_string(id.into())),
        ],
    )?;

    Ok(())
}

fn insert_essential(
    tx: &Transaction<'_>,
    workspace_id: WorkspaceId,
    pin: &EssentialPin,
) -> StorageResult<()> {
    tx.execute(
        "INSERT INTO essentials (workspace_id, slot, label, url, icon)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            uuid_string(workspace_id.into()),
            pin.slot as i64,
            pin.label,
            pin.url,
            pin.icon,
        ],
    )?;

    Ok(())
}

fn save_settings(tx: &Transaction<'_>, settings: &UserSettings) -> StorageResult<()> {
    let json = serde_json::to_string(settings)?;
    tx.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)",
        params![SETTINGS_KEY, json],
    )?;

    Ok(())
}

fn upsert_meta(tx: &Transaction<'_>, key: &str, value: &str) -> StorageResult<()> {
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;

    Ok(())
}

// ===========================================================================
// LOAD
// ===========================================================================

pub fn load(conn: &Connection) -> StorageResult<Option<BrowserState>> {
    let rows = load_workspaces(conn)?;
    if rows.is_empty() {
        return Ok(None);
    }
    let (workspaces, containers) = linked(rows, load_containers(conn)?);

    // Loaded in (workspace_id, position) order
    let mut tabs = load_tabs(conn)?;
    let essentials = load_essentials(conn)?;
    let settings = load_settings(conn)?.unwrap_or_default();
    let active_workspace_id = load_active_workspace(conn)?
        .or_else(|| workspaces.first().map(|w| w.id))
        .ok_or_else(|| {
            StorageError::DataCorruption(
                "no active workspace and no workspaces to fall back to".into(),
            )
        })?;

    let workspaces = assemble_workspaces(workspaces, &tabs, essentials);

    // The BrowserState convention is that `tabs` follows insertion order,
    // which equals `created_at` ASC. Re-sort after assemble has consumed the
    // position-ordered Vec.
    tabs.sort_by_key(|t| t.created_at);

    let state = BrowserState {
        workspaces,
        containers,
        tabs,
        active_workspace_id,
        settings,
    };

    super::validate(&state)?;
    Ok(Some(state))
}

/// Each workspace with the container it links to, rebuilt under the same id
/// from its first workspace's columns when that is gone. Global comes back
/// as Global, from its workspaces' columns or with defaults, and a kind a
/// saved profile never holds is set right (the Global id is Global, and
/// private containers are never saved).
fn linked(
    rows: Vec<(Workspace, Container)>,
    mut containers: Vec<Container>,
) -> (Vec<Workspace>, Vec<Container>) {
    for container in &mut containers {
        let kind = if container.id == GLOBAL_CONTAINER_ID {
            ContainerKind::Global
        } else {
            ContainerKind::Regular
        };
        if kind != container.kind {
            tracing::warn!(
                "storage: container {} was saved as {:?}; loaded as {kind:?}",
                container.id,
                container.kind
            );
            container.kind = kind;
        }
    }
    let mut workspaces = Vec::with_capacity(rows.len());
    for (workspace, columns) in rows {
        let id = workspace.container_id;
        if !containers.iter().any(|c| c.id == id) {
            tracing::warn!(
                "storage: container {id} was lost; rebuilt from workspace {}'s columns",
                workspace.id
            );
            let rebuilt = if id == GLOBAL_CONTAINER_ID {
                Container {
                    privacy_mode: columns.privacy_mode,
                    upstream_proxy: columns.upstream_proxy,
                    lockdown: columns.lockdown,
                    ..Container::global()
                }
            } else {
                Container { id, ..columns }
            };
            if id == GLOBAL_CONTAINER_ID {
                containers.insert(0, rebuilt);
            } else {
                containers.push(rebuilt);
            }
        }
        workspaces.push(workspace);
    }

    if !containers.iter().any(|c| c.id == GLOBAL_CONTAINER_ID) {
        containers.insert(0, Container::global());
    }

    (workspaces, containers)
}

/// Every container row's id as stored, whether or not the rest reads.
pub fn stored_container_ids(conn: &Connection) -> StorageResult<Vec<String>> {
    let mut stmt = conn.prepare("SELECT CAST(id AS TEXT) FROM containers")?;
    let ids = stmt.query_map([], |row| row.get::<_, String>(0))?;
    Ok(ids.collect::<Result<_, _>>()?)
}

/// A row that does not read fails the load: rebuilding it from its
/// workspaces' columns, as [`linked`] does for a lost one, could browse on a
/// weaker mode or route.
fn load_containers(conn: &Connection) -> StorageResult<Vec<Container>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, kind, privacy_mode, upstream_proxy, lockdown
         FROM containers ORDER BY position ASC",
    )?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        out.push(read_container(row).map_err(|err| context("a container", err))?);
    }
    Ok(out)
}

fn read_container(row: &rusqlite::Row<'_>) -> StorageResult<Container> {
    let upstream_proxy_json: Option<String> = row.get(4)?;
    Ok(Container {
        id: ContainerId::from(parse_uuid(&row.get::<_, String>(0)?)?),
        name: row.get(1)?,
        kind: enum_from_text::<ContainerKind>(&row.get::<_, String>(2)?)?,
        privacy_mode: enum_from_text::<PrivacyMode>(&row.get::<_, String>(3)?)?,
        upstream_proxy: upstream_proxy_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?,
        lockdown: row.get(5)?,
    })
}

/// Workspaces without their tab_order / pinned_tab_ids / essentials filled in,
/// each with the container its columns describe. Those derive from the `tabs`
/// and `essentials` tables and get attached in [`assemble_workspaces`].
fn load_workspaces(conn: &Connection) -> StorageResult<Vec<(Workspace, Container)>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, accent, icon, privacy_mode, active_tab_id, pane_tree, upstream_proxy, tab_folders, background, custom_accent, background_drafts, lockdown, container_id
         FROM workspaces ORDER BY position ASC",
    )?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();

    while let Some(row) = rows.next()? {
        let id_str: String = row.get(0)?;
        let active_tab_id_str: Option<String> = row.get(5)?;
        let pane_tree = lenient(row.get::<_, Option<String>>(6)?, "split layout", &id_str);
        let upstream_proxy_json: Option<String> = row.get(7)?;
        let upstream_proxy = upstream_proxy_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|err| context(&format!("workspace {id_str}'s proxy"), err.into()))?;
        let tab_folders_json: Option<String> = row.get(8)?;
        let tab_folders: Vec<TabFolder> = tab_folders_json
            .as_deref()
            .map(|json| salvage::folders(json, &id_str))
            .transpose()?
            .unwrap_or_default();
        let background = lenient(row.get::<_, Option<String>>(9)?, "background", &id_str);
        let background_drafts = lenient(
            row.get::<_, Option<String>>(11)?,
            "background drafts",
            &id_str,
        )
        .unwrap_or_default();

        let id = WorkspaceId::from(parse_uuid(&id_str)?);
        let name: String = row.get(1)?;
        let mode = enum_from_text::<PrivacyMode>(&row.get::<_, String>(4)?)
            .map_err(|err| context(&format!("workspace {id_str}'s privacy mode"), err))?;
        let own = Container::own(id, &name, false, mode)
            .with_upstream_proxy(upstream_proxy)
            .with_lockdown(row.get(12)?);
        let container_id = row
            .get::<_, Option<String>>(13)?
            .as_deref()
            .and_then(|text| parse_uuid(text).ok())
            .map_or(own.id, ContainerId::from);

        let workspace = Workspace {
            id,
            name,
            accent: enum_from_text::<AccentColor>(&row.get::<_, String>(2)?).unwrap_or_else(
                |err| {
                    tracing::warn!(
                        "storage: workspace {id_str}'s accent did not read ({err}); default used"
                    );
                    AccentColor::default()
                },
            ),
            icon: row.get(3)?,
            active_tab_id: active_tab_id_str
                .as_deref()
                .map(parse_uuid)
                .transpose()?
                .map(TabId::from),
            container_id,
            pane_tree,
            tab_order: Vec::new(),
            pinned_tab_ids: Vec::new(),
            tab_folders,
            selected_folder_id: None,
            essentials: Vec::new(),
            background,
            custom_accent: row.get(10)?,
            background_drafts,
        };
        out.push((workspace, own));
    }

    Ok(out)
}

/// A value a newer build saved, of a kind this one cannot read, loads as
/// none.
fn lenient<T: serde::de::DeserializeOwned>(
    json: Option<String>,
    column: &str,
    id: &str,
) -> Option<T> {
    serde_json::from_str(&json?)
        .inspect_err(|err| {
            tracing::warn!("storage: workspace {id}'s {column} did not read ({err}); left out")
        })
        .ok()
}

fn load_tabs(conn: &Connection) -> StorageResult<Vec<Tab>> {
    let mut stmt = conn.prepare(
        "SELECT id, workspace_id, url, title, favicon_hash, pinned, muted,
                created_at, last_active_at, zoom, folder_id
         FROM tabs
         ORDER BY workspace_id ASC, position ASC",
    )?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();

    while let Some(row) = rows.next()? {
        let id_str: String = row.get(0)?;
        let workspace_id_str: String = row.get(1)?;
        let favicon_hash: Option<String> = row.get(4)?;
        let folder_id_str: Option<String> = row.get(10)?;

        out.push(Tab {
            id: TabId::from(parse_uuid(&id_str)?),
            workspace_id: WorkspaceId::from(parse_uuid(&workspace_id_str)?),
            url: row.get::<_, Url>(2)?,
            title: row.get(3)?,
            favicon: favicon_hash.map(|hash| FaviconRef { hash }),
            pinned: row.get(5)?,
            folder_id: folder_id_str
                .as_deref()
                .map(parse_uuid)
                .transpose()?
                .map(TabFolderId::from),
            muted: row.get(6)?,
            loading: false,
            reader: false,
            translated: false,
            translatable_from: None,
            load_error: None,
            can_go_back: false,
            can_go_forward: false,
            created_at: row.get::<_, DateTime<Utc>>(7)?,
            last_active_at: row.get::<_, DateTime<Utc>>(8)?,
        });
    }

    Ok(out)
}

fn load_essentials(conn: &Connection) -> StorageResult<HashMap<WorkspaceId, Vec<EssentialPin>>> {
    let mut stmt = conn.prepare(
        "SELECT workspace_id, slot, label, url, icon FROM essentials
         ORDER BY workspace_id ASC, slot ASC",
    )?;
    let mut rows = stmt.query([])?;
    let mut out: HashMap<WorkspaceId, Vec<EssentialPin>> = HashMap::new();

    while let Some(row) = rows.next()? {
        let workspace_id_str: String = row.get(0)?;
        let workspace_id = WorkspaceId::from(parse_uuid(&workspace_id_str)?);

        out.entry(workspace_id).or_default().push(EssentialPin {
            slot: row.get::<_, i64>(1)? as u8,
            label: row.get(2)?,
            url: row.get(3)?,
            icon: row.get(4)?,
        });
    }

    Ok(out)
}

fn load_settings(conn: &Connection) -> StorageResult<Option<UserSettings>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![SETTINGS_KEY],
            |row| row.get(0),
        )
        .map(Some)
        .or_else(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })?;

    json.as_deref().map(salvage::settings).transpose()
}

fn load_active_workspace(conn: &Connection) -> StorageResult<Option<WorkspaceId>> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![META_ACTIVE_WORKSPACE],
            |row| row.get(0),
        )
        .map(Some)
        .or_else(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })?;

    value
        .as_deref()
        .map(parse_uuid)
        .transpose()
        .map(|opt| opt.map(WorkspaceId::from))
}

fn assemble_workspaces(
    workspaces: Vec<Workspace>,
    tabs: &[Tab],
    mut essentials: HashMap<WorkspaceId, Vec<EssentialPin>>,
) -> Vec<Workspace> {
    workspaces
        .into_iter()
        .map(|workspace| {
            let id = workspace.id;
            let tab_order: Vec<TabId> = tabs
                .iter()
                .filter(|t| t.workspace_id == id)
                .map(|t| t.id)
                .collect();
            let pinned_tab_ids: Vec<TabId> = tabs
                .iter()
                .filter(|t| t.workspace_id == id && t.pinned)
                .map(|t| t.id)
                .collect();
            let selected_folder_id = workspace
                .active_tab_id
                .and_then(|active| tabs.iter().find(|t| t.id == active))
                .and_then(|t| t.folder_id);
            Workspace {
                tab_order,
                pinned_tab_ids,
                selected_folder_id,
                essentials: essentials.remove(&id).unwrap_or_default(),
                ..workspace
            }
        })
        .collect()
}

// ===========================================================================
// Helpers
// ===========================================================================

/// Names what did not read.
fn context(what: &str, err: StorageError) -> StorageError {
    StorageError::DataCorruption(format!("{what}: {err}"))
}

fn uuid_string(id: Uuid) -> String {
    id.to_string()
}

fn parse_uuid(s: &str) -> StorageResult<Uuid> {
    Uuid::parse_str(s).map_err(StorageError::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    use wis_core::{Background, SceneBackground};

    fn saved(background: &str, drafts: &str) -> BrowserState {
        let mut conn = Connection::open_in_memory().expect("in-memory DB");
        super::super::migrations::run(&mut conn).expect("migrations");
        let tx = conn.transaction().unwrap();
        save(&tx, &BrowserState::new_with_defaults()).unwrap();
        tx.commit().unwrap();
        conn.execute(
            "UPDATE workspaces SET background = ?1, background_drafts = ?2",
            params![background, drafts],
        )
        .unwrap();
        load(&conn).unwrap().expect("a saved state")
    }

    fn scene(id: &str, dim: u8) -> SceneBackground {
        SceneBackground {
            scene: id.into(),
            dim,
            options: Default::default(),
        }
    }

    #[test]
    fn a_background_kind_this_build_lacks_loads_as_none_and_spares_the_drafts() {
        let state = saved(
            r#"{"video":{"src":"clip.mp4"}}"#,
            r#"{"scene":{"scene":"aurora","dim":10}}"#,
        );
        assert!(!state.workspaces.is_empty());
        for w in &state.workspaces {
            assert_eq!(w.background, None);
            assert_eq!(w.background_drafts.scene, Some(scene("aurora", 10)));
        }
    }

    #[test]
    fn unreadable_drafts_load_as_none_and_an_unknown_scene_is_kept() {
        let state = saved(
            r#"{"scene":{"scene":"lava","dim":0}}"#,
            r#"{"gradient":"spiral"}"#,
        );
        for w in &state.workspaces {
            assert_eq!(w.background, Some(Background::Scene(scene("lava", 0))));
            assert!(w.background_drafts.is_empty());
        }
    }
}
