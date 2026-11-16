//! SQLite queries backing canvases (see `wis_core::canvas::board`).

use rusqlite::{params, Connection, OptionalExtension, Row};
use uuid::Uuid;
use wis_core::canvas::board::{CanvasDocUpdate, CanvasRecord, CanvasSummary};
use wis_core::{CanvasId, WorkspaceId};

use crate::error::{StorageError, StorageResult};

/// A workspace's canvases, most recently changed first.
pub fn list(conn: &Connection, workspace_id: WorkspaceId) -> StorageResult<Vec<CanvasSummary>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, updated_at FROM canvases WHERE workspace_id = ?1 ORDER BY updated_at DESC, name",
    )?;
    let rows = stmt.query_map(params![key(workspace_id.as_uuid())], |row| {
        Ok(CanvasSummary {
            id: CanvasId::from(read_uuid(row, 0)?),
            name: row.get(1)?,
            updated_at: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn load(
    conn: &Connection,
    workspace_id: WorkspaceId,
    id: CanvasId,
) -> StorageResult<Option<CanvasRecord>> {
    Ok(conn
        .query_row(
            "SELECT id, workspace_id, name, doc, created_at, updated_at FROM canvases
             WHERE id = ?1 AND workspace_id = ?2",
            params![key(id.as_uuid()), key(workspace_id.as_uuid())],
            read_record,
        )
        .optional()?)
}

pub fn insert(conn: &Connection, canvas: &CanvasRecord) -> StorageResult<()> {
    conn.execute(
        "INSERT INTO canvases (id, workspace_id, name, doc, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            key(canvas.id.as_uuid()),
            key(canvas.workspace_id.as_uuid()),
            canvas.name,
            canvas.doc,
            canvas.created_at,
            canvas.updated_at,
        ],
    )?;
    Ok(())
}

/// True when the canvas exists in that workspace.
pub fn rename(
    conn: &Connection,
    workspace_id: WorkspaceId,
    id: CanvasId,
    name: &str,
    updated_at: i64,
) -> StorageResult<bool> {
    let changed = conn.execute(
        "UPDATE canvases SET name = ?1, updated_at = ?2 WHERE id = ?3 AND workspace_id = ?4",
        params![
            name,
            updated_at,
            key(id.as_uuid()),
            key(workspace_id.as_uuid())
        ],
    )?;
    Ok(changed > 0)
}

/// Write newer documents in one transaction; returns the canvases that still
/// existed to take them.
pub fn save_docs(conn: &mut Connection, docs: &[CanvasDocUpdate]) -> StorageResult<Vec<CanvasId>> {
    let tx = conn.transaction()?;
    let mut written = Vec::new();
    {
        let mut stmt = tx.prepare(
            "UPDATE canvases SET doc = ?1, updated_at = ?2 WHERE id = ?3 AND workspace_id = ?4",
        )?;
        for update in docs {
            let changed = stmt.execute(params![
                update.doc,
                update.updated_at,
                key(update.id.as_uuid()),
                key(update.workspace_id.as_uuid()),
            ])?;
            if changed > 0 {
                written.push(update.id);
            }
        }
    }
    tx.commit()?;
    Ok(written)
}

/// True when the canvas existed in that workspace.
pub fn delete(conn: &Connection, workspace_id: WorkspaceId, id: CanvasId) -> StorageResult<bool> {
    let tx = conn.unchecked_transaction()?;
    let changed = tx.execute(
        "DELETE FROM canvases WHERE id = ?1 AND workspace_id = ?2",
        params![key(id.as_uuid()), key(workspace_id.as_uuid())],
    )?;
    tx.execute(
        "DELETE FROM meta WHERE key = ?1",
        params![agent_key(workspace_id, id)],
    )?;
    tx.commit()?;
    Ok(changed > 0)
}

pub fn delete_workspace(conn: &Connection, workspace_id: WorkspaceId) -> StorageResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM canvases WHERE workspace_id = ?1",
        params![key(workspace_id.as_uuid())],
    )?;
    tx.execute(
        "DELETE FROM meta WHERE key = ?1",
        params![opened_key(workspace_id)],
    )?;
    tx.execute(
        "DELETE FROM meta WHERE substr(key, 1, length(?1)) = ?1",
        params![agent_prefix(workspace_id)],
    )?;
    tx.commit()?;
    Ok(())
}

/// Drops histories whose canvas is gone; returns how many.
pub fn prune_agent_logs(conn: &Connection) -> StorageResult<usize> {
    Ok(conn.execute(
        "DELETE FROM meta WHERE substr(key, 1, length(?1)) = ?1
         AND NOT EXISTS (
             SELECT 1 FROM canvases c WHERE ?1 || c.workspace_id || ':' || c.id = meta.key
         )",
        params![AGENT_PREFIX],
    )?)
}

/// A canvas's agent history, kept in `meta` under its workspace.
pub fn agent_log(
    conn: &Connection,
    workspace_id: WorkspaceId,
    id: CanvasId,
) -> StorageResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![agent_key(workspace_id, id)],
            |row| row.get(0),
        )
        .optional()?)
}

