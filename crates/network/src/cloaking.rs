//! CNAME uncloaking: a host whose DNS chain passes through a listed tracker
//! is refused like the tracker. Only a direct route sees the chain; Tor and
//! SOCKS upstreams resolve names themselves.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const REMEMBERED: usize = 256;
/// A navigation that has not committed by then (a 204, a download, a stop)
/// no longer spares its host; its tunnel opens within milliseconds.
const PENDING_FOR: Duration = Duration::from_secs(30);

/// One workspace's pages being opened, which uBO leaves alone so that email
/// links and landing pages run through tracker-hosted subdomains still open,
/// what each tab is opening and shows, and the hosts refused for their
/// aliases, which the site panel counts.
#[derive(Default)]
pub struct Cloaking {
    pages: Mutex<RecentHosts>,
    tabs: Mutex<HashMap<String, TabPage>>,
    uncloaked: Mutex<RecentHosts>,
}

/// The host a tab is navigating to until that commits, and the page it shows.
#[derive(Default)]
struct TabPage {
    pending: Option<(String, Instant)>,
    shown: Option<Shown>,
}

struct Shown {
    host: String,
    site: String,
}

impl Cloaking {
    /// Before a tab, Peek or panel navigates its main frame to `url`.
    pub fn opening_page(&self, url: &str) {
        if let Some(host) = host_of(url) {
            lock(&self.pages).insert(host);
        }
    }

    /// For CNAME uncloaking: a page opened lately, landing pages included.
    pub fn is_page(&self, host: &str) -> bool {
        lock(&self.pages).contains(host)
    }

    /// Before the tab labelled `label` navigates its main frame to `url`.
    pub fn navigating(&self, label: &str, url: &str) {
        if let Some(host) = host_of(url) {
            lock(&self.tabs)
                .entry(label.to_owned())
                .or_default()
                .pending = Some((host, Instant::now()));
        }
    }

    pub fn committed(&self, label: &str, url: &str) {
        let mut tabs = lock(&self.tabs);
        let Some(host) = host_of(url) else {
            tabs.remove(label);
            return;
        };
        let page = tabs.entry(label.to_owned()).or_default();
        if page
            .pending
            .as_ref()
            .is_some_and(|(pending, _)| *pending == host)
        {
            page.pending = None;
        }
        page.shown = Some(Shown {
            site: wis_core::sites::domain::registrable_domain(&host),
            host,
        });
    }

    pub fn closed(&self, label: &str) {
        lock(&self.tabs).remove(label);
    }

    /// A tab is opening `host` as its page, or shows it.
    pub fn is_open(&self, host: &str) -> bool {
        lock(&self.tabs).values().any(|page| {
            page.pending
                .as_ref()
                .is_some_and(|(pending, since)| pending == host && since.elapsed() < PENDING_FOR)
                || page.shown.as_ref().is_some_and(|shown| shown.host == host)
        })
    }

    /// A tab shows a page of `site`, a registrable domain.
    pub fn shows_site(&self, site: &str) -> bool {
        self.shown_sites(|shown| shown == site)
    }

    /// A tab shows a page of a site in `sites`.
    pub fn shows_any(&self, sites: &HashSet<String>) -> bool {
        !sites.is_empty() && self.shown_sites(|shown| sites.contains(shown))
    }

    fn shown_sites(&self, matches: impl Fn(&str) -> bool) -> bool {
        lock(&self.tabs)
            .values()
            .filter_map(|page| page.shown.as_ref())
            .any(|shown| matches(&shown.site))
    }

    pub fn record_uncloaked(&self, host: &str) {
        lock(&self.uncloaked).insert(host.to_owned());
    }

    pub fn was_uncloaked(&self, host: &str) -> bool {
        lock(&self.uncloaked).contains(host)
    }

    /// In place, as the workspace's live proxy holds this same state.
    pub fn clear(&self) {
        lock(&self.pages).hosts.clear();
        lock(&self.tabs).clear();
        lock(&self.uncloaked).hosts.clear();
    }
}

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The most recent hosts, up to `capacity`.
struct RecentHosts {
    hosts: VecDeque<String>,
    capacity: usize,
}

