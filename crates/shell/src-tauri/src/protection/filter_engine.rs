//! The blocking engine and WebKit rule lists, built from the cached filter
//! lists the settings subscribe to.

use std::path::Path;
use std::sync::Arc;

use wis_core::privacy::trusted_lists::is_trusted_list;
use wis_core::UserSettings;
use wis_network::content_filter::network_rules;
use wis_network::filter_lists::{
    load_cached_easylist, load_cached_resources, load_cached_subscriptions,
};
use wis_network::{NetworkResult, TrackerBlocker};

use crate::protection::content_filter::{build_rule_specs_from, RuleSpecs};

/// Owned, so a build can run on a blocking thread.
pub struct Subscriptions {
    custom: Vec<String>,
    trusted: Vec<String>,
    /// The protection tier's lists that join the tracker list.
    tier: Vec<&'static str>,
    extra: Option<&'static str>,
    notices: Option<&'static str>,
}

impl Subscriptions {
    pub fn of(settings: &UserSettings) -> Self {
        let notices = settings.notice_list();
        let extra = settings.extra_list();
        let tier: Vec<&'static str> = settings
            .protection_lists()
            .into_iter()
            .filter(|url| Some(*url) != extra)
            .collect();
        let built_in =
            |url: &str| Some(url) == notices || Some(url) == extra || tier.contains(&url);
        let (trusted, custom) = settings
            .filter_subscriptions
            .iter()
            .filter(|url| !built_in(url))
            .cloned()
            .partition(|url| is_trusted_list(url));
        Self {
            custom,
            trusted,
            tier,
            extra,
            notices,
        }
    }
}

