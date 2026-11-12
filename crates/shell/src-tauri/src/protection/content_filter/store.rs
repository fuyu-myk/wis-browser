//! The WebKit side: compiled lists looked up or compiled in the store, and
//! attached to webviews.

use std::collections::HashMap;

use super::RuleSpec;
#[cfg(target_os = "macos")]
use super::RULE_LIST_PREFIX;

/// Callers waiting on one compile per identifier.
struct Waiters<F> {
    waiting: HashMap<String, Vec<F>>,
}

impl<F> Default for Waiters<F> {
    fn default() -> Self {
        Self {
            waiting: HashMap::new(),
        }
    }
}

impl<F> Waiters<F> {
    /// Whether this caller starts the compile; later ones wait for it.
    fn join(&mut self, identifier: &str, then: F) -> bool {
        match self.waiting.get_mut(identifier) {
            Some(waiting) => {
                waiting.push(then);
                false
            }
            None => {
                self.waiting.insert(identifier.to_owned(), vec![then]);
                true
            }
        }
    }

    fn settle(&mut self, identifier: &str) -> Vec<F> {
        self.waiting.remove(identifier).unwrap_or_default()
    }
}

/// Attach `spec` to the webview's user-content controller.
///
/// The `WKContentRuleListStore` persists compiled lists by identifier, so the
/// store is asked to **look the identifier up first** and the expensive
/// compile (a full parse of a 110k-rule list) runs only on a miss. In
/// practice, this occurs once per filter-list version, instead of on every
/// tab creation and every launch. The identifier hashes the input lists (see
/// [`super::build_rule_specs_from`]), so a refreshed list misses naturally.
#[cfg(target_os = "macos")]
pub fn attach_rule_list<R: tauri::Runtime>(
    webview: &tauri::webview::Webview<R>,
    spec: &RuleSpec,
) -> Result<(), String> {
    use objc2::rc::Id;
    use objc2::runtime::AnyObject;
    use tauri::Manager;

    let app = webview.app_handle().clone();
    let spec = spec.clone();
    webview
        // SAFETY: `with_webview` runs on the main thread with the live
        // WKWebView; it stays retained until the list is added.
        .with_webview(move |w| unsafe {
            let Some(wkwebview) = Id::retain(w.inner() as *mut AnyObject) else {
                log::warn!("content filter: WKWebView pointer was null");
                return;
            };
            resolve(app, spec, true, move |list| {
                if !list.is_null() {
                    swap_in(&wkwebview, false, &[list]);
                }
            });
        })
        .map_err(|err| format!("with_webview failed: {err}"))
}

/// Replaces Wis's lists on the webview in one step once every spec has
/// resolved, so a page is never left between lists. Extensions' rule lists
/// stay attached.
#[cfg(target_os = "macos")]
pub fn replace_rule_lists<R: tauri::Runtime>(
    webview: &tauri::webview::Webview<R>,
    specs: &[RuleSpec],
) -> Result<(), String> {
    use std::cell::RefCell;
    use std::rc::Rc;

    use objc2::rc::Id;
    use objc2::runtime::AnyObject;
    use tauri::Manager;

    let app = webview.app_handle().clone();
    let specs = specs.to_vec();
    webview
        // SAFETY: `with_webview` runs on the main thread with the live
        // WKWebView; it stays retained until every list has resolved.
        .with_webview(move |w| unsafe {
            let Some(wkwebview) = Id::retain(w.inner() as *mut AnyObject) else {
                return;
            };
            if specs.is_empty() {
                swap_in(&wkwebview, true, &[]);
                return;
            }

            let left = Rc::new(RefCell::new((specs.len(), Vec::<Id<AnyObject>>::new())));
            for spec in specs {
                let left = left.clone();
                let wkwebview = wkwebview.clone();
                resolve(app.clone(), spec, true, move |list| {
                    let mut left = left.borrow_mut();
                    if let Some(list) = Id::retain(list) {
                        left.1.push(list);
                    }
                    left.0 -= 1;
                    if left.0 == 0 {
                        let lists: Vec<*mut AnyObject> =
                            left.1.iter().map(|l| Id::as_ptr(l).cast_mut()).collect();
                        swap_in(&wkwebview, true, &lists);
                    }
                });
            }
        })
        .map_err(|err| format!("with_webview failed: {err}"))
}

