//! Cookies & site-data management via WebKit's `WKWebsiteDataStore`.
//!
//! Each saved container has its own persistent data store, keyed by the
//! container's id (see [`crate::data::site_store`]). A workspace's site data is
//! its container's, reached with `+[WKWebsiteDataStore dataStoreForIdentifier:]`
//! so cookies/cache/local-storage can be wiped without needing a live webview.
//!
//! The WebKit data-store APIs are asynchronous (completion handlers) and must
//! run on the main thread, so each command hops onto the main thread, kicks off
//! the work, and bridges the completion block back to the awaiting command
//! through a oneshot channel.

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use wis_core::{WisError, WisResult, WorkspaceId};

use crate::state::AppState;

/// A persisted session cookie (one with no expiry, which WebKit keeps only in
/// memory). This is snapshotted to storage and re-injected on launch so logins
/// survive a restart. Only the fields needed to recreate the cookie are kept.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
}

/// One stored-site entry: a domain (WebKit data-record display name) holding
/// cookies and/or other site data in a workspace's store.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SiteDataEntry {
    pub domain: String,
}

/// List the domains that have stored site data (cookies, cache, storage) in a
/// workspace's persistent store, sorted alphabetically. Private workspaces have
/// no persistent store, so this is empty for them.
#[tauri::command]
pub async fn list_site_data(
    app: AppHandle,
    workspace_id: WorkspaceId,
) -> WisResult<Vec<SiteDataEntry>> {
    #[cfg(target_os = "macos")]
    {
        let Some(bytes) = store_of(&app, workspace_id).await? else {
            return Ok(Vec::new());
        };
        let domains = list_site_data_mac(&app, bytes)
            .await
            .map_err(|message| WisError::InvalidInput { message })?;
        Ok(domains
            .into_iter()
            .map(|domain| SiteDataEntry { domain })
            .collect())
    }

    // WebView2 has no by-domain site-data enumeration like `WKWebsiteDataStore`,
    // so Windows lists the cookie domains; cache/storage are wiped wholesale by
    // `clear_site_data`.
    #[cfg(windows)]
    {
        let domains = imp_win::list(&app, workspace_id)
            .await
            .map_err(|message| WisError::InvalidInput { message })?;
        Ok(domains
            .into_iter()
            .map(|domain| SiteDataEntry { domain })
            .collect())
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (app, workspace_id);
        Ok(Vec::new())
    }
}

/// Remove all stored site data (cookies, cache, storage) for a single `domain`
/// in a workspace's store.
#[tauri::command]
pub async fn delete_site_data(
    app: AppHandle,
    workspace_id: WorkspaceId,
    domain: String,
) -> WisResult<()> {
    #[cfg(target_os = "macos")]
    if let Some(bytes) = store_of(&app, workspace_id).await? {
        delete_site_data_mac(&app, bytes, domain)
            .await
            .map_err(|message| WisError::InvalidInput { message })?;
    }

    #[cfg(windows)]
    {
        imp_win::delete(&app, workspace_id, domain)
            .await
            .map_err(|message| WisError::InvalidInput { message })?;
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (app, workspace_id, domain);

    Ok(())
}

/// One separable slice of a workspace's website data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiteDataKind {
    Cookies,
    /// Fetched responses: the HTTP disk and memory caches, the Cache API and
    /// the application cache.
    Cache,
    /// What pages keep for themselves: local and session storage, IndexedDB,
    /// Web SQL, service worker registrations and the file system API.
    Storage,
}

