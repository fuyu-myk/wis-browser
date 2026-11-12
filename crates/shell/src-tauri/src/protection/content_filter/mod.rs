//! Engine-level content filtering via `WKContentRuleList` (macOS).
//!
//! WebKit applies these rules to requests it makes as the legitimate TLS
//! endpoint, so filtering happens at the URL layer with TLS, HSTS, and
//! certificate pinning intact. The rule JSON is generated from the same
//! filter lists the proxy uses (see `wis_network::content_filter`).

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;

use wis_core::PrivacyMode;
use wis_network::content_filter::{capped_list_blocking_json, MAX_WEBKIT_RULES};

pub mod creation;
mod store;

pub use store::{
    attach_rule_lists, forget_unwanted, mark_attached, prune_stale_rule_lists, ready,
    replace_rule_lists,
};

/// How long a tab waits for its lists to compile before it loads without them.
pub const TAB_WAIT: Duration = Duration::from_secs(10);
/// How long a refresh waits for its lists before swapping them in regardless.
pub const REFRESH_WAIT: Duration = Duration::from_secs(60);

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
            RuleSource::List(text) => capped_list_blocking_json(&[text], MAX_WEBKIT_RULES),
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

/// Every mode's lists, each once.
pub fn each_list(specs: &RuleSpecs) -> Vec<RuleSpec> {
    let mut seen = HashSet::new();
    specs
        .values()
        .flatten()
        .filter(|spec| seen.insert(spec.identifier.clone()))
        .cloned()
        .collect()
}

/// Strict's script block, then the tracker lists as one list, then the
/// notice list's and the extra protection list's network rules. Each compiles
/// apart, and a list of its own past WebKit's cap stays with the engine.
/// Identifiers hash the input, so a refreshed list gets a new one and WebKit
/// recompiles, while the same lists keep their compiled copy.
pub fn build_rule_specs_from(
    tracker_texts: &[Arc<str>],
    notice_rules: Option<&str>,
    extra_rules: Option<&str>,
) -> RuleSpecs {
    let texts: Vec<&str> = tracker_texts.iter().map(|text| &**text).collect();
    let trackers = RuleSpec {
        identifier: identifier_for("trackers", &texts),
        source: Arc::new(RuleSource::Trackers {
            texts: tracker_texts.to_vec(),
            fits: estimated_rules(tracker_texts) <= MAX_WEBKIT_RULES,
        }),
    };
    let list = |slug: &str, rules: &str| {
        let rules: Arc<str> = Arc::from(rules);
        if estimated_rules(std::slice::from_ref(&rules)) > MAX_WEBKIT_RULES {
            log::warn!("content filter: the {slug} list passes WebKit's cap; the engine keeps it");
            return None;
        }
        Some(RuleSpec {
            identifier: identifier_for(slug, &[&rules]),
            source: Arc::new(RuleSource::List(rules)),
        })
    };
    let notices = notice_rules.and_then(|rules| list("notices", rules));
    let extra = extra_rules.and_then(|rules| list("extra", rules));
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
    let balanced: Vec<RuleSpec> = std::iter::once(trackers)
        .chain(notices)
        .chain(extra)
        .collect();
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
        let first = build_rule_specs_from(&texts(&[&trackers]), None, None);
        let second = build_rule_specs_from(&texts(&[&trackers]), None, None);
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
                &build_rule_specs_from(&texts(&["||other.test^\n"]), None, None),
                PrivacyMode::Balanced
            )
        );
    }

    /// One list, so each list's exceptions lift the blocks of the others,
    /// as they do in the proxy's engine.
    #[test]
    fn every_tracker_list_joins_one_webkit_list() {
        let trackers = list();
        let alone = build_rule_specs_from(&texts(&[&trackers]), None, None);
        let joined = build_rule_specs_from(&texts(&[&trackers, "||ads.test^\n"]), None, None);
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
        let alone = build_rule_specs_from(&texts(&[&trackers]), None, None);
        let joined = build_rule_specs_from(
            &texts(&[&trackers]),
            Some("||consent.test^\n@@||cdn.test/consent.js\n"),
            None,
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
        let specs = build_rule_specs_from(&texts(&[&trackers]), Some("||consent.test^\n"), None);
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
        let over = build_rule_specs_from(&texts(&[&huge]), None, None);
        assert!(!over[&PrivacyMode::Balanced][0].readies_page_aware());
    }

    #[test]
    fn a_list_of_its_own_past_webkit_s_cap_stays_with_the_engine() {
        let trackers = list();
        let huge: String = (0..MAX_WEBKIT_RULES)
            .map(|n| format!("||h{n}.test^\n"))
            .collect();
        let specs = build_rule_specs_from(&texts(&[&trackers]), None, Some(&huge));
        assert_eq!(specs[&PrivacyMode::Balanced].len(), 1);
        let fits = build_rule_specs_from(&texts(&[&trackers]), None, Some("||h.test^\n"));
        assert_eq!(fits[&PrivacyMode::Balanced].len(), 2);
    }

    #[test]
    fn a_rule_that_also_matches_documents_counts_twice() {
        let lists = texts(&["||a.test^\n||b.test^$all\n! comment\n||c.test^$script,document\n"]);
        assert_eq!(estimated_rules(&lists), 1 + 1 + 2 + 2);
    }

    #[test]
    fn the_local_list_carries_its_rules() {
        let (rules, count) = local_spec().json().expect("rules");
        assert!(rules.contains("localhost"));
        assert_eq!(count, 8);
    }
}