/// Adds `lists` to the webview's user-content controller, after removing
/// every list first when `replace`.
///
/// # Safety
/// Main thread, with `wkwebview` a `WKWebView`.
#[cfg(target_os = "macos")]
unsafe fn swap_in(
    wkwebview: &objc2::runtime::AnyObject,
    replace: bool,
    lists: &[*mut objc2::runtime::AnyObject],
) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    let config: *mut AnyObject = msg_send![wkwebview, configuration];
    let controller: *mut AnyObject = msg_send![config, userContentController];
    if replace {
        let _: () = msg_send![controller, removeAllContentRuleLists];
    }
    for &list in lists {
        let _: () = msg_send![controller, addContentRuleList: list];
    }
}

/// Hands `spec`'s compiled list to `then`, compiling it on a store miss, or a
/// null list when it fails or a later rebuild no longer wants it. The store
/// calls back on the main thread; a miss makes the JSON on a blocking thread.
/// `attaching` when `then` adds the list to a webview.
///
/// # Safety
/// Main thread.
#[cfg(target_os = "macos")]
unsafe fn resolve<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    spec: RuleSpec,
    attaching: bool,
    then: impl FnOnce(*mut objc2::runtime::AnyObject) + 'static,
) {
    use std::cell::Cell;
    use std::ffi::CString;
    use std::rc::Rc;

    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    let then = Rc::new(Cell::new(Some(then)));
    let (marking, marked) = (app.clone(), spec.clone());
    let finish = move |list: *mut AnyObject| {
        if let Some(then) = then.take() {
            then(list);
            if attaching && !list.is_null() {
                mark_attached(&marking, &marked);
            }
        }
    };

    if with_ready(&spec.identifier, &finish) {
        return;
    }

    let store: *mut AnyObject = msg_send![class!(WKContentRuleListStore), defaultStore];
    let Ok(id_c) = CString::new(spec.identifier.as_str()) else {
        log::warn!("content filter: identifier contained NUL");
        finish(std::ptr::null_mut());
        return;
    };
    if store.is_null() {
        log::warn!("content filter: no default WKContentRuleListStore");
        finish(std::ptr::null_mut());
        return;
    }

    let lookup_handler = RcBlock::new(move |list: *mut AnyObject, _error: *mut AnyObject| {
        let identifier = &spec.identifier;
        if !still_wanted(&app, identifier) {
            finish(std::ptr::null_mut());
            return;
        }
        if !list.is_null() {
            keep_ready(identifier, list);
            finish(list);
            log::info!("content filter: '{identifier}' from compiled cache");
            return;
        }

        let first = COMPILING.with(|compiling| {
            compiling
                .borrow_mut()
                .join(identifier, Box::new(finish.clone()) as Waiter)
        });
        if !first {
            return;
        }

        let (spec, app) = (spec.clone(), app.clone());
        tauri::async_runtime::spawn_blocking(move || {
            let unsettled = Unsettled {
                app: app.clone(),
                identifier: Some(spec.identifier.clone()),
            };
            let made = spec.json();
            let on_main = app.clone();
            // SAFETY: `run_on_main_thread` runs the compile on the main thread.
            let compiling = move || unsafe { compile(on_main, spec, made) };
            match app.run_on_main_thread(compiling) {
                Ok(()) => unsettled.handed_on(),
                Err(err) => log::warn!("content filter: compile not dispatched: {err}"),
            }
        });
    });

    let ns_id: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: id_c.as_ptr()];
    let _: () = msg_send![
        store,
        lookUpContentRuleListForIdentifier: ns_id,
        completionHandler: &*lookup_handler,
    ];
}

