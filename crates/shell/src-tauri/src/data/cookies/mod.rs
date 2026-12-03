//! Cookies & site-data management, per container.
//!
//! A saved container's data lives in its persistent store, keyed by the
//! container's id (see [`crate::data::site_store`]); a private container's in
//! an in-memory store while it has one. On macOS the store is reached with
//! `+[WKWebsiteDataStore dataStoreForIdentifier:]`, so cookies, cache and local
//! storage can be wiped without a live webview (`imp_mac`); Windows goes
//! through a WebView2 profile (`imp_win`).

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use wis_core::{ContainerId, WisError, WisResult};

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
/// cookies and/or other site data in a container's store.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SiteDataEntry {
    pub domain: String,
}

/// Where a container's site data lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Jar {
    /// A saved container's persistent store.
    Saved(ContainerId),
    /// A private container's in-memory store, while it has one.
    Private(ContainerId),
}

fn jar_in(browser: &wis_core::BrowserState, container: ContainerId) -> WisResult<Jar> {
    let container = browser.container(container)?;
    Ok(if container.is_private() {
        Jar::Private(container.id)
    } else {
        Jar::Saved(container.id)
    })
}

async fn jar_of(app: &AppHandle, container: ContainerId) -> WisResult<Jar> {
    use tauri::Manager;
    let state = app.state::<AppState>();
    let browser = state.browser.lock().await;
    jar_in(&browser, container)
}

/// The container's tab labels, sorted, canvas tabs aside: those keep a store
/// of their own.
#[cfg(any(windows, test))]
fn tab_labels(
    registry: &std::collections::HashMap<String, ContainerId>,
    container: ContainerId,
    is_canvas: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut labels: Vec<String> = registry
        .iter()
        .filter(|(label, owner)| {
            **owner == container && label.starts_with("tab-") && !is_canvas(label)
        })
        .map(|(label, _)| label.clone())
        .collect();
    labels.sort();
    labels
}

/// Whether a cookie set for `domain` belongs to `site`, either the site
/// itself or one of its subdomains.
#[cfg(any(target_os = "macos", test))]
fn belongs_to(domain: &str, site: &str) -> bool {
    let domain = domain.trim_start_matches('.').to_ascii_lowercase();
    let site = site.trim_start_matches('.').to_ascii_lowercase();
    !site.is_empty()
        && (domain == site
            || domain
                .strip_suffix(site.as_str())
                .is_some_and(|rest| rest.ends_with('.')))
}

/// `records` without `site`'s cookies.
#[cfg(any(target_os = "macos", test))]
fn without_site(records: Vec<SessionCookie>, site: &str) -> Vec<SessionCookie> {
    records
        .into_iter()
        .filter(|record| !belongs_to(&record.domain, site))
        .collect()
}

/// WebKitGTK has no by-site listing or clearing wired up yet.
#[cfg(not(any(target_os = "macos", windows)))]
const SITE_DATA_UNAVAILABLE: &str = "site data is not available on this platform yet";

/// List the domains that have stored site data (cookies, cache, storage) in a
/// container's store, sorted alphabetically.
#[tauri::command]
pub async fn list_site_data(
    app: AppHandle,
    container_id: ContainerId,
) -> WisResult<Vec<SiteDataEntry>> {
    let jar = jar_of(&app, container_id).await?;

    #[cfg(target_os = "macos")]
    let domains = imp_mac::list(&app, jar).await;

    // WebView2 has no by-domain site-data enumeration like `WKWebsiteDataStore`,
    // so Windows lists the cookie domains; cache/storage are wiped wholesale by
    // `clear_site_data`.
    #[cfg(windows)]
    let domains = imp_win::list(&app, jar).await;

    #[cfg(not(any(target_os = "macos", windows)))]
    let domains: Result<Vec<String>, String> = {
        let _ = (app, jar);
        Err(SITE_DATA_UNAVAILABLE.to_string())
    };

    let domains = domains.map_err(|message| WisError::InvalidInput { message })?;
    Ok(domains
        .into_iter()
        .map(|domain| SiteDataEntry { domain })
        .collect())
}