/// The `WKWebsiteDataType` names covered by `kinds`, or `None` when every
/// kind is asked for, in which case the store's own `allWebsiteDataTypes`
/// applies and also takes the types this list does not name (media keys,
/// hash salts, and whatever a newer WebKit adds).
#[cfg(any(target_os = "macos", test))]
fn website_data_types(kinds: &[SiteDataKind]) -> Option<Vec<&'static str>> {
    const COOKIES: &[&str] = &["WKWebsiteDataTypeCookies"];
    const CACHE: &[&str] = &[
        "WKWebsiteDataTypeDiskCache",
        "WKWebsiteDataTypeMemoryCache",
        "WKWebsiteDataTypeFetchCache",
        "WKWebsiteDataTypeOfflineWebApplicationCache",
    ];
    const STORAGE: &[&str] = &[
        "WKWebsiteDataTypeLocalStorage",
        "WKWebsiteDataTypeSessionStorage",
        "WKWebsiteDataTypeIndexedDBDatabases",
        "WKWebsiteDataTypeWebSQLDatabases",
        "WKWebsiteDataTypeServiceWorkerRegistrations",
        "WKWebsiteDataTypeFileSystem",
    ];

    let has = |kind: SiteDataKind| kinds.contains(&kind);
    if has(SiteDataKind::Cookies) && has(SiteDataKind::Cache) && has(SiteDataKind::Storage) {
        return None;
    }

    let mut names = Vec::new();
    if has(SiteDataKind::Cookies) {
        names.extend_from_slice(COOKIES);
    }
    if has(SiteDataKind::Cache) {
        names.extend_from_slice(CACHE);
    }
    if has(SiteDataKind::Storage) {
        names.extend_from_slice(STORAGE);
    }

    Some(names)
}

