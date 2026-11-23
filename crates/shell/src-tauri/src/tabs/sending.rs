//! A tab's requests that send data and are still in flight: uploads, and
//! replies streamed back to a POST. A request counts once it has run a few
//! seconds. Until its reply starts, it counts only if it is an upload (a
//! large body, or one WebKit does not show), for two hours at most. Once the
//! reply starts, it counts until the tab has streamed for ten minutes in a
//! row; a pause under a minute does not restart the count.
//!
//! WebKit never reports the end of a request the page aborts. These limits,
//! and dropping a tab's requests when a new page commits (`forget`), bound
//! how long such a request counts.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use wis_core::TabId;

use crate::tabs::busy::tab_of_label;

const AFTER: Duration = Duration::from_secs(5);
const UPLOAD: Duration = Duration::from_secs(2 * 60 * 60);
const STREAM: Duration = Duration::from_secs(10 * 60);
const PAUSE: Duration = Duration::from_secs(60);
/// WebKit shows request bodies up to about 1 MB, none above.
const UPLOAD_BYTES: usize = 64 * 1024;

// WebKit's `_WKResourceLoadInfoResourceType` values that send and forget.
const BEACON: isize = 1;
const CSP_REPORT: isize = 2;
const PING: isize = 9;

struct Load {
    label: String,
    since: Instant,
    upload: bool,
    replied: Option<Instant>,
}

impl Load {
    fn expired(&self, now: Instant) -> bool {
        match self.replied {
            Some(replied) => now - replied >= STREAM,
            None => now - self.since >= UPLOAD,
        }
    }
}

struct Run {
    began: Instant,
    seen: Instant,
}

#[derive(Default)]
struct Loads {
    /// By web view and load ID.
    loads: HashMap<(usize, u64), Load>,
    streaming: HashMap<String, Run>,
}

impl Loads {
    fn start(&mut self, view: usize, id: u64, label: &str, body: Option<usize>, now: Instant) {
        if label.starts_with("tab-") {
            let load = Load {
                label: label.to_owned(),
                since: now,
                upload: body.is_none_or(|bytes| bytes >= UPLOAD_BYTES),
                replied: None,
            };
            self.loads.insert((view, id), load);
        }
    }

    fn replied(&mut self, view: usize, id: u64, now: Instant) {
        if let Some(load) = self.loads.get_mut(&(view, id)) {
            load.replied.get_or_insert(now);
        }
    }

    fn end(&mut self, view: usize, id: u64) {
        self.loads.remove(&(view, id));
    }

    fn forget(&mut self, label: &str) {
        self.loads.retain(|_, load| load.label != label);
        self.streaming.remove(label);
    }

    /// The tabs sending data now, dropping loads of missing web views and loads
    /// past their limit.
    fn busy(&mut self, live: &HashSet<String>, now: Instant) -> BTreeSet<TabId> {
        self.loads
            .retain(|_, load| live.contains(&load.label) && !load.expired(now));
        for load in self.loads.values().filter(|load| load.replied.is_some()) {
            self.streaming
                .entry(load.label.clone())
                .and_modify(|run| run.seen = now)
                .or_insert(Run {
                    began: now,
                    seen: now,
                });
        }
        self.streaming.retain(|_, run| now - run.seen < PAUSE);
        self.loads
            .values()
            .filter(|load| now - load.since >= AFTER)
            .filter(|load| match load.replied {
                None => load.upload,
                Some(_) => self
                    .streaming
                    .get(&load.label)
                    .is_some_and(|run| now - run.began < STREAM),
            })
            .filter_map(|load| tab_of_label(&load.label))
            .collect()
    }
}

static LOADS: LazyLock<Mutex<Loads>> = LazyLock::new(Default::default);

fn loads() -> MutexGuard<'static, Loads> {
    LOADS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a request sends data that is worth waiting for.