/// Remove all stored site data (cookies, cache, storage) for a single `domain`
/// in a container's store.
#[tauri::command]
pub async fn delete_site_data(
    app: AppHandle,
    container_id: ContainerId,
    domain: String,
) -> WisResult<()> {
    let jar = jar_of(&app, container_id).await?;

    #[cfg(target_os = "macos")]
    {
        match jar {
            Jar::Saved(id) => {
                let delete = || imp_mac::delete(&app, jar, domain.clone());
                snapshots::deleting_site(&app, id, &domain, delete).await
            }
            Jar::Private(_) => imp_mac::delete(&app, jar, domain).await,
        }
        .map_err(|message| WisError::InvalidInput { message })?;
    }

    #[cfg(windows)]
    {
        imp_win::delete(&app, jar, domain)
            .await
            .map_err(|message| WisError::InvalidInput { message })?;
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (app, jar, domain);
        Err(WisError::InvalidInput {
            message: SITE_DATA_UNAVAILABLE.to_string(),
        })
    }

    #[cfg(any(target_os = "macos", windows))]
    Ok(())
}

/// One separable slice of a container's website data.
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

/// Wipe the given kinds of website data from a container's store.
/// `since_unix` (seconds) keeps records last changed before that instant;
/// `None` wipes all time.
#[tauri::command]
pub async fn clear_site_data(
    app: AppHandle,
    container_id: ContainerId,
    kinds: Vec<SiteDataKind>,
    since_unix: Option<i64>,
) -> WisResult<()> {
    if kinds.is_empty() {
        return Err(WisError::InvalidInput {
            message: "pick at least one kind of site data".to_string(),
        });
    }

    let since = wis_core::clear_since(since_unix, chrono::Utc::now())?;
    let since_unix = since.map(|at| at.timestamp());
    let jar = jar_of(&app, container_id).await?;

    #[cfg(target_os = "macos")]
    {
        let types = website_data_types(&kinds);
        match jar {
            Jar::Saved(id) if kinds.contains(&SiteDataKind::Cookies) => {
                let clear = || imp_mac::clear(&app, jar, types, since_unix);
                snapshots::clearing_cookies(&app, id, since, clear).await
            }
            _ => imp_mac::clear(&app, jar, types, since_unix).await,
        }
        .map_err(|message| WisError::InvalidInput { message })?;
    }

    #[cfg(windows)]
    {
        imp_win::clear(&app, jar, &kinds, since_unix)
            .await
            .map_err(|message| WisError::InvalidInput { message })?;
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (app, jar, since_unix);
        Err(WisError::InvalidInput {
            message: SITE_DATA_UNAVAILABLE.to_string(),
        })
    }

    #[cfg(any(target_os = "macos", windows))]
    Ok(())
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
    match tokio::task::spawn_blocking(move || storage.purge_stale_session_cookies(max_age)).await {
        Ok(Ok(_)) => {}
        Ok(Err(err)) => log::warn!("saved sessions were not purged: {err}"),
        Err(err) => log::warn!("purging saved sessions panicked: {err}"),
    }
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
        Ok(k) => Some(KEY.get_or_init(|| k).clone()),
        Err(err) => {
            log::warn!("session-cookie key unavailable: {err}");
            None
        }
    }
}

/// Encrypt the cookie list to the on-disk sealed JSON, or `None` on failure.
#[cfg(target_os = "macos")]
fn seal_cookies(records: &[SessionCookie]) -> Option<String> {
    seal_with(&session_cookie_key()?, records)
}

#[cfg(target_os = "macos")]
fn seal_with(key: &wis_secrets::MasterKey, records: &[SessionCookie]) -> Option<String> {
    let plaintext = serde_json::to_vec(records).ok()?;
    let blob = wis_secrets::encrypt(key, &plaintext).ok()?;
    serde_json::to_string(&SealedCookies {
        n: blob.nonce,
        c: blob.ciphertext,
    })
    .ok()
}

/// A saved snapshot, opened.
#[cfg(target_os = "macos")]
enum Opened {
    Cookies(Vec<SessionCookie>),
    Unreadable,
    NoKey,
}

#[cfg(target_os = "macos")]
fn open_cookies(sealed: &str) -> Opened {
    open_with(session_cookie_key().as_ref(), sealed)
}

#[cfg(target_os = "macos")]
fn open_with(key: Option<&wis_secrets::MasterKey>, sealed: &str) -> Opened {
    let Some(key) = key else {
        return Opened::NoKey;
    };
    let opened = || {
        let SealedCookies { n, c } = serde_json::from_str(sealed).ok()?;
        let blob = wis_secrets::EncryptedBlob {
            ciphertext: c,
            nonce: n,
        };
        let plaintext = wis_secrets::decrypt(key, &blob).ok()?;
        serde_json::from_slice(&plaintext).ok()
    };
    opened().map_or(Opened::Unreadable, Opened::Cookies)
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

    let (tx, rx) = tokio::sync::oneshot::channel::<Option<Vec<SessionCookie>>>();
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
            if cookies.is_null() {
                let _: () = msg_send![store, release];
                if let Ok(mut guard) = tx.lock() {
                    if let Some(tx) = guard.take() {
                        let _ = tx.send(None);
                    }
                }
                return;
            }

            {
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
                    let _ = tx.send(Some(out));
                }
            }
        });

        let _: () = msg_send![cookie_store, getAllCookies: &*handler];
    })
    .map_err(|err| format!("run_on_main_thread: {err}"))?;

    rx.await
        .map_err(|_| "session-cookie snapshot completion dropped".to_string())?
        .ok_or_else(|| "WebKit gave no cookie list".to_string())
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