/// Wipe the given kinds of website data from a workspace's persistent store.
/// `since_unix` (seconds) keeps records last changed before that instant;
/// `None` wipes all time. Private workspaces keep no persistent
/// data, so nothing is cleared for them.
#[tauri::command]
pub async fn clear_site_data(
    app: AppHandle,
    workspace_id: WorkspaceId,
    kinds: Vec<SiteDataKind>,
    since_unix: Option<i64>,
) -> WisResult<()> {
    if kinds.is_empty() {
        return Err(WisError::InvalidInput {
            message: "pick at least one kind of site data".to_string(),
        });
    }

    let since_unix =
        wis_core::clear_since(since_unix, chrono::Utc::now())?.map(|at| at.timestamp());

    #[cfg(target_os = "macos")]
    if let Some(bytes) = store_of(&app, workspace_id).await? {
        clear_site_data_mac(&app, bytes, website_data_types(&kinds), since_unix)
            .await
            .map_err(|message| WisError::InvalidInput { message })?;
    }

    #[cfg(windows)]
    {
        imp_win::clear(&app, workspace_id, &kinds, since_unix)
            .await
            .map_err(|message| WisError::InvalidInput { message })?;
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (app, workspace_id, since_unix);

    Ok(())
}

#[cfg(target_os = "macos")]
async fn clear_site_data_mac(
    app: &AppHandle,
    uuid_bytes: [u8; 16],
    types: Option<Vec<&'static str>>,
    since_unix: Option<i64>,
) -> Result<(), String> {
    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::sync::Mutex;

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let tx = Mutex::new(Some(tx));

    app.run_on_main_thread(move || unsafe {
        // NSUUID from the container store's 16 identifier bytes.
        let uuid: *mut AnyObject = msg_send![class!(NSUUID), alloc];
        let uuid: *mut AnyObject = msg_send![uuid, initWithUUIDBytes: uuid_bytes.as_ptr()];

        let store: *mut AnyObject =
            msg_send![class!(WKWebsiteDataStore), dataStoreForIdentifier: uuid];
        let types: *mut AnyObject = match &types {
            None => msg_send![class!(WKWebsiteDataStore), allWebsiteDataTypes],
            Some(names) => {
                let set: *mut AnyObject =
                    msg_send![class!(NSMutableSet), setWithCapacity: names.len()];
                for name in names {
                    let _: () = msg_send![set, addObject: ns_string_new(name)];
                }
                set
            }
        };
        let since: *mut AnyObject = match since_unix {
            None => msg_send![class!(NSDate), distantPast],
            Some(secs) => msg_send![class!(NSDate), dateWithTimeIntervalSince1970: secs as f64],
        };

        // Completion handler signals the awaiting task. WebKit Block_copy's the
        // block, so it outlives this closure.
        let handler = RcBlock::new(move || {
            if let Ok(mut guard) = tx.lock() {
                if let Some(tx) = guard.take() {
                    let _ = tx.send(());
                }
            }
        });

        let _: () = msg_send![
            store,
            removeDataOfTypes: types,
            modifiedSince: since,
            completionHandler: &*handler,
        ];
    })
    .map_err(|err| format!("run_on_main_thread: {err}"))?;

    rx.await
        .map_err(|_| "site-data clear completion dropped".to_string())
}

/// Read an `NSString*` (or null) into an owned Rust `String`.
#[cfg(target_os = "macos")]
unsafe fn ns_string(ptr: *mut objc2::runtime::AnyObject) -> String {
    use objc2::msg_send;
    if ptr.is_null() {
        return String::new();
    }

    let utf8: *const std::os::raw::c_char = msg_send![ptr, UTF8String];
    if utf8.is_null() {
        return String::new();
    }

    std::ffi::CStr::from_ptr(utf8)
        .to_string_lossy()
        .into_owned()
}

#[cfg(target_os = "macos")]
async fn list_site_data_mac(app: &AppHandle, uuid_bytes: [u8; 16]) -> Result<Vec<String>, String> {
    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::sync::Mutex;

    let (tx, rx) = tokio::sync::oneshot::channel::<Vec<String>>();
    let tx = Mutex::new(Some(tx));

    app.run_on_main_thread(move || unsafe {
        let uuid: *mut AnyObject = msg_send![class!(NSUUID), alloc];
        let uuid: *mut AnyObject = msg_send![uuid, initWithUUIDBytes: uuid_bytes.as_ptr()];
        let store: *mut AnyObject =
            msg_send![class!(WKWebsiteDataStore), dataStoreForIdentifier: uuid];
        let _: () = msg_send![uuid, release];
        let _: *mut AnyObject = msg_send![store, retain];
        let types: *mut AnyObject = msg_send![class!(WKWebsiteDataStore), allWebsiteDataTypes];

        let handler = RcBlock::new(move |records: *mut AnyObject| {
            let mut out: Vec<String> = Vec::new();
            if !records.is_null() {
                let count: usize = msg_send![records, count];
                for i in 0..count {
                    let rec: *mut AnyObject = msg_send![records, objectAtIndex: i];
                    let name: *mut AnyObject = msg_send![rec, displayName];
                    let s = ns_string(name);
                    if !s.is_empty() {
                        out.push(s);
                    }
                }
            }

            out.sort();
            out.dedup();

            let _: () = msg_send![store, release];
            if let Ok(mut guard) = tx.lock() {
                if let Some(tx) = guard.take() {
                    let _ = tx.send(out);
                }
            }
        });

        let _: () = msg_send![store, fetchDataRecordsOfTypes: types, completionHandler: &*handler];
    })
    .map_err(|err| format!("run_on_main_thread: {err}"))?;

    rx.await
        .map_err(|_| "site-data list completion dropped".to_string())
}

#[cfg(target_os = "macos")]
async fn delete_site_data_mac(
    app: &AppHandle,
    uuid_bytes: [u8; 16],
    domain: String,
) -> Result<(), String> {
    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::sync::Mutex;

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let tx = Mutex::new(Some(tx));

    app.run_on_main_thread(move || unsafe {
        let uuid: *mut AnyObject = msg_send![class!(NSUUID), alloc];
        let uuid: *mut AnyObject = msg_send![uuid, initWithUUIDBytes: uuid_bytes.as_ptr()];
        let store: *mut AnyObject =
            msg_send![class!(WKWebsiteDataStore), dataStoreForIdentifier: uuid];
        let _: () = msg_send![uuid, release];
        let _: *mut AnyObject = msg_send![store, retain];
        let types: *mut AnyObject = msg_send![class!(WKWebsiteDataStore), allWebsiteDataTypes];

        let tx = std::rc::Rc::new(tx);

        let fetch_handler = {
            let tx = tx.clone();
            RcBlock::new(move |records: *mut AnyObject| {
                let to_remove: *mut AnyObject = msg_send![class!(NSMutableArray), array];
                if !records.is_null() {
                    let count: usize = msg_send![records, count];
                    for i in 0..count {
                        let rec: *mut AnyObject = msg_send![records, objectAtIndex: i];
                        let name: *mut AnyObject = msg_send![rec, displayName];

                        if ns_string(name) == domain {
                            let _: () = msg_send![to_remove, addObject: rec];
                        }
                    }
                }

                let remove_handler = {
                    let tx = tx.clone();
                    RcBlock::new(move || {
                        let _: () = msg_send![store, release];
                        if let Ok(mut guard) = tx.lock() {
                            if let Some(tx) = guard.take() {
                                let _ = tx.send(());
                            }
                        }
                    })
                };

                let rm_types: *mut AnyObject =
                    msg_send![class!(WKWebsiteDataStore), allWebsiteDataTypes];
                let _: () = msg_send![
                    store,
                    removeDataOfTypes: rm_types,
                    forDataRecords: to_remove,
                    completionHandler: &*remove_handler,
                ];
            })
        };

        let _: () =
            msg_send![store, fetchDataRecordsOfTypes: types, completionHandler: &*fetch_handler];
    })
    .map_err(|err| format!("run_on_main_thread: {err}"))?;

    rx.await
        .map_err(|_| "site-data delete completion dropped".to_string())
}

// ---------------------------------------------------------------------------
// Session-cookie persistence (stay-logged-in across restarts)
// ---------------------------------------------------------------------------

/// Absolute lifetime cap for a persisted session: a restored login auto-expires
/// this many days after it was *first* persisted (ongoing snapshots don't reset
/// it), forcing periodic re-auth so a stolen snapshot is only useful for a
/// bounded window. Stale snapshots are also purged from disk at launch.
pub const SESSION_COOKIE_TTL_DAYS: i64 = 14;

/// Whether the user has opted to persist logins across restarts.
#[cfg(target_os = "macos")]
async fn persistence_enabled(app: &AppHandle) -> bool {
    use tauri::Manager;
    app.state::<AppState>()
        .browser
        .lock()
        .await
        .settings
        .persist_sessions
}

/// Drop every persisted session older than the TTL (and, with `all`, every one)
/// from storage; launch hygiene and the on-disable wipe.
pub async fn purge_persisted_sessions(app: &AppHandle, all: bool) {
    use tauri::Manager;
    let storage = app.state::<AppState>().storage.clone();
    let max_age = if all { 0 } else { SESSION_COOKIE_TTL_DAYS };
    let _ = tokio::task::spawn_blocking(move || storage.purge_stale_session_cookies(max_age)).await;
}

/// The persistent store of the workspace's container; none for a private
/// one, whose data lives in memory.
#[cfg(target_os = "macos")]
async fn store_of(app: &AppHandle, workspace_id: WorkspaceId) -> WisResult<Option<[u8; 16]>> {
    use tauri::Manager;
    let state = app.state::<AppState>();
    let browser = state.browser.lock().await;
    Ok(stored_jar(browser.container_of(workspace_id)?))
}

/// The identity of a container's stored jar; a private container has none.
#[cfg(any(target_os = "macos", test))]
fn stored_jar(container: &wis_core::Container) -> Option<[u8; 16]> {
    (!container.is_private()).then(|| crate::data::site_store::store_identity(container.id))
}

/// On-disk sealed form: the AEAD nonce + ciphertext (each a byte array in JSON).
#[cfg(target_os = "macos")]
#[derive(Serialize, Deserialize)]
struct SealedCookies {
    n: Vec<u8>,
    c: Vec<u8>,
}

/// The Keychain-held key that encrypts session cookies, loaded once and cached
/// for the process. `None` if the Keychain is unavailable.
#[cfg(target_os = "macos")]
fn session_cookie_key() -> Option<wis_secrets::MasterKey> {
    use std::sync::OnceLock;
    static KEY: OnceLock<wis_secrets::MasterKey> = OnceLock::new();
    if let Some(k) = KEY.get() {
        return Some(k.clone());
    }

    match wis_secrets::session_key_load_or_create() {
        Ok(k) => {
            let _ = KEY.set(k.clone());
            Some(k)
        }
        Err(err) => {
            log::warn!("session-cookie key unavailable; not persisting cookies: {err}");
            None
        }
    }
}

/// Encrypt the cookie list to the on-disk sealed JSON, or `None` on failure.
#[cfg(target_os = "macos")]
fn seal_cookies(records: &[SessionCookie]) -> Option<String> {
    let key = session_cookie_key()?;
    let plaintext = serde_json::to_vec(records).ok()?;
    let blob = wis_secrets::encrypt(&key, &plaintext).ok()?;
    serde_json::to_string(&SealedCookies {
        n: blob.nonce,
        c: blob.ciphertext,
    })
    .ok()
}

/// Decrypt a sealed snapshot back into the cookie list, or `None` on failure.
#[cfg(target_os = "macos")]
fn open_cookies(sealed: &str) -> Option<Vec<SessionCookie>> {
    let key = session_cookie_key()?;
    let SealedCookies { n, c } = serde_json::from_str(sealed).ok()?;
    let blob = wis_secrets::EncryptedBlob {
        ciphertext: c,
        nonce: n,
    };
    let plaintext = wis_secrets::decrypt(&key, &blob).ok()?;
    serde_json::from_slice(&plaintext).ok()
}

/// Make an autoreleased `NSString*` from a Rust string.
#[cfg(target_os = "macos")]
unsafe fn ns_string_new(s: &str) -> *mut objc2::runtime::AnyObject {
    use objc2::{class, msg_send};
    let Ok(c) = std::ffi::CString::new(s) else {
        return std::ptr::null_mut();
    };

    msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()]
}