/// Compiles `made` under `spec`'s identifier and hands the list to every tab
/// waiting for it.
///
/// # Safety
/// Main thread.
#[cfg(target_os = "macos")]
unsafe fn compile<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    spec: RuleSpec,
    made: Option<(String, usize)>,
) {
    use std::ffi::{CStr, CString};
    use std::os::raw::c_char;

    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    let Some((json, rule_count)) = made else {
        settle(&spec.identifier, std::ptr::null_mut());
        return;
    };
    let (Ok(id_c), Ok(json_c)) = (CString::new(spec.identifier.as_str()), CString::new(json))
    else {
        log::warn!("content filter: identifier/JSON contained NUL");
        settle(&spec.identifier, std::ptr::null_mut());
        return;
    };
    let ns_id: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: id_c.as_ptr()];
    let ns_json: *mut AnyObject =
        msg_send![class!(NSString), stringWithUTF8String: json_c.as_ptr()];
    drop(json_c);
    let store: *mut AnyObject = msg_send![class!(WKContentRuleListStore), defaultStore];
    if store.is_null() {
        settle(&spec.identifier, std::ptr::null_mut());
        return;
    }

    let compile_handler = RcBlock::new(move |list: *mut AnyObject, error: *mut AnyObject| {
        let identifier = &spec.identifier;
        if !error.is_null() {
            let desc: *mut AnyObject = msg_send![error, localizedDescription];
            let utf8: *const c_char = msg_send![desc, UTF8String];
            let reason = if utf8.is_null() {
                "<no description>".to_owned()
            } else {
                CStr::from_ptr(utf8).to_string_lossy().into_owned()
            };
            log::error!("content filter: compile failed: {reason}");
            settle(identifier, std::ptr::null_mut());
            return;
        }
        if list.is_null() {
            log::error!("content filter: compile returned nil list with no error");
            settle(identifier, std::ptr::null_mut());
            return;
        }
        if !still_wanted(&app, identifier) {
            settle(identifier, std::ptr::null_mut());
            return;
        }

        keep_ready(identifier, list);
        settle(identifier, list);
        log::info!("content filter: compiled '{identifier}' ({rule_count} rules)");
    });

    let _: () = msg_send![
        store,
        compileContentRuleListForIdentifier: ns_id,
        encodedContentRuleList: ns_json,
        completionHandler: &*compile_handler,
    ];
}

/// A webview took `spec`. Once that is the whole current tracker list, the
/// proxy can leave WebKit the hosts its exceptions name. Under the rules'
/// lock.
#[cfg(target_os = "macos")]
pub fn mark_attached<R: tauri::Runtime>(app: &tauri::AppHandle<R>, spec: &RuleSpec) {
    use tauri::Manager;
    if !spec.readies_page_aware() {
        return;
    }
    let Some(state) = app.try_state::<crate::state::AppState>() else {
        return;
    };
    let rules = state.content_rules.read().expect("content_rules poisoned");
    if rules
        .values()
        .flatten()
        .any(|current| current.identifier == spec.identifier)
    {
        state
            .page_aware_ready
            .store(true, std::sync::atomic::Ordering::Release);
    }
}

/// Hands a list's waiters no list unless its compile was dispatched.
#[cfg(target_os = "macos")]
struct Unsettled<R: tauri::Runtime> {
    app: tauri::AppHandle<R>,
    identifier: Option<String>,
}

#[cfg(target_os = "macos")]
impl<R: tauri::Runtime> Unsettled<R> {
    fn handed_on(mut self) {
        self.identifier = None;
    }
}

#[cfg(target_os = "macos")]
impl<R: tauri::Runtime> Drop for Unsettled<R> {
    fn drop(&mut self) {
        let Some(identifier) = self.identifier.take() else {
            return;
        };
        let settled = move || settle(&identifier, std::ptr::null_mut());
        if let Err(err) = self.app.run_on_main_thread(settled) {
            log::warn!("content filter: waiters not released: {err}");
        }
    }
}

#[cfg(target_os = "macos")]
type Waiter = Box<dyn FnOnce(*mut objc2::runtime::AnyObject)>;

#[cfg(target_os = "macos")]
thread_local! {
    /// Lists compiling on the main thread, with the tabs waiting for each.
    static COMPILING: std::cell::RefCell<Waiters<Waiter>> =
        std::cell::RefCell::new(Waiters::default());
    /// Compiled lists, for webviews to take as they are created.
    static READY: std::cell::RefCell<HashMap<String, objc2::rc::Id<objc2::runtime::AnyObject>>> =
        std::cell::RefCell::new(HashMap::new());
    /// A refresh's lists, compiled before they replace the current ones.
    static AHEAD: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

#[cfg(target_os = "macos")]
fn is_ready(identifier: &str) -> bool {
    READY.with(|ready| ready.borrow().contains_key(identifier))
}

/// Runs `then` with the identifier's compiled list, if one is at hand.
#[cfg(target_os = "macos")]
pub(super) fn with_ready(
    identifier: &str,
    then: impl FnOnce(*mut objc2::runtime::AnyObject),
) -> bool {
    let list = READY.with(|ready| ready.borrow().get(identifier).cloned());
    list.map(|list| then(objc2::rc::Id::as_ptr(&list).cast_mut()))
        .is_some()
}

#[cfg(target_os = "macos")]
fn keep_ready(identifier: &str, list: *mut objc2::runtime::AnyObject) {
    // SAFETY: a `WKContentRuleList` the store just handed over, on the main
    // thread.
    if let Some(list) = unsafe { objc2::rc::Id::retain(list) } {
        READY.with(|ready| ready.borrow_mut().insert(identifier.to_owned(), list));
    }
}

/// Compiles the lists the store lacks, and waits at most `limit`. `ahead`
/// marks a refresh's lists, not yet current.
#[cfg(target_os = "macos")]
pub async fn ready<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    specs: Vec<RuleSpec>,
    ahead: bool,
    limit: std::time::Duration,
) {
    if specs.is_empty() {
        return;
    }
    let (done, readied) = tokio::sync::oneshot::channel();
    let on_main = app.clone();
    // SAFETY: `run_on_main_thread` runs it on the main thread.
    let readying = move || unsafe { ready_on_main(on_main, specs, ahead, done) };
    if let Err(err) = app.run_on_main_thread(readying) {
        log::warn!("content filter: lists not readied: {err}");
        return;
    }
    if tokio::time::timeout(limit, readied).await.is_err() {
        log::info!("content filter: lists still compiling after {limit:?}");
    }
}