/// Keeps the history, or drops it for `None`; false when the canvas is not
/// in that workspace.
pub fn set_agent_log(
    conn: &Connection,
    workspace_id: WorkspaceId,
    id: CanvasId,
    log: Option<&str>,
) -> StorageResult<bool> {
    let entry = agent_key(workspace_id, id);
    let Some(log) = log else {
        conn.execute("DELETE FROM meta WHERE key = ?1", params![entry])?;
        return Ok(true);
    };
    let changed = conn.execute(
        "INSERT INTO meta (key, value)
         SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM canvases WHERE id = ?3 AND workspace_id = ?4)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![entry, log, key(id.as_uuid()), key(workspace_id.as_uuid())],
    )?;
    Ok(changed > 0)
}

const AGENT_PREFIX: &str = "canvas_agent:";

fn agent_prefix(workspace_id: WorkspaceId) -> String {
    format!("{AGENT_PREFIX}{}:", workspace_id.as_uuid())
}

fn agent_key(workspace_id: WorkspaceId, id: CanvasId) -> String {
    format!("{}{}", agent_prefix(workspace_id), id.as_uuid())
}

/// The canvas opened last in the workspace, kept in `meta`; an unreadable
/// entry counts as none.
pub fn opened(conn: &Connection, workspace_id: WorkspaceId) -> StorageResult<Option<CanvasId>> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![opened_key(workspace_id)],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value
        .and_then(|text| Uuid::parse_str(&text).ok())
        .map(CanvasId::from))
}

pub fn set_opened(conn: &Connection, workspace_id: WorkspaceId, id: CanvasId) -> StorageResult<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![opened_key(workspace_id), key(id.as_uuid())],
    )?;
    Ok(())
}

fn opened_key(workspace_id: WorkspaceId) -> String {
    format!("canvas_opened:{}", workspace_id.as_uuid())
}

fn key(id: &Uuid) -> String {
    id.to_string()
}

fn read_uuid(row: &Row<'_>, index: usize) -> rusqlite::Result<Uuid> {
    let text: String = row.get(index)?;
    Uuid::parse_str(&text).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(StorageError::DataCorruption(format!(
                "invalid uuid {text}: {err}"
            ))),
        )
    })
}

