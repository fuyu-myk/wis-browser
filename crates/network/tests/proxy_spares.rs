//! When a workspace's proxy leaves list blocking to the page or the user.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use url::Url;
use wis_core::PrivacyMode;
use wis_network::blocker::tunnel_url;
use wis_network::cloaking::Cloaking;
use wis_network::{Decision, OutboundRequest, RequestPolicy, RequestType, TrackerBlocker};

const LISTS: &str = "\
||ads.test^
||tracker.test^
||tags.test^
@@||tags.test/gtm.js$script,domain=shop.test
||cdn.shop.test^
@@||news.test/ad-loader.js
";

fn blocker() -> Arc<TrackerBlocker> {
    let mut blocker = TrackerBlocker::from_filter_texts(&[LISTS]).expect("lists");
    blocker.index_exceptions(&[LISTS], &[]);
    Arc::new(blocker)
}

fn policy(mode: PrivacyMode) -> RequestPolicy {
    RequestPolicy::new(mode, blocker())
}

fn ready() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(true))
}

fn shop_unblocked() -> Arc<HashSet<String>> {
    Arc::new(HashSet::from(["shop.test".to_owned()]))
}

fn blocked(policy: &RequestPolicy, url: &Url, source: &Url, request_type: RequestType) -> bool {
    let decision = policy
        .decide(&OutboundRequest {
            url,
            source_url: source,
            request_type,
        })
        .expect("decide");
    matches!(decision, Decision::Block { .. })
}

fn tunnel_blocked(policy: &RequestPolicy, host: &str) -> bool {
    let url = tunnel_url(host).expect("host");
    blocked(policy, &url, &url, RequestType::Document)
}

#[test]
fn balanced_blocks_listed_hosts_at_the_tunnel() {
    let p = policy(PrivacyMode::Balanced);
    assert!(tunnel_blocked(&p, "ads.test"));
    assert!(!tunnel_blocked(&p, "news.test"));
}

#[test]
fn permissive_leaves_the_lists_off_as_webkit_does() {
    assert!(!tunnel_blocked(
        &policy(PrivacyMode::Permissive),
        "ads.test"
    ));
}

#[test]
fn a_site_with_blocking_off_loads_its_own_hosts_while_a_tab_shows_it() {
    let cloaking = Arc::new(Cloaking::default());
    let p = policy(PrivacyMode::Balanced)
        .with_cloaking(cloaking.clone())
        .with_unblocked_sites(shop_unblocked());
    assert!(tunnel_blocked(&p, "cdn.shop.test"), "no tab shows the shop");

    cloaking.committed("tab-1", "https://www.shop.test/");
    assert!(!tunnel_blocked(&p, "cdn.shop.test"));
    assert!(tunnel_blocked(&p, "ads.test"));

    cloaking.closed("tab-1");
    assert!(tunnel_blocked(&p, "cdn.shop.test"));
}

#[test]
fn without_page_tracking_a_site_with_blocking_off_keeps_its_hosts_refused() {
    let p = policy(PrivacyMode::Balanced).with_unblocked_sites(shop_unblocked());
    assert!(tunnel_blocked(&p, "cdn.shop.test"));
}

#[test]
fn a_tab_showing_a_site_with_blocking_off_stands_the_lists_down_where_pages_are_judged() {
    let cloaking = Arc::new(Cloaking::default());
    cloaking.committed("tab-1", "https://checkout.shop.test/pay");
    let alone = policy(PrivacyMode::Balanced)
        .with_cloaking(cloaking.clone())
        .with_unblocked_sites(shop_unblocked());
    assert!(
        tunnel_blocked(&alone, "tracker.test"),
        "the proxy is the only layer"
    );

    let p = policy(PrivacyMode::Balanced)
        .with_cloaking(cloaking.clone())
        .with_unblocked_sites(shop_unblocked())
        .with_page_aware_lists(ready());
    assert!(!tunnel_blocked(&p, "tracker.test"));

    cloaking.closed("tab-1");
    assert!(tunnel_blocked(&p, "tracker.test"));
}

#[test]
fn a_page_a_tab_opens_is_not_refused_while_the_tab_has_it() {
    let cloaking = Arc::new(Cloaking::default());
    let p = policy(PrivacyMode::Balanced).with_cloaking(cloaking.clone());
    cloaking.opening_page("https://ads.test/landing");
    assert!(
        tunnel_blocked(&p, "ads.test"),
        "a recent page alone spares nothing"
    );

    cloaking.navigating("tab-1", "https://ads.test/landing");
    assert!(!tunnel_blocked(&p, "ads.test"));
    assert!(tunnel_blocked(&p, "tracker.test"));

    cloaking.committed("tab-1", "https://ads.test/landing");
    assert!(!tunnel_blocked(&p, "ads.test"));
    cloaking.navigating("tab-1", "https://news.test/");
    cloaking.committed("tab-1", "https://news.test/");
    assert!(tunnel_blocked(&p, "ads.test"), "the tab moved on");
}

#[test]
fn a_host_an_exception_names_is_left_to_a_layer_that_sees_the_page() {
    let p = policy(PrivacyMode::Balanced);
    assert!(
        tunnel_blocked(&p, "tags.test"),
        "nothing else would judge it"
    );

    let waiting = Arc::new(AtomicBool::new(false));
    let p = policy(PrivacyMode::Balanced).with_page_aware_lists(waiting.clone());
    assert!(
        tunnel_blocked(&p, "tags.test"),
        "not until WebKit's list is attached"
    );
    waiting.store(true, Ordering::Release);
    assert!(!tunnel_blocked(&p, "tags.test"));
    assert!(!tunnel_blocked(&p, "www.tags.test"));
    assert!(tunnel_blocked(&p, "ads.test"));
}

#[test]
fn only_hosts_the_lists_would_block_join_the_exception_index() {
    let blocker = blocker();
    assert!(blocker.names_in_exception("tags.test"));
    assert!(blocker.names_in_exception("cdn.tags.test"));
    assert!(!blocker.names_in_exception("news.test"));
    assert!(!blocker.names_in_exception("ads.test"));
}

#[test]
fn a_request_from_a_page_with_blocking_off_is_let_through() {
    let pixel = Url::parse("https://ads.test/pixel.gif").expect("url");
    let page = Url::parse("https://www.shop.test/cart").expect("url");
    let p = policy(PrivacyMode::Balanced);
    assert!(blocked(&p, &pixel, &page, RequestType::Image));
    let p = policy(PrivacyMode::Balanced).with_unblocked_sites(shop_unblocked());
    assert!(!blocked(&p, &pixel, &page, RequestType::Image));
}
