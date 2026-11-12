//! Tracker filter lists.
//!
//! - [`DEFAULT_TRACKER_LIST`] is the bundled offline fallback (hand-curated,
//!   ships in the binary).
//! - [`fetch::refresh_easyprivacy`] downloads EasyPrivacy into a per-user
//!   cache directory; [`load_cached_or_default`] takes the cache, however old,
//!   without touching the network.
//!
//! The launch refresh replaces a cached list.

use std::path::Path;

pub mod bundled;
mod directives;
pub mod fetch;

pub use bundled::DEFAULT_TRACKER_LIST;

/// Which filter list source produced the active rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterSource {
    Bundled,
    Cached,
}

/// Read the cached EasyList if present. There is no bundled fallback:
/// EasyList only ever feeds the in-process engine (cosmetic filtering +
/// proxy-level ad blocking), so until the first fetch lands the engine
/// simply runs without it.
pub fn load_cached_easylist(cache_dir: &Path) -> Option<String> {
    let path = fetch::easylist_path(cache_dir);
    if !path.exists() {
        return None;
    }

    match std::fs::read_to_string(path) {
        Ok(body) => {
            tracing::info!(
                "filter_lists: loaded cached easylist ({} bytes)",
                body.len()
            );
            Some(body)
        }
        Err(err) => {
            tracing::warn!("filter_lists: easylist cache read failed ({err})");
            None
        }
    }
}

/// Read the cached texts of the given subscription URLs. Missing caches are
/// skipped (the background refresh will fill them in).
pub fn load_cached_subscriptions(cache_dir: &Path, urls: &[impl AsRef<str>]) -> Vec<String> {
    let mut out = Vec::new();
    for url in urls {
        let path = fetch::subscription_path(cache_dir, url.as_ref());
        if !path.exists() {
            continue;
        }
        match std::fs::read_to_string(path) {
            Ok(body) => out.push(body),
            Err(err) => tracing::warn!("filter_lists: subscription cache read failed ({err})"),
        }
    }

    out
}

/// Read the cached scriptlet resource library regardless of freshness (a
/// stale library is still far better than none; the refresh replaces it).
pub fn load_cached_resources(cache_dir: &Path) -> Option<String> {
    std::fs::read_to_string(fetch::resources_path(cache_dir)).ok()
}

/// Read the cached EasyPrivacy list if present; otherwise return the bundled
/// fallback. A missing or unreadable cache downgrades to the fallback.
pub fn load_cached_or_default(cache_dir: &Path) -> (String, FilterSource) {
    let path = fetch::easyprivacy_path(cache_dir);
    if !path.exists() {
        tracing::info!("filter_lists: no cached easyprivacy, using bundled fallback");
        return (DEFAULT_TRACKER_LIST.to_string(), FilterSource::Bundled);
    }

    match std::fs::read_to_string(&path) {
        Ok(body) => {
            tracing::info!(
                "filter_lists: loaded cached easyprivacy ({} bytes)",
                body.len()
            );
            (body, FilterSource::Cached)
        }
        Err(err) => {
            tracing::warn!("filter_lists: cache read failed ({err}); using bundled fallback");
            (DEFAULT_TRACKER_LIST.to_string(), FilterSource::Bundled)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    use super::*;

    fn cache_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wis-lists-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("cache dir");
        dir
    }

    fn write_old(path: &Path, body: &str) {
        std::fs::write(path, body).expect("write list");
        let week_ago = SystemTime::now() - Duration::from_secs(7 * 24 * 60 * 60);
        File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(week_ago))
            .expect("age list");
    }

    #[test]
    fn an_old_cached_list_still_loads_until_the_refresh_replaces_it() {
        let dir = cache_dir("old");
        write_old(&fetch::easyprivacy_path(&dir), "||old-privacy.example^");
        write_old(&fetch::easylist_path(&dir), "||old-ads.example^");
        let url = "https://lists.example/extra.txt".to_owned();
        write_old(
            &fetch::subscription_path(&dir, &url),
            "||old-extra.example^",
        );

        assert!(
            fetch::cache_is_stale(&dir),
            "the refresh still sees it as due"
        );
        assert_eq!(
            load_cached_or_default(&dir),
            ("||old-privacy.example^".to_owned(), FilterSource::Cached)
        );
        assert_eq!(
            load_cached_easylist(&dir).as_deref(),
            Some("||old-ads.example^")
        );
        assert_eq!(
            load_cached_subscriptions(&dir, &[url]),
            ["||old-extra.example^"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_cache_falls_back_to_the_bundled_list() {
        let dir = cache_dir("missing");
        assert_eq!(
            load_cached_or_default(&dir),
            (DEFAULT_TRACKER_LIST.to_owned(), FilterSource::Bundled)
        );
        assert_eq!(load_cached_easylist(&dir), None);
        let missing = ["https://lists.example/x.txt".to_owned()];
        assert!(load_cached_subscriptions(&dir, &missing).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