/// # Safety
/// Main thread.
#[cfg(target_os = "macos")]
unsafe fn ready_on_main<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    specs: Vec<RuleSpec>,
    ahead: bool,
    done: tokio::sync::oneshot::Sender<()>,
) {
    use std::cell::RefCell;
    use std::rc::Rc;

    let missing: Vec<RuleSpec> = specs
        .into_iter()
        .filter(|spec| !is_ready(&spec.identifier))
        .collect();
    if ahead {
        AHEAD.with(|lists| {
            let ids = missing.iter().map(|spec| spec.identifier.clone());
            lists.borrow_mut().extend(ids);
        });
    }
    if missing.is_empty() {
        let _ = done.send(());
        return;
    }

    let countdown = Rc::new(RefCell::new(Countdown::new(missing.len(), done)));
    for spec in missing {
        let countdown = countdown.clone();
        resolve(app.clone(), spec, false, move |_| {
            countdown.borrow_mut().tick()
        });
    }
}

/// Sends `done` once `left` lists have resolved. Dropped first, it ends the
/// wait too.
#[cfg(any(target_os = "macos", test))]
struct Countdown {
    left: usize,
    done: Option<tokio::sync::oneshot::Sender<()>>,
}

#[cfg(any(target_os = "macos", test))]
impl Countdown {
    fn new(left: usize, done: tokio::sync::oneshot::Sender<()>) -> Self {
        Self {
            left,
            done: Some(done),
        }
    }

    fn tick(&mut self) {
        self.left = self.left.saturating_sub(1);
        if self.left == 0 {
            if let Some(done) = self.done.take() {
                let _ = done.send(());
            }
        }
    }
}

/// After a refresh swaps its lists in, drops the compiled lists no webview
/// will take.
#[cfg(target_os = "macos")]
pub fn forget_unwanted<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::Manager;

    let on_main = app.clone();
    let forgetting = move || {
        let current = on_main
            .try_state::<crate::state::AppState>()
            .map(|state| state.wis_rule_list_ids())
            .unwrap_or_default();
        AHEAD.with(|ahead| ahead.borrow_mut().retain(|id| !current.contains(id)));
        READY.with(|ready| {
            ready
                .borrow_mut()
                .retain(|id, _| current.contains(id) || AHEAD.with(|a| a.borrow().contains(id)))
        });
    };
    if let Err(err) = app.run_on_main_thread(forgetting) {
        log::warn!("content filter: old lists not released: {err}");
    }
}

/// Hands a finished compile to every waiting tab.
#[cfg(target_os = "macos")]
fn settle(identifier: &str, list: *mut objc2::runtime::AnyObject) {
    let waiting = COMPILING.with(|compiling| compiling.borrow_mut().settle(identifier));
    for then in waiting {
        then(list);
    }
}

/// Attaches each list; a failure skips that list only.
pub fn attach_rule_lists<R: tauri::Runtime>(
    webview: &tauri::webview::Webview<R>,
    specs: &[RuleSpec],
) -> Result<(), String> {
    specs
        .iter()
        .map(|spec| attach_rule_list(webview, spec))
        .fold(Ok(()), Result::and)
}

/// A compile can finish after a later rebuild has replaced its list.
#[cfg(target_os = "macos")]
fn still_wanted<R: tauri::Runtime>(app: &tauri::AppHandle<R>, identifier: &str) -> bool {
    use tauri::Manager;
    AHEAD.with(|ahead| ahead.borrow().contains(identifier))
        || app
            .try_state::<crate::state::AppState>()
            .is_none_or(|state| state.wis_rule_list_ids().iter().any(|id| id == identifier))
}