impl Default for RecentHosts {
    fn default() -> Self {
        Self::new(REMEMBERED)
    }
}

impl RecentHosts {
    fn new(capacity: usize) -> Self {
        Self {
            hosts: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    fn insert(&mut self, host: String) {
        self.hosts.retain(|known| *known != host);
        if self.hosts.len() == self.capacity {
            self.hosts.pop_front();
        }
        self.hosts.push_back(host);
    }

    fn contains(&self, host: &str) -> bool {
        self.hosts.iter().any(|known| known == host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_host_goes_first_and_a_revisit_counts_as_new() {
        let mut hosts = RecentHosts::new(2);
        hosts.insert("a.test".into());
        hosts.insert("b.test".into());
        hosts.insert("a.test".into());
        hosts.insert("c.test".into());
        assert!(hosts.contains("a.test"));
        assert!(!hosts.contains("b.test"));
        assert!(hosts.contains("c.test"));
    }

    #[test]
    fn clearing_forgets_pages_and_refusals() {
        let cloaking = Cloaking::default();
        cloaking.opening_page("https://go.shop.test/");
        cloaking.record_uncloaked("metrics.shop.test");
        cloaking.clear();
        assert!(!cloaking.is_page("go.shop.test"));
        assert!(!cloaking.was_uncloaked("metrics.shop.test"));
    }

    #[test]
    fn a_tab_shows_its_last_committed_page_until_it_closes() {
        let cloaking = Cloaking::default();
        let unblocked = std::collections::HashSet::from(["shop.test".to_owned()]);
        cloaking.navigating("tab-1", "https://checkout.shop.test/pay");
        assert!(cloaking.is_open("checkout.shop.test"));
        assert!(!cloaking.shows_any(&unblocked), "not until it commits");

        cloaking.committed("tab-1", "https://checkout.shop.test/pay");
        cloaking.committed("tab-2", "https://news.test/");
        assert!(cloaking.shows_any(&unblocked));
        assert!(cloaking.shows_site("shop.test"));

        cloaking.committed("tab-1", "https://elsewhere.test/");
        assert!(!cloaking.shows_any(&unblocked), "the tab moved on");
        assert!(!cloaking.is_open("checkout.shop.test"));

        cloaking.committed("tab-1", "https://www.shop.test/");
        cloaking.closed("tab-1");
        assert!(!cloaking.shows_any(&unblocked), "the tab closed");

        cloaking.committed("tab-2", "https://shop.test/");
        cloaking.clear();
        assert!(!cloaking.shows_any(&unblocked));
    }

    #[test]
    fn a_navigation_that_never_commits_stops_sparing_its_host() {
        let cloaking = Cloaking::default();
        cloaking.navigating("tab-1", "https://ads.test/x");
        assert!(cloaking.is_open("ads.test"));
        if let Some(page) = lock(&cloaking.tabs).get_mut("tab-1") {
            let long_ago = Instant::now()
                .checked_sub(PENDING_FOR)
                .expect("a clock this far along");
            page.pending = Some(("ads.test".to_owned(), long_ago));
        }
        assert!(!cloaking.is_open("ads.test"));
    }

    #[test]
    fn a_navigation_still_pending_survives_an_older_commit() {
        let cloaking = Cloaking::default();
        cloaking.navigating("tab-1", "https://next.test/");
        cloaking.committed("tab-1", "https://previous.test/");
        assert!(cloaking.is_open("next.test"));
        cloaking.navigating("tab-1", "https://after.test/");
        assert!(
            !cloaking.is_open("next.test"),
            "a new navigation replaces it"
        );
    }

    #[test]
    fn a_page_is_known_by_its_host() {
        let cloaking = Cloaking::default();
        cloaking.opening_page("https://landing.example.test/offer?id=1");
        cloaking.opening_page("not a url");
        assert!(cloaking.is_page("landing.example.test"));
        assert!(!cloaking.is_page("example.test"));
    }
}