/// Every list feeds the engine. WebKit gets EasyPrivacy, EasyList, the
/// trusted (uBO) lists and the tier's lists as one rule list, with their
/// element hiding and scriptlets left to the engine. The extra protection and
/// notice lists' network rules compile apart; added subscriptions stay with
/// the engine.
pub fn build(
    cache_dir: &Path,
    filter_text: &str,
    subscriptions: &Subscriptions,
) -> NetworkResult<(TrackerBlocker, RuleSpecs)> {
    let easylist = load_cached_easylist(cache_dir);
    let custom = load_cached_subscriptions(cache_dir, &subscriptions.custom);
    let trusted = load_cached_subscriptions(cache_dir, &subscriptions.trusted);
    let tier = load_cached_subscriptions(cache_dir, &subscriptions.tier);
    let cached =
        |url: Option<&str>| url.and_then(|url| load_cached_subscriptions(cache_dir, &[url]).pop());
    let extra = cached(subscriptions.extra);
    let notices = cached(subscriptions.notices);

    let engine_texts: Vec<&str> = std::iter::once(filter_text)
        .chain(easylist.as_deref())
        .chain(tier.iter().map(String::as_str))
        .chain(extra.as_deref())
        .chain(custom.iter().map(String::as_str))
        .chain(notices.as_deref())
        .collect();
    let trusted_texts: Vec<&str> = trusted.iter().map(String::as_str).collect();
    let mut blocker =
        TrackerBlocker::from_filter_texts_with_cache(&engine_texts, &trusted_texts, cache_dir)?;
    if let Some(json) = load_cached_resources(cache_dir) {
        if let Err(err) = blocker.load_resources(&json) {
            log::warn!("filter_lists: scriptlet resources load failed: {err}");
        }
    }

    let webkit_texts: Vec<Arc<str>> = std::iter::once(filter_text)
        .chain(easylist.as_deref())
        .chain(trusted.iter().map(String::as_str))
        .chain(tier.iter().map(String::as_str))
        .map(|list| Arc::from(network_rules(list)))
        .collect();
    let notice_rules = notices.as_deref().map(network_rules);
    let extra_rules = extra.as_deref().map(network_rules);
    if cfg!(target_os = "macos") {
        let texts: Vec<&str> = webkit_texts.iter().map(|text| &**text).collect();
        let engine_only: Vec<&str> = custom
            .iter()
            .map(String::as_str)
            .chain(extra_rules.as_deref())
            .chain(notice_rules.as_deref())
            .collect();
        blocker.index_exceptions(&texts, &engine_only);
    }

    Ok((
        blocker,
        build_rule_specs_from(
            &webkit_texts,
            notice_rules.as_deref(),
            extra_rules.as_deref(),
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wis_core::privacy::protection_lists::{HAGEZI_LIGHT_LIST, PETER_LOWE_LIST};
    use wis_core::privacy::trusted_lists::{UBO_FILTERS, UBO_QUICK_FIXES};
    use wis_core::UserSettingsPatch;

    #[test]
    fn ubo_s_own_lists_are_the_trusted_ones() {
        let custom = "https://lists.example/extra.txt".to_owned();
        let settings = UserSettings::default().with_patch(UserSettingsPatch {
            filter_subscriptions: Some(vec![
                UBO_FILTERS.to_owned(),
                custom.clone(),
                UBO_QUICK_FIXES.to_owned(),
            ]),
            ..Default::default()
        });
        let subscriptions = Subscriptions::of(&settings);

        assert_eq!(subscriptions.trusted, vec![UBO_FILTERS, UBO_QUICK_FIXES]);
        assert_eq!(subscriptions.custom, vec![custom]);
        assert_eq!(subscriptions.notices, settings.notice_list());
    }

    #[test]
    fn webkit_gets_the_trusted_lists_as_one_list_and_added_ones_stay_with_the_engine() {
        use wis_network::filter_lists::fetch::{easylist_path, subscription_path};

        let dir = std::env::temp_dir().join(format!("wis-engine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("cache dir");
        let custom = "https://lists.example/extra.txt".to_owned();
        std::fs::write(easylist_path(&dir), "||ads.test^\nnews.test##.banner\n").expect("list");
        std::fs::write(
            subscription_path(&dir, UBO_FILTERS),
            "||tags.test^\n@@||tags.test/gtm.js$domain=shop.test\n",
        )
        .expect("list");
        std::fs::write(subscription_path(&dir, &custom), "||extra.test^\n").expect("list");
        let subscriptions = Subscriptions {
            custom: vec![custom],
            trusted: vec![UBO_FILTERS.to_owned()],
            tier: Vec::new(),
            extra: None,
            notices: None,
        };

        let (blocker, specs) = build(&dir, "||privacy.test^\n", &subscriptions).expect("build");
        let balanced = &specs[&wis_core::PrivacyMode::Balanced];
        assert_eq!(balanced.len(), 1);
        let (rules, _) = balanced[0].json().expect("rules");
        for host in ["privacy", "ads", "tags"] {
            assert!(rules.contains(&format!("{host}\\\\.test")), "{host}");
        }
        assert!(!rules.contains("extra") && !rules.contains("banner"));
        assert!(
            blocker.blocks_tunnel("extra.test"),
            "the engine keeps added lists"
        );
        assert_eq!(
            blocker.names_in_exception("tags.test"),
            cfg!(target_os = "macos")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tier_s_lists_never_count_as_added_ones() {
        let custom = "https://lists.example/extra.txt".to_owned();
        let settings = UserSettings::default().with_patch(UserSettingsPatch {
            filter_subscriptions: Some(vec![
                UBO_FILTERS.to_owned(),
                PETER_LOWE_LIST.to_owned(),
                custom.clone(),
            ]),
            extra_protection: Some(true),
            ..Default::default()
        });
        let subscriptions = Subscriptions::of(&settings);

        assert_eq!(subscriptions.custom, vec![custom]);
        assert_eq!(subscriptions.tier, vec![PETER_LOWE_LIST]);
        assert_eq!(subscriptions.extra, Some(HAGEZI_LIGHT_LIST));
    }

    #[test]
    fn peter_lowe_s_list_joins_the_tracker_list_and_extra_protection_compiles_apart() {
        use wis_core::PrivacyMode;
        use wis_network::filter_lists::fetch::subscription_path;

        let dir = std::env::temp_dir().join(format!("wis-tiers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("cache dir");
        std::fs::write(subscription_path(&dir, PETER_LOWE_LIST), "||lowe.test^\n").expect("list");
        std::fs::write(
            subscription_path(&dir, HAGEZI_LIGHT_LIST),
            "||hagezi.test^\n",
        )
        .expect("list");
        let subscriptions = Subscriptions {
            custom: Vec::new(),
            trusted: Vec::new(),
            tier: vec![PETER_LOWE_LIST],
            extra: Some(HAGEZI_LIGHT_LIST),
            notices: None,
        };

        let filter_text = "||privacy.test^\n@@||privacy.test/a.js$domain=shop.test\n\
            @@||hagezi.test/a.js$domain=shop.test\n";
        let (blocker, specs) = build(&dir, filter_text, &subscriptions).expect("build");
        assert_eq!(
            blocker.names_in_exception("privacy.test"),
            cfg!(target_os = "macos")
        );
        assert!(
            !blocker.names_in_exception("hagezi.test"),
            "no tracker exception lifts the extra list's block"
        );
        let balanced = &specs[&PrivacyMode::Balanced];
        assert_eq!(balanced.len(), 2);
        let (trackers, _) = balanced[0].json().expect("rules");
        assert!(trackers.contains("lowe") && trackers.contains("privacy"));
        let rules: Vec<serde_json::Value> = serde_json::from_str(&trackers).expect("json");
        assert!(rules
            .iter()
            .filter(|rule| rule["trigger"]["url-filter"].to_string().contains("hagezi"))
            .all(|rule| rule["action"]["type"] == "ignore-previous-rules"));
        let (extra, _) = balanced[1].json().expect("rules");
        assert!(extra.contains("hagezi") && !extra.contains("lowe"));
        assert_eq!(specs[&PrivacyMode::Strict].len(), 3);
        assert!(blocker.blocks_tunnel("lowe.test") && blocker.blocks_tunnel("hagezi.test"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