#[cfg(target_os = "macos")]
async fn snapshot_session_cookies_mac(
    app: &AppHandle,
    uuid_bytes: [u8; 16],
) -> Result<Vec<SessionCookie>, String> {
    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::sync::Mutex;

    let (tx, rx) = tokio::sync::oneshot::channel::<Vec<SessionCookie>>();
    let tx = Mutex::new(Some(tx));

    app.run_on_main_thread(move || unsafe {
        let uuid: *mut AnyObject = msg_send![class!(NSUUID), alloc];
        let uuid: *mut AnyObject = msg_send![uuid, initWithUUIDBytes: uuid_bytes.as_ptr()];
        let store: *mut AnyObject =
            msg_send![class!(WKWebsiteDataStore), dataStoreForIdentifier: uuid];
        let _: () = msg_send![uuid, release];
        let _: *mut AnyObject = msg_send![store, retain];
        let cookie_store: *mut AnyObject = msg_send![store, httpCookieStore];

        let handler = RcBlock::new(move |cookies: *mut AnyObject| {
            let mut out: Vec<SessionCookie> = Vec::new();
            if !cookies.is_null() {
                let count: usize = msg_send![cookies, count];
                for i in 0..count {
                    let c: *mut AnyObject = msg_send![cookies, objectAtIndex: i];
                    let expires: *mut AnyObject = msg_send![c, expiresDate];
                    if !expires.is_null() {
                        continue;
                    }
                    let name = ns_string(msg_send![c, name]);
                    let value = ns_string(msg_send![c, value]);
                    let domain = ns_string(msg_send![c, domain]);
                    let path = ns_string(msg_send![c, path]);
                    let secure: bool = msg_send![c, isSecure];
                    if name.is_empty() || domain.is_empty() {
                        continue;
                    }

                    out.push(SessionCookie {
                        name,
                        value,
                        domain,
                        path,
                        secure,
                    });
                }
            }

            let _: () = msg_send![store, release];
            if let Ok(mut guard) = tx.lock() {
                if let Some(tx) = guard.take() {
                    let _ = tx.send(out);
                }
            }
        });

        let _: () = msg_send![cookie_store, getAllCookies: &*handler];
    })
    .map_err(|err| format!("run_on_main_thread: {err}"))?;

    rx.await
        .map_err(|_| "session-cookie snapshot completion dropped".to_string())
}