/// Remove compiled rule lists left behind by previous filter-list versions.
/// Every Wis identifier is `wis-cb-<list>-<hash>`. Called once at startup.
#[cfg(target_os = "macos")]
pub fn prune_stale_rule_lists(keep: Vec<String>) {
    use std::ffi::{CStr, CString};
    use std::os::raw::c_char;

    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    unsafe {
        let store: *mut AnyObject = msg_send![class!(WKContentRuleListStore), defaultStore];
        if store.is_null() {
            return;
        }

        let handler = RcBlock::new(move |identifiers: *mut AnyObject| {
            if identifiers.is_null() {
                return;
            }

            let count: usize = msg_send![identifiers, count];
            for i in 0..count {
                let ns_id: *mut AnyObject = msg_send![identifiers, objectAtIndex: i];
                if ns_id.is_null() {
                    continue;
                }
                let utf8: *const c_char = msg_send![ns_id, UTF8String];
                if utf8.is_null() {
                    continue;
                }
                let id = CStr::from_ptr(utf8).to_string_lossy().into_owned();
                if !id.starts_with(RULE_LIST_PREFIX) || keep.contains(&id) {
                    continue;
                }

                let Ok(id_c) = CString::new(id.as_str()) else {
                    continue;
                };
                let ns_remove: *mut AnyObject =
                    msg_send![class!(NSString), stringWithUTF8String: id_c.as_ptr()];
                let store: *mut AnyObject = msg_send![class!(WKContentRuleListStore), defaultStore];
                if store.is_null() {
                    return;
                }

                let done = RcBlock::new(move |_error: *mut AnyObject| {});
                let _: () = msg_send![
                    store,
                    removeContentRuleListForIdentifier: ns_remove,
                    completionHandler: &*done,
                ];
                log::info!("content filter: pruned stale compiled list '{id}'");
            }
        });

        let _: () = msg_send![store, getAvailableContentRuleListIdentifiers: &*handler];
    }
}

#[cfg(not(target_os = "macos"))]
pub fn prune_stale_rule_lists(_keep: Vec<String>) {}

#[cfg(not(target_os = "macos"))]
pub async fn ready<R: tauri::Runtime>(
    _app: &tauri::AppHandle<R>,
    _specs: Vec<RuleSpec>,
    _ahead: bool,
    _limit: std::time::Duration,
) {
}

#[cfg(not(target_os = "macos"))]
pub fn forget_unwanted<R: tauri::Runtime>(_app: &tauri::AppHandle<R>) {}

#[cfg(not(target_os = "macos"))]
pub fn mark_attached<R: tauri::Runtime>(_app: &tauri::AppHandle<R>, _spec: &RuleSpec) {}

#[cfg(not(target_os = "macos"))]
pub fn attach_rule_list<R: tauri::Runtime>(
    _webview: &tauri::webview::Webview<R>,
    _spec: &RuleSpec,
) -> Result<(), String> {
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn replace_rule_lists<R: tauri::Runtime>(
    _webview: &tauri::webview::Webview<R>,
    _specs: &[RuleSpec],
) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_asking_for_one_list_share_its_compile() {
        let mut waiters = Waiters::default();
        assert!(waiters.join("list-a", 1));
        assert!(!waiters.join("list-a", 2), "the second waits for the first");
        assert!(waiters.join("list-b", 3));
        assert_eq!(waiters.settle("list-a"), [1, 2]);
        assert!(waiters.settle("list-a").is_empty());
        assert!(waiters.join("list-a", 4), "a later miss compiles again");
    }

    #[test]
    fn a_wait_ends_when_its_last_list_resolves() {
        use tokio::sync::oneshot::error::TryRecvError;

        let (done, mut readied) = tokio::sync::oneshot::channel();
        let mut countdown = Countdown::new(2, done);
        countdown.tick();
        assert_eq!(readied.try_recv(), Err(TryRecvError::Empty));
        countdown.tick();
        assert_eq!(readied.try_recv(), Ok(()));
    }

    #[test]
    fn a_wait_whose_lists_never_resolve_ends_when_they_are_dropped() {
        use tokio::sync::oneshot::error::TryRecvError;

        let (done, mut readied) = tokio::sync::oneshot::channel();
        drop(Countdown::new(1, done));
        assert_eq!(readied.try_recv(), Err(TryRecvError::Closed));
    }
}
