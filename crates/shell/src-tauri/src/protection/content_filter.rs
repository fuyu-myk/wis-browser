//! Engine-level content filtering via `WKContentRuleList` (macOS).
//!
//! WebKit applies these rules to requests it makes as the legitimate TLS
//! endpoint, so filtering happens at the URL layer with TLS, HSTS, and
//! certificate pinning intact. The rule JSON is generated from the same
//! filter lists the proxy uses (see `wis_network::content_filter`).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use wis_core::PrivacyMode;
use wis_network::content_filter::{capped_list_blocking_json, MAX_WEBKIT_RULES};

/// A rule list: a stable identifier (so the WebKit store caches across
/// launches) and what it compiles from. The JSON is made only when the store
/// has no compiled copy.
#[derive(Clone)]
pub struct RuleSpec {
    pub identifier: String,
    source: Arc<RuleSource>,
}

enum RuleSource {
    /// The tracker lists as one list, and whether they fit in WebKit's cap.
    Trackers {
        texts: Vec<Arc<str>>,
        fits: bool,
    },
    /// A filter list compiled on its own.
    List(Arc<str>),
    Json(String),
}

impl RuleSpec {
    /// The content-blocker JSON and how many rules it holds.
    pub fn json(&self) -> Option<(String, usize)> {
        let made = match &*self.source {
            RuleSource::Json(json) => return Some((json.clone(), rule_count(json))),
            RuleSource::Trackers { texts, .. } => {
                let texts: Vec<&str> = texts.iter().map(|text| &**text).collect();
                capped_list_blocking_json(&texts, MAX_WEBKIT_RULES)
            }
            RuleSource::List(text) => {
                wis_network::content_filter::list_blocking_json(&[text]).map(|json| {
                    let count = rule_count(&json);
                    Some((json, count))
                })
            }
        };
        match made {
            Ok(made) => made,
            Err(err) => {
                log::warn!(
                    "content filter: rules for '{}' failed: {err}",
                    self.identifier
                );
                None
            }
        }
    }

    /// Whether this is the whole tracker list.
    pub fn readies_page_aware(&self) -> bool {
        matches!(*self.source, RuleSource::Trackers { fits: true, .. })
    }
}

fn rule_count(json: &str) -> usize {
    json.matches("\"trigger\"").count()
}

/// At most the rules the lists convert to: each network rule makes one, or
/// two when it also matches documents, plus the first-party document pass
/// each list gains.
fn estimated_rules(texts: &[Arc<str>]) -> usize {
    texts
        .iter()
        .map(|text| {
            1 + text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with(['!', '[']))
                .map(|line| if matches_documents(line) { 2 } else { 1 })
                .sum::<usize>()
        })
        .sum()
}

fn matches_documents(rule: &str) -> bool {
    rule.rsplit_once('$').is_some_and(|(_, options)| {
        options
            .split(',')
            .any(|option| matches!(option.trim(), "doc" | "document" | "all"))
    })
}

/// The rule lists each privacy mode attaches, none with Permissive privacy.
pub type RuleSpecs = HashMap<PrivacyMode, Vec<RuleSpec>>;

/// Strict's script block, then the tracker lists as one list, then the
/// notice list's network rules. Each compiles apart. Identifiers hash the
/// input, so a refreshed list gets a new one and WebKit recompiles, while
/// the same lists keep their compiled copy.
pub fn build_rule_specs_from(tracker_texts: &[Arc<str>], notice_rules: Option<&str>) -> RuleSpecs {
    let texts: Vec<&str> = tracker_texts.iter().map(|text| &**text).collect();
    let trackers = RuleSpec {
        identifier: identifier_for("trackers", &texts),
        source: Arc::new(RuleSource::Trackers {
            texts: tracker_texts.to_vec(),
            fits: estimated_rules(tracker_texts) <= MAX_WEBKIT_RULES,
        }),
    };
    let notices = notice_rules.map(|rules| RuleSpec {
        identifier: identifier_for("notices", &[rules]),
        source: Arc::new(RuleSource::List(Arc::from(rules))),
    });
    let strict = match wis_network::content_filter::strict_rules_json() {
        Ok(json) => Some(RuleSpec {
            identifier: identifier_for("strict", &[&json]),
            source: Arc::new(RuleSource::Json(json)),
        }),
        Err(err) => {
            log::warn!("content filter: Strict's script rules failed: {err}");
            None
        }
    };
    let balanced: Vec<RuleSpec> = std::iter::once(trackers).chain(notices).collect();
    let strict = strict.into_iter().chain(balanced.iter().cloned()).collect();
    HashMap::from([
        (PrivacyMode::Strict, strict),
        (PrivacyMode::Balanced, balanced),
        (PrivacyMode::Permissive, Vec::new()),
    ])
}