#[cfg(target_os = "macos")]
async fn restore_session_cookies_mac(
    app: &AppHandle,
    uuid_bytes: [u8; 16],
    cookies: Vec<SessionCookie>,
) -> Result<(), String> {
    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::sync::{Arc, Mutex};

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let shared = Arc::new(Mutex::new(Some(tx)));
    let remaining = Arc::new(Mutex::new(cookies.len()));

    app.run_on_main_thread(move || unsafe {
        let uuid: *mut AnyObject = msg_send![class!(NSUUID), alloc];
        let uuid: *mut AnyObject = msg_send![uuid, initWithUUIDBytes: uuid_bytes.as_ptr()];
        let store: *mut AnyObject =
            msg_send![class!(WKWebsiteDataStore), dataStoreForIdentifier: uuid];
        let _: () = msg_send![uuid, release];
        let _: *mut AnyObject = msg_send![store, retain];
        let store_addr = store as usize;
        let cookie_store: *mut AnyObject = msg_send![store, httpCookieStore];

        // Keys equal the documented values of the NSHTTPCookie* property
        // constants, so a plain string-keyed dictionary works with
        // `+cookieWithProperties:`. Expiry is intentionally omitted as it's
        // re-created as a session cookie.
        for ck in &cookies {
            let props: *mut AnyObject = msg_send![class!(NSMutableDictionary), dictionary];
            let set = |k: &str, v: *mut AnyObject| {
                if !v.is_null() {
                    let key = ns_string_new(k);
                    let _: () = msg_send![props, setObject: v, forKey: key];
                }
            };
            set("Name", ns_string_new(&ck.name));
            set("Value", ns_string_new(&ck.value));
            set("Domain", ns_string_new(&ck.domain));
            set(
                "Path",
                ns_string_new(if ck.path.is_empty() { "/" } else { &ck.path }),
            );
            if ck.secure {
                set("Secure", ns_string_new("TRUE"));
            }

            let cookie: *mut AnyObject =
                msg_send![class!(NSHTTPCookie), cookieWithProperties: props];

            let finish = {
                let shared = shared.clone();
                let remaining = remaining.clone();
                move || {
                    let mut left = remaining.lock().expect("cookie counter");
                    *left = left.saturating_sub(1);
                    if *left == 0 {
                        let _: () = msg_send![store_addr as *mut AnyObject, release];
                        if let Ok(mut g) = shared.lock() {
                            if let Some(tx) = g.take() {
                                let _ = tx.send(());
                            }
                        }
                    }
                }
            };

            if cookie.is_null() {
                finish();
                continue;
            }
            let handler = RcBlock::new(finish);
            let _: () = msg_send![cookie_store, setCookie: cookie, completionHandler: &*handler];
        }
    })
    .map_err(|err| format!("run_on_main_thread: {err}"))?;

    rx.await
        .map_err(|_| "session-cookie restore completion dropped".to_string())
}

