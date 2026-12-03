//! A saved session-cookie snapshot that cannot be read is an error, not
//! "nothing saved": the shell keeps a snapshot it could not read.

use std::fs;

use wis_core::ContainerId;
use wis_storage::{SqliteStorage, Storage};

#[test]
fn an_unreadable_snapshot_is_an_error_and_a_missing_one_is_none() {
    let dir = std::env::temp_dir().join(format!("wis-session-cookies-test-{}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("clear temp db dir");
    }
    fs::create_dir_all(&dir).expect("create temp db dir");
    let path = dir.join("wis.db");
    let store = SqliteStorage::open(&path).expect("open DB");
    let container = ContainerId::new();
    store
        .save_session_cookies(container, "sealed")
        .expect("save");

    let raw = rusqlite::Connection::open(&path).expect("open raw");
    raw.execute("UPDATE session_cookies SET data = x'00ff'", [])
        .expect("store a blob");
    drop(raw);

    assert!(store.load_session_cookies(container, 14).is_err());
    assert_eq!(
        store
            .load_session_cookies(ContainerId::new(), 14)
            .expect("no row"),
        None
    );

    drop(store);
    fs::remove_dir_all(&dir).expect("remove temp db dir");
}