/// The list that keeps a Tor or SOCKS workspace's pages off this machine.
pub fn local_spec() -> &'static RuleSpec {
    static SPEC: std::sync::LazyLock<RuleSpec> = std::sync::LazyLock::new(|| {
        let json = wis_network::content_filter::local_blocking_json();
        RuleSpec {
            identifier: identifier_for("local", &[&json]),
            source: Arc::new(RuleSource::Json(json)),
        }
    });
    &SPEC
}

pub const RULE_LIST_PREFIX: &str = "wis-cb-";
/// The local list's identifiers, which [`identifier_for`] gives.
pub const LOCAL_LIST_PREFIX: &str = "wis-cb-local-";

/// Bump when the conversion to WebKit rules changes, so lists compiled by the
/// old conversion are replaced.
const RULES_VERSION: u32 = 3;

/// Hashes the input rather than the JSON: the converter emits each rule's
/// resource types in hash order, so the same list never converts to the same
/// text twice.
fn identifier_for(slug: &str, filter_texts: &[&str]) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    RULES_VERSION.hash(&mut hasher);
    filter_texts.hash(&mut hasher);
    format!("{RULE_LIST_PREFIX}{slug}-{:016x}", hasher.finish())
}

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
/// compile (a full parse of a 110k-rule list, seconds of CPU) runs only on a
/// miss: in practice once per filter-list version, instead of on every tab
/// creation and every launch. The identifier hashes the input lists (see
/// [`build_rule_specs_from`]), so a refreshed list misses naturally.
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
            resolve(app, spec, move |list| {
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
                resolve(app.clone(), spec, move |list| {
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
///
/// # Safety
/// Main thread.
#[cfg(target_os = "macos")]
unsafe fn resolve<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    spec: RuleSpec,
    then: impl FnOnce(*mut objc2::runtime::AnyObject) + 'static,
) {
    use std::cell::Cell;
    use std::ffi::CString;
    use std::rc::Rc;

    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    let then = Rc::new(Cell::new(Some(then)));
    let finish = move |list: *mut AnyObject| {
        if let Some(then) = then.take() {
            then(list);
        }
    };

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
            mark_attached(&app, &spec);
            finish(list);
            log::info!("content filter: attached '{identifier}' from compiled cache");
            return;
        }

        // Cache miss: one compile per list, however many tabs ask for it.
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

        mark_attached(&app, &spec);
        settle(identifier, list);
        log::info!("content filter: compiled + attached '{identifier}' ({rule_count} rules)");
    });

    let _: () = msg_send![
        store,
        compileContentRuleListForIdentifier: ns_id,
        encodedContentRuleList: ns_json,
        completionHandler: &*compile_handler,
    ];
}

/// The whole tracker list reached a tab, so the proxy can leave WebKit the
/// hosts its exceptions name. Under the rules' lock, so a rebuild clearing the
/// flag cannot fall between the check and the store.
#[cfg(target_os = "macos")]
fn mark_attached<R: tauri::Runtime>(app: &tauri::AppHandle<R>, spec: &RuleSpec) {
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
    app.try_state::<crate::state::AppState>()
        .is_none_or(|state| state.wis_rule_list_ids().iter().any(|id| id == identifier))
}