/// Windows site-data via WebView2. All of a workspace's tabs share one profile;
/// cookies are enumerated through the `ICoreWebView2CookieManager`, and a
/// clear goes through the profile's `ClearBrowsingData` (all time) or
/// `ClearBrowsingDataInTimeRange`, scoped to the asked-for data kinds. Each
/// COM call runs on the UI thread via `with_core_webview2`, bridging its async
/// completion handler back to the awaiting command over a channel.
#[cfg(windows)]
mod imp_win;
pub(crate) mod snapshots;

pub use snapshots::{persist_session_cookies, restore_session_cookies};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_saved_container_has_a_stored_jar() {
        use wis_core::{Container, PrivacyMode};
        let workspace = WorkspaceId::new();
        let saved = Container::own(workspace, "Work", false, PrivacyMode::Balanced);
        assert_eq!(
            stored_jar(&saved),
            Some(crate::data::site_store::store_identity(saved.id))
        );
        let private = Container::own(workspace, "Private", true, PrivacyMode::Balanced);
        assert_eq!(stored_jar(&private), None);
    }

    #[test]
    fn every_kind_defers_to_the_store_s_own_list() {
        let all = [
            SiteDataKind::Cookies,
            SiteDataKind::Cache,
            SiteDataKind::Storage,
        ];
        assert_eq!(website_data_types(&all), None);
        // Order and repeats do not matter.
        let shuffled = [
            SiteDataKind::Storage,
            SiteDataKind::Cookies,
            SiteDataKind::Cookies,
            SiteDataKind::Cache,
        ];
        assert_eq!(website_data_types(&shuffled), None);
    }

    #[test]
    fn a_subset_names_only_its_own_types() {
        let names = website_data_types(&[SiteDataKind::Cookies]).expect("a subset");
        assert_eq!(names, vec!["WKWebsiteDataTypeCookies"]);

        let names =
            website_data_types(&[SiteDataKind::Cache, SiteDataKind::Storage]).expect("a subset");
        assert!(names.contains(&"WKWebsiteDataTypeDiskCache"));
        assert!(names.contains(&"WKWebsiteDataTypeLocalStorage"));
        assert!(names.contains(&"WKWebsiteDataTypeServiceWorkerRegistrations"));
        assert!(!names.contains(&"WKWebsiteDataTypeCookies"));
    }

    #[test]
    fn kinds_deserialize_from_their_snake_case_names() {
        let kinds: Vec<SiteDataKind> =
            serde_json::from_str(r#"["cookies","cache","storage"]"#).expect("known kinds");
        assert_eq!(
            kinds,
            [
                SiteDataKind::Cookies,
                SiteDataKind::Cache,
                SiteDataKind::Storage
            ]
        );
        assert!(serde_json::from_str::<SiteDataKind>(r#""history""#).is_err());
    }
}
