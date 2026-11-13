//! macOS site data: a saved container's persistent `WKWebsiteDataStore`, or a
//! private container's in-memory one while it has one.
//!
//! The WebKit data-store APIs are asynchronous and main-thread only, so each
//! call hops onto the main thread and bridges its completion block back to
//! the awaiting command through a oneshot channel.

use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

use block2::RcBlock;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use tauri::AppHandle;
use tokio::sync::oneshot;

use super::{ns_string, ns_string_new, Jar};

type Reply<T> = Mutex<Option<oneshot::Sender<T>>>;

/// How long a store call may take.
const WAIT: Duration = Duration::from_secs(30);

fn unreachable_store(err: tauri::Error) -> String {
    log::warn!("site data: the main thread is unavailable: {err}");
    "the site data could not be reached".to_string()
}

async fn answer<T>(rx: oneshot::Receiver<T>, what: &str) -> Result<T, String> {
    match tokio::time::timeout(WAIT, rx).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(_)) => Err(format!("site-data {what} completion dropped")),
        Err(_) => Err(format!("site-data {what} timed out")),
    }
}

fn reply<T>(tx: &Reply<T>, value: T) {
    if let Some(tx) = tx.lock().ok().and_then(|mut guard| guard.take()) {
        let _ = tx.send(value);
    }
}

/// The store holding `jar`'s data, retained for the caller to release in its
/// completion; null for a private container that has none yet.
///
/// # Safety
///
/// Main thread only. The caller releases a non-null result exactly once.
unsafe fn retained_store(jar: Jar) -> *mut AnyObject {
    match jar {
        Jar::Saved(id) => {
            let bytes = crate::data::site_store::store_identity(id);
            let uuid: *mut AnyObject = msg_send![class!(NSUUID), alloc];
            let uuid: *mut AnyObject = msg_send![uuid, initWithUUIDBytes: bytes.as_ptr()];
            let store: *mut AnyObject =
                msg_send![class!(WKWebsiteDataStore), dataStoreForIdentifier: uuid];
            let _: () = msg_send![uuid, release];
            let _: *mut AnyObject = msg_send![store, retain];
            store
        }
        Jar::Private(id) => {
            let mtm = objc2_06::MainThreadMarker::new().expect("site data runs on the main thread");
            crate::protection::private_store::existing(id, mtm)
                .map_or(std::ptr::null_mut(), |store| {
                    objc2_06::rc::Retained::into_raw(store).cast()
                })
        }
    }
}

/// The display names (domains) of the records in `jar`'s store, sorted.
pub(super) async fn list(app: &AppHandle, jar: Jar) -> Result<Vec<String>, String> {
    let (tx, rx) = oneshot::channel::<Vec<String>>();
    let tx: Reply<Vec<String>> = Mutex::new(Some(tx));

    // SAFETY: on the main thread; each send keeps the selector's documented
    // types, and the store is released once, in the last completion.
    app.run_on_main_thread(move || unsafe {
        let store = retained_store(jar);
        if store.is_null() {
            reply(&tx, Vec::new());
            return;
        }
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
            reply(&tx, out);
        });

        let _: () = msg_send![store, fetchDataRecordsOfTypes: types, completionHandler: &*handler];
    })
    .map_err(unreachable_store)?;

    answer(rx, "list").await
}

/// Removes every kind of data the records named `domain` hold.
pub(super) async fn delete(app: &AppHandle, jar: Jar, domain: String) -> Result<(), String> {
    let (tx, rx) = oneshot::channel::<()>();
    let tx: Reply<()> = Mutex::new(Some(tx));

    // SAFETY: on the main thread; each send keeps the selector's documented
    // types, and the store is released once, in the last completion.
    app.run_on_main_thread(move || unsafe {
        let tx = Rc::new(tx);
        let store = retained_store(jar);
        if store.is_null() {
            reply(&tx, ());
            return;
        }
        let types: *mut AnyObject = msg_send![class!(WKWebsiteDataStore), allWebsiteDataTypes];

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
                        reply(&tx, ());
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
    .map_err(unreachable_store)?;

    answer(rx, "delete").await
}

/// Removes `types` (every type when `None`) changed since `since_unix`
/// (all time when `None`) from `jar`'s store.
pub(super) async fn clear(
    app: &AppHandle,
    jar: Jar,
    types: Option<Vec<&'static str>>,
    since_unix: Option<i64>,
) -> Result<(), String> {
    let (tx, rx) = oneshot::channel::<()>();
    let tx: Reply<()> = Mutex::new(Some(tx));

    // SAFETY: on the main thread; each send keeps the selector's documented
    // types, and the store is released once, in the last completion.
    app.run_on_main_thread(move || unsafe {
        let store = retained_store(jar);
        if store.is_null() {
            reply(&tx, ());
            return;
        }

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
        let handler = RcBlock::new(move || {
            let _: () = msg_send![store, release];
            reply(&tx, ());
        });

        let _: () = msg_send![
            store,
            removeDataOfTypes: types,
            modifiedSince: since,
            completionHandler: &*handler,
        ];
    })
    .map_err(unreachable_store)?;

    answer(rx, "clear").await
}