#[cfg(target_os = "macos")]
mod imp_mac;
/// Windows site-data via WebView2. All of a container's tabs share one profile;
/// cookies are enumerated through the `ICoreWebView2CookieManager`, and a
/// clear goes through the profile's `ClearBrowsingData` (all time) or
/// `ClearBrowsingDataInTimeRange`, scoped to the asked-for data kinds. Each
/// COM call runs on the UI thread via `with_core_webview2`, bridging its async
/// completion handler back to the awaiting command over a channel.
#[cfg(windows)]
mod imp_win;
pub(crate) mod snapshots;

pub use snapshots::{persist_session_cookies, purge_all_sessions, restore_session_cookies};

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn saved_cookies_open_only_under_their_key_and_wait_for_a_missing_one() {
        let key = wis_secrets::generate_master_key();
        let cookie = SessionCookie {
            name: "sid".into(),
            value: "1".into(),
            domain: "example.com".into(),
            path: "/".into(),
            secure: true,
        };
        let sealed = seal_with(&key, &[cookie]).expect("sealed");

        assert!(matches!(
            open_with(Some(&key), &sealed),
            Opened::Cookies(cookies) if cookies.len() == 1 && cookies[0].name == "sid"
        ));
        let other = wis_secrets::generate_master_key();
        assert!(matches!(
            open_with(Some(&other), &sealed),
            Opened::Unreadable
        ));
        assert!(matches!(
            open_with(Some(&key), "not sealed"),
            Opened::Unreadable
        ));
        assert!(matches!(open_with(None, &sealed), Opened::NoKey));
    }

    #[test]
    fn a_saved_container_keeps_its_data_on_disk_and_a_private_one_in_memory() {
        use wis_core::AccentColor;
        let (state, private) = wis_core::BrowserState::new_with_defaults()
            .with_new_private_workspace("Research".into(), AccentColor::Mint);

        assert_eq!(
            jar_in(&state, wis_core::GLOBAL_CONTAINER_ID).expect("Global"),
            Jar::Saved(wis_core::GLOBAL_CONTAINER_ID)
        );
        assert_eq!(
            jar_in(&state, private.container_id).expect("private"),
            Jar::Private(private.container_id)
        );
    }

    #[test]
    fn an_unknown_container_is_refused() {
        let state = wis_core::BrowserState::new_with_defaults();
        assert!(matches!(
            jar_in(&state, wis_core::ContainerId::new()),
            Err(WisError::ContainerNotFound { .. })
        ));
    }

    #[test]
    fn only_the_container_s_web_tabs_reach_its_profile() {
        let mine = ContainerId::new();
        let registry = std::collections::HashMap::from([
            ("tab-b".to_string(), mine),
            ("tab-a".to_string(), mine),
            ("tab-canvas".to_string(), mine),
            ("peek-page".to_string(), mine),
            ("tab-other".to_string(), ContainerId::new()),
        ]);

        assert_eq!(
            tab_labels(&registry, mine, |label| label == "tab-canvas"),
            ["tab-a", "tab-b"]
        );
    }

    #[test]
    fn deleting_a_site_takes_its_subdomains_cookies_and_no_one_else_s() {
        let cookie = |domain: &str| SessionCookie {
            name: "sid".into(),
            value: "v".into(),
            domain: domain.into(),
            path: "/".into(),
            secure: true,
        };
        let records = vec![
            cookie("example.com"),
            cookie(".accounts.Example.com"),
            cookie("notexample.com"),
            cookie("example.com.evil.net"),
            cookie("other.org"),
        ];

        let kept: Vec<String> = without_site(records.clone(), "example.com")
            .into_iter()
            .map(|c| c.domain)
            .collect();
        assert_eq!(
            kept,
            ["notexample.com", "example.com.evil.net", "other.org"]
        );
        assert_eq!(
            without_site(records, "").len(),
            5,
            "an empty site takes nothing"
        );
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