fn read_record(row: &Row<'_>) -> rusqlite::Result<CanvasRecord> {
    Ok(CanvasRecord {
        id: CanvasId::from(read_uuid(row, 0)?),
        workspace_id: WorkspaceId::from(read_uuid(row, 1)?),
        name: row.get(2)?,
        doc: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let mut conn = Connection::open_in_memory().expect("in-memory DB");
        super::super::migrations::run(&mut conn).expect("migrations");
        conn
    }

    fn canvas(ws: WorkspaceId, name: &str, at: i64) -> CanvasRecord {
        CanvasRecord {
            id: CanvasId::new(),
            workspace_id: ws,
            name: name.into(),
            doc: "{}".into(),
            created_at: at,
            updated_at: at,
        }
    }

    #[test]
    fn canvases_list_per_workspace_newest_first_and_load_whole() {
        let conn = conn();
        let (ws, other) = (WorkspaceId::new(), WorkspaceId::new());
        let old = canvas(ws, "Old", 1);
        let new = canvas(ws, "New", 2);
        insert(&conn, &old).unwrap();
        insert(&conn, &new).unwrap();
        insert(&conn, &canvas(other, "Elsewhere", 3)).unwrap();

        assert_eq!(list(&conn, ws).unwrap(), vec![new.summary(), old.summary()]);
        assert_eq!(load(&conn, ws, old.id).unwrap(), Some(old.clone()));
        assert_eq!(
            load(&conn, other, old.id).unwrap(),
            None,
            "never across workspaces"
        );
    }

    #[test]
    fn renames_and_deletes_stay_in_their_workspace() {
        let conn = conn();
        let (ws, other) = (WorkspaceId::new(), WorkspaceId::new());
        let b = canvas(ws, "Plans", 1);
        insert(&conn, &b).unwrap();

        assert!(!rename(&conn, other, b.id, "Stolen", 5).unwrap());
        assert!(rename(&conn, ws, b.id, "Trip", 5).unwrap());
        let renamed = load(&conn, ws, b.id).unwrap().unwrap();
        assert_eq!((renamed.name.as_str(), renamed.updated_at), ("Trip", 5));

        assert!(!delete(&conn, other, b.id).unwrap());
        assert!(delete(&conn, ws, b.id).unwrap());
        assert_eq!(load(&conn, ws, b.id).unwrap(), None);
    }

    #[test]
    fn saved_documents_land_only_on_canvases_that_exist() {
        let mut conn = conn();
        let ws = WorkspaceId::new();
        let b = canvas(ws, "Plans", 1);
        insert(&conn, &b).unwrap();
        let gone = CanvasId::new();

        let written = save_docs(
            &mut conn,
            &[
                CanvasDocUpdate {
                    workspace_id: ws,
                    id: b.id,
                    doc: r#"{"cards":[]}"#.into(),
                    updated_at: 9,
                },
                CanvasDocUpdate {
                    workspace_id: ws,
                    id: gone,
                    doc: "{}".into(),
                    updated_at: 9,
                },
            ],
        )
        .unwrap();

        assert_eq!(written, vec![b.id]);
        let saved = load(&conn, ws, b.id).unwrap().unwrap();
        assert_eq!(
            (saved.doc.as_str(), saved.updated_at),
            (r#"{"cards":[]}"#, 9)
        );
    }

    #[test]
    fn the_canvas_opened_last_is_kept_per_workspace_and_goes_with_it() {
        let conn = conn();
        let (ws, other) = (WorkspaceId::new(), WorkspaceId::new());
        let (a, b, c) = (CanvasId::new(), CanvasId::new(), CanvasId::new());
        assert_eq!(opened(&conn, ws).unwrap(), None);

        set_opened(&conn, ws, a).unwrap();
        set_opened(&conn, other, b).unwrap();
        set_opened(&conn, ws, c).unwrap();
        assert_eq!(opened(&conn, ws).unwrap(), Some(c));
        assert_eq!(opened(&conn, other).unwrap(), Some(b));

        delete_workspace(&conn, ws).unwrap();
        assert_eq!(opened(&conn, ws).unwrap(), None);
        assert_eq!(opened(&conn, other).unwrap(), Some(b));
    }

    #[test]
    fn an_agent_history_stays_with_its_canvas_and_goes_with_it() {
        let conn = conn();
        let (ws, other) = (WorkspaceId::new(), WorkspaceId::new());
        let (a, b, c) = (
            canvas(ws, "A", 1),
            canvas(ws, "B", 1),
            canvas(other, "C", 1),
        );
        for record in [&a, &b, &c] {
            insert(&conn, record).unwrap();
        }
        assert_eq!(agent_log(&conn, ws, a.id).unwrap(), None);

        assert!(set_agent_log(&conn, ws, a.id, Some("one")).unwrap());
        assert!(set_agent_log(&conn, ws, a.id, Some("two")).unwrap());
        assert!(set_agent_log(&conn, ws, b.id, Some("b")).unwrap());
        assert!(set_agent_log(&conn, other, c.id, Some("c")).unwrap());
        assert_eq!(agent_log(&conn, ws, a.id).unwrap().as_deref(), Some("two"));
        assert_eq!(
            agent_log(&conn, other, a.id).unwrap(),
            None,
            "never across workspaces"
        );
        assert!(!set_agent_log(&conn, other, a.id, Some("x")).unwrap());
        assert!(!set_agent_log(&conn, ws, CanvasId::new(), Some("x")).unwrap());

        set_agent_log(&conn, ws, b.id, None).unwrap();
        assert_eq!(agent_log(&conn, ws, b.id).unwrap(), None);

        delete(&conn, ws, a.id).unwrap();
        assert_eq!(
            agent_log(&conn, ws, a.id).unwrap(),
            None,
            "deleted with its canvas"
        );

        set_agent_log(&conn, ws, b.id, Some("b")).unwrap();
        delete_workspace(&conn, ws).unwrap();
        assert_eq!(
            agent_log(&conn, ws, b.id).unwrap(),
            None,
            "deleted with its workspace"
        );
        assert_eq!(agent_log(&conn, other, c.id).unwrap().as_deref(), Some("c"));
    }

    #[test]
    fn histories_whose_canvas_is_gone_are_swept() {
        let conn = conn();
        let ws = WorkspaceId::new();
        let (kept, gone) = (canvas(ws, "Kept", 1), canvas(ws, "Gone", 1));
        insert(&conn, &kept).unwrap();
        insert(&conn, &gone).unwrap();
        set_agent_log(&conn, ws, kept.id, Some("kept")).unwrap();
        set_agent_log(&conn, ws, gone.id, Some("gone")).unwrap();
        // As an older build deletes: the canvas row only.
        conn.execute(
            "DELETE FROM canvases WHERE id = ?1",
            params![key(gone.id.as_uuid())],
        )
        .unwrap();
        set_opened(&conn, ws, kept.id).unwrap();

        assert_eq!(prune_agent_logs(&conn).unwrap(), 1);
        assert_eq!(
            agent_log(&conn, ws, kept.id).unwrap().as_deref(),
            Some("kept")
        );
        assert_eq!(agent_log(&conn, ws, gone.id).unwrap(), None);
        assert_eq!(
            opened(&conn, ws).unwrap(),
            Some(kept.id),
            "other meta stays"
        );
        assert_eq!(prune_agent_logs(&conn).unwrap(), 0);
    }

    #[test]
    fn deleting_a_workspace_takes_only_its_canvases() {
        let conn = conn();
        let (ws, other) = (WorkspaceId::new(), WorkspaceId::new());
        insert(&conn, &canvas(ws, "A", 1)).unwrap();
        let kept = canvas(other, "B", 1);
        insert(&conn, &kept).unwrap();

        delete_workspace(&conn, ws).unwrap();

        assert!(list(&conn, ws).unwrap().is_empty());
        assert_eq!(list(&conn, other).unwrap(), vec![kept.summary()]);
    }
}