pub fn sends_data(method: &str, kind: isize) -> bool {
    ["POST", "PUT", "PATCH"]
        .iter()
        .any(|m| method.eq_ignore_ascii_case(m))
        && ![BEACON, CSP_REPORT, PING].contains(&kind)
}

/// `body` is the size WebKit shows, if any.
pub fn started(view: usize, id: u64, label: &str, body: Option<usize>) {
    loads().start(view, id, label, body, Instant::now());
}

pub fn replied(view: usize, id: u64) {
    loads().replied(view, id, Instant::now());
}

pub fn ended(view: usize, id: u64) {
    loads().end(view, id);
}

pub fn forget(label: &str) {
    loads().forget(label);
}

/// The tabs sending data now, of the web views in `live`.
pub fn busy_tabs(live: &HashSet<String>) -> BTreeSet<TabId> {
    loads().busy(live, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FETCH: isize = 5;
    const XHR: isize = 12;
    const BIG: Option<usize> = None;
    const SMALL: Option<usize> = Some(200);

    fn label(tab: TabId) -> String {
        format!("tab-{}", tab.as_uuid())
    }

    fn one(tab: TabId) -> (Loads, HashSet<String>, Instant) {
        (
            Loads::default(),
            HashSet::from([label(tab)]),
            Instant::now(),
        )
    }

    #[test]
    fn uploads_and_posts_send_data_but_reads_and_beacons_do_not() {
        for method in ["POST", "post", "PUT", "Patch"] {
            assert!(sends_data(method, FETCH), "{method}");
        }
        assert!(sends_data("PUT", XHR));
        for method in ["GET", "HEAD", "OPTIONS", "DELETE"] {
            assert!(!sends_data(method, FETCH), "{method}");
        }
        for kind in [BEACON, CSP_REPORT, PING] {
            assert!(!sends_data("POST", kind), "{kind}");
        }
    }

    #[test]
    fn an_upload_counts_from_a_few_seconds_in_until_it_ends() {
        let tab = TabId::new();
        let (mut loads, live, t0) = one(tab);
        loads.start(1, 7, &label(tab), BIG, t0);
        assert!(loads.busy(&live, t0 + Duration::from_secs(4)).is_empty());
        assert_eq!(loads.busy(&live, t0 + AFTER), BTreeSet::from([tab]));
        loads.end(1, 7);
        assert!(loads.busy(&live, t0 + AFTER).is_empty());
        loads.end(1, 8);
    }

    #[test]
    fn only_a_large_or_unseen_body_is_an_upload() {
        let tab = TabId::new();
        let (mut loads, live, t0) = one(tab);
        loads.start(1, 1, &label(tab), SMALL, t0);
        loads.start(1, 2, &label(tab), Some(UPLOAD_BYTES - 1), t0);
        assert!(loads.busy(&live, t0 + AFTER).is_empty());
        loads.start(1, 3, &label(tab), Some(UPLOAD_BYTES), t0);
        assert_eq!(loads.busy(&live, t0 + AFTER), BTreeSet::from([tab]));
    }

    #[test]
    fn an_upload_left_open_counts_for_two_hours_at_most() {
        let tab = TabId::new();
        let (mut loads, live, t0) = one(tab);
        loads.start(1, 7, &label(tab), BIG, t0);
        assert_eq!(
            loads.busy(&live, t0 + UPLOAD - AFTER),
            BTreeSet::from([tab])
        );
        assert!(loads.busy(&live, t0 + UPLOAD).is_empty());
        assert!(loads.loads.is_empty());
    }

    #[test]
    fn a_reply_counts_while_it_streams_for_ten_minutes_at_most() {
        let tab = TabId::new();
        let (mut loads, live, t0) = one(tab);
        loads.start(1, 1, &label(tab), SMALL, t0);
        loads.replied(1, 1, t0 + Duration::from_secs(1));
        assert!(loads.busy(&live, t0 + Duration::from_secs(4)).is_empty());
        let began = t0 + AFTER;
        assert_eq!(loads.busy(&live, began), BTreeSet::from([tab]));
        assert_eq!(loads.busy(&live, began + STREAM / 2), BTreeSet::from([tab]));
        assert!(loads.busy(&live, began + STREAM).is_empty());
        assert!(loads.loads.is_empty());
    }

    #[test]
    fn streams_reopened_one_after_another_count_ten_minutes_in_all() {
        let tab = TabId::new();
        let (mut loads, live, t0) = one(tab);
        let (step, each) = (Duration::from_secs(2), Duration::from_secs(70));
        let (mut id, mut opened, mut now, mut last_busy) = (0, t0, t0, t0);
        loads.start(1, id, &label(tab), SMALL, t0);
        loads.replied(1, id, t0);
        while now < t0 + 2 * STREAM {
            now += step;
            if now - opened >= each {
                loads.end(1, id);
                id += 1;
                opened = now;
                loads.start(1, id, &label(tab), SMALL, now);
                loads.replied(1, id, now);
            }
            if !loads.busy(&live, now).is_empty() {
                last_busy = now;
            }
        }
        assert!(last_busy > t0 + STREAM - each, "{:?}", last_busy - t0);
        assert!(last_busy <= t0 + STREAM + step, "{:?}", last_busy - t0);
    }

    #[test]
    fn a_reply_reported_again_keeps_its_first_limit() {
        let tab = TabId::new();
        let (mut loads, live, t0) = one(tab);
        loads.start(1, 1, &label(tab), SMALL, t0);
        loads.replied(1, 1, t0);
        assert_eq!(loads.busy(&live, t0 + AFTER), BTreeSet::from([tab]));
        loads.replied(1, 1, t0 + STREAM / 2);
        assert!(loads.busy(&live, t0 + STREAM).is_empty());
    }

    #[test]
    fn a_stream_on_a_new_page_counts_afresh() {
        let tab = TabId::new();
        let (mut loads, live, t0) = one(tab);
        loads.start(1, 1, &label(tab), SMALL, t0);
        loads.replied(1, 1, t0);
        assert_eq!(loads.busy(&live, t0 + AFTER), BTreeSet::from([tab]));
        let late = t0 + STREAM - AFTER;
        assert_eq!(loads.busy(&live, late), BTreeSet::from([tab]));
        loads.forget(&label(tab));
        loads.start(1, 2, &label(tab), SMALL, late);
        loads.replied(1, 2, late);
        assert!(loads.busy(&live, late + Duration::from_secs(1)).is_empty());
        assert_eq!(loads.busy(&live, late + 2 * AFTER), BTreeSet::from([tab]));
    }

    #[test]
    fn a_reply_after_a_pause_counts_afresh() {
        let tab = TabId::new();
        let (mut loads, live, t0) = one(tab);
        loads.start(1, 1, &label(tab), SMALL, t0);
        loads.replied(1, 1, t0);
        assert_eq!(loads.busy(&live, t0 + AFTER), BTreeSet::from([tab]));
        loads.end(1, 1);
        let later = t0 + STREAM;
        assert!(loads.busy(&live, later).is_empty());
        loads.start(1, 2, &label(tab), SMALL, later);
        loads.replied(1, 2, later);
        assert_eq!(loads.busy(&live, later + AFTER), BTreeSet::from([tab]));
    }

    #[test]
    fn loads_of_a_web_view_gone_a_new_page_or_not_a_tab_never_count() {
        let (a, b) = (TabId::new(), TabId::new());
        let t0 = Instant::now();
        let mut loads = Loads::default();
        loads.start(1, 1, &label(a), BIG, t0);
        loads.start(2, 1, &label(b), BIG, t0);
        loads.start(3, 1, "peek-page-1", BIG, t0);
        let later = t0 + AFTER;
        assert_eq!(
            loads.busy(&HashSet::from([label(b)]), later),
            BTreeSet::from([b])
        );
        assert_eq!(loads.loads.len(), 1);
        loads.forget(&label(b));
        assert!(loads.loads.is_empty());
    }
}