/// Remove compiled rule lists left behind by previous filter-list versions.
/// Every Wis identifier is `wis-cb-<list>-<hash>`; anything with the prefix
/// that isn't in `keep` is stale (the hash changed with a list refresh) and
/// would otherwise accumulate on disk forever. Call once at startup.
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

    /// Rules with several resource types, which the converter emits in hash
    /// order.
    fn list() -> String {
        (0..50)
            .map(|n| format!("/beacon{n}?$script,image,font,stylesheet,media\n"))
            .collect()
    }

    fn texts(lists: &[&str]) -> Vec<Arc<str>> {
        lists.iter().map(|list| Arc::from(*list)).collect()
    }

    fn tracker_id(specs: &RuleSpecs, mode: PrivacyMode) -> Option<String> {
        specs[&mode].first().map(|spec| spec.identifier.clone())
    }

    fn json(spec: &RuleSpec) -> String {
        spec.json().expect("rules").0
    }

    #[test]
    fn the_same_lists_get_the_same_identifier_every_launch() {
        let trackers = list();
        let first = build_rule_specs_from(&texts(&[&trackers]), None);
        let second = build_rule_specs_from(&texts(&[&trackers]), None);
        assert_eq!(
            tracker_id(&first, PrivacyMode::Strict),
            tracker_id(&second, PrivacyMode::Strict)
        );
        assert_eq!(
            tracker_id(&first, PrivacyMode::Balanced),
            tracker_id(&second, PrivacyMode::Balanced)
        );
        assert_eq!(
            first[&PrivacyMode::Strict][1].identifier,
            first[&PrivacyMode::Balanced][0].identifier,
            "one tracker list for every mode"
        );
        assert!(first[&PrivacyMode::Strict][0]
            .identifier
            .starts_with("wis-cb-strict-"));
        assert_ne!(
            tracker_id(&first, PrivacyMode::Balanced),
            tracker_id(
                &build_rule_specs_from(&texts(&["||other.test^\n"]), None),
                PrivacyMode::Balanced
            )
        );
    }

    /// One list, so each list's exceptions lift the blocks of the others,
    /// as they do in the proxy's engine.
    #[test]
    fn every_tracker_list_joins_one_webkit_list() {
        let trackers = list();
        let alone = build_rule_specs_from(&texts(&[&trackers]), None);
        let joined = build_rule_specs_from(&texts(&[&trackers, "||ads.test^\n"]), None);
        let balanced = &joined[&PrivacyMode::Balanced];
        assert_eq!(balanced.len(), 1);
        let rules = json(&balanced[0]);
        assert!(rules.contains("beacon0") && rules.contains("ads\\\\.test"));
        assert_ne!(
            tracker_id(&alone, PrivacyMode::Balanced),
            tracker_id(&joined, PrivacyMode::Balanced)
        );
    }

    /// WebKit applies a list's exceptions only within that list, so the
    /// notice list's own cannot lift Strict's script block or EasyPrivacy's.
    #[test]
    fn a_notice_list_compiles_on_its_own_beside_the_tracker_list() {
        let trackers = list();
        let alone = build_rule_specs_from(&texts(&[&trackers]), None);
        let joined = build_rule_specs_from(
            &texts(&[&trackers]),
            Some("||consent.test^\n@@||cdn.test/consent.js\n"),
        );

        for mode in [PrivacyMode::Strict, PrivacyMode::Balanced] {
            let specs = &joined[&mode];
            let notices = specs.last().expect("notice list");
            assert_eq!(specs.len(), alone[&mode].len() + 1);
            assert!(specs[..specs.len() - 1]
                .iter()
                .all(|spec| !json(spec).contains("consent")));
            assert!(json(notices).contains("consent"));
            assert!(notices.identifier.starts_with("wis-cb-notices-"));
        }
        assert!(joined[&PrivacyMode::Permissive].is_empty());
    }

    /// WebKit applies a list's exceptions only within it, so no filter list's
    /// exception can lift Strict's script block.
    #[test]
    fn strict_s_script_block_compiles_apart_from_the_filter_lists() {
        let trackers = list();
        let specs = build_rule_specs_from(
            &texts(&[&trackers, "@@||lib.wisprobe.test/a.js$script\n"]),
            None,
        );
        let strict = &specs[&PrivacyMode::Strict];
        assert_eq!(strict.len(), 2);
        assert!(json(&strict[0]).contains("third-party"));
        assert!(!json(&strict[0]).contains("wisprobe"));
        assert!(json(&strict[1]).contains("wisprobe"));
        assert!(!json(&strict[1]).contains("third-party"));
        assert_eq!(specs[&PrivacyMode::Balanced].len(), 1);
    }

    #[test]
    fn only_a_tracker_list_that_fits_lets_the_proxy_defer() {
        let trackers = list();
        let specs = build_rule_specs_from(&texts(&[&trackers]), Some("||consent.test^\n"));
        let balanced = &specs[&PrivacyMode::Balanced];
        assert!(balanced[0].readies_page_aware());
        assert!(!balanced[1].readies_page_aware(), "the notice list");
        assert!(
            !specs[&PrivacyMode::Strict][0].readies_page_aware(),
            "Strict's own list"
        );

        let huge: String = (0..MAX_WEBKIT_RULES)
            .map(|n| format!("||h{n}.test^\n"))
            .collect();
        let over = build_rule_specs_from(&texts(&[&huge]), None);
        assert!(!over[&PrivacyMode::Balanced][0].readies_page_aware());
    }

    #[test]
    fn a_rule_that_also_matches_documents_counts_twice() {
        let lists = texts(&["||a.test^\n||b.test^$all\n! comment\n||c.test^$script,document\n"]);
        assert_eq!(estimated_rules(&lists), 1 + 1 + 2 + 2);
    }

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
    fn the_local_list_carries_its_rules() {
        let (rules, count) = local_spec().json().expect("rules");
        assert!(rules.contains("localhost"));
        assert_eq!(count, 8);
    }
}
