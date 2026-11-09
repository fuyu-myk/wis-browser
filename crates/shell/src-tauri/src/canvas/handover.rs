//! Handing a sent item to the canvas tabs showing its canvas. Each page
//! answers whether it took the item; when none did, or no answer ever comes
//! (a tab closing first drops its callback unanswered), the item is kept.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::json;
use tauri::{AppHandle, Manager};
use wis_core::CanvasId;

use crate::canvas::inbox::Sent;
use crate::canvas::page::is_canvas_url;

type Run = Box<dyn FnOnce() + Send>;

/// Runs once the last answer is in or dropped, when no tab took the item.
struct Missed {
    took: AtomicBool,
    run: Mutex<Option<Run>>,
}

impl Missed {
    fn new(run: impl FnOnce() + Send + 'static) -> Arc<Self> {
        Arc::new(Self {
            took: AtomicBool::new(false),
            run: Mutex::new(Some(Box::new(run))),
        })
    }

    fn answered(&self, took: bool) {
        if took {
            self.took.store(true, Ordering::Relaxed);
        }
    }

    fn stand_down(&self) {
        self.run
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

impl Drop for Missed {
    fn drop(&mut self) {
        let run = self
            .run
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let (Some(run), false) = (run, *self.took.get_mut()) {
            run();
        }
    }
}

/// Hands the item to each tab named; `missed` runs when none takes it. False
/// when no tab could be sent it, and then `missed` never runs.
pub(crate) fn hand_over(
    app: &AppHandle,
    labels: &[String],
    canvas: CanvasId,
    item: &Sent,
    missed: impl FnOnce() + Send + 'static,
) -> bool {
    let sent = json!({ "canvas": canvas, "item": item });
    let script = format!(
        "(function(){{var c=window.__wisCanvas;return !!c&&typeof c.sent==='function'&&c.sent({sent})===true}})()"
    );
    offer(labels, missed, |label, answer| {
        let Some(webview) = app.get_webview(label) else {
            return false;
        };
        if !webview.url().is_ok_and(|url| is_canvas_url(&url)) {
            return false;
        }
        match webview.eval_with_callback(script.clone(), move |took| answer(took == "true")) {
            Ok(()) => true,
            Err(err) => {
                log::debug!("handing an item to a canvas tab: {err}");
                false
            }
        }
    })
}

type Answer = Box<dyn Fn(bool) + Send>;

/// Offers the item to each tab through `queue`, which says whether it could.
fn offer(
    labels: &[String],
    missed: impl FnOnce() + Send + 'static,
    mut queue: impl FnMut(&str, Answer) -> bool,
) -> bool {
    let missed = Missed::new(missed);
    let mut queued = false;
    for label in labels {
        let answer = Arc::clone(&missed);
        queued |= queue(label, Box::new(move |took| answer.answered(took)));
    }
    if !queued {
        missed.stand_down();
    }

    queued
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn counted() -> (Arc<AtomicUsize>, Arc<Missed>) {
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&runs);
        let missed = Missed::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        });
        (runs, missed)
    }

    #[test]
    fn an_item_no_answer_ever_came_for_is_kept_once() {
        let (runs, missed) = counted();
        let answers = [Arc::clone(&missed), Arc::clone(&missed)];
        drop(missed);
        assert_eq!(runs.load(Ordering::Relaxed), 0, "answers are still due");
        drop(answers);
        assert_eq!(runs.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn an_item_one_tab_took_is_not_kept() {
        let (runs, missed) = counted();
        let [one, two] = [Arc::clone(&missed), Arc::clone(&missed)];
        drop(missed);
        one.answered(false);
        two.answered(true);
        drop((one, two));
        assert_eq!(runs.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn an_item_every_tab_refused_is_kept_once() {
        let (runs, missed) = counted();
        let [one, two] = [Arc::clone(&missed), Arc::clone(&missed)];
        drop(missed);
        one.answered(false);
        drop(one);
        two.answered(false);
        drop(two);
        assert_eq!(runs.load(Ordering::Relaxed), 1);
    }

    fn kept() -> (Arc<AtomicUsize>, impl FnOnce() + Send + 'static) {
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&runs);
        (runs, move || {
            counter.fetch_add(1, Ordering::Relaxed);
        })
    }

    #[test]
    fn an_item_no_tab_could_be_offered_is_left_to_the_sender() {
        let (runs, missed) = kept();
        let labels = ["a".to_owned(), "b".to_owned()];
        assert!(!offer(&labels, missed, |_, _| false));
        assert_eq!(runs.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn an_offer_whose_answer_never_comes_keeps_the_item_once() {
        let (runs, missed) = kept();
        let labels = ["a".to_owned(), "b".to_owned()];
        let mut pending = Vec::new();
        assert!(offer(&labels, missed, |label, answer| {
            if label == "b" {
                pending.push(answer);
                true
            } else {
                false
            }
        }));
        assert_eq!(runs.load(Ordering::Relaxed), 0);
        drop(pending);
        assert_eq!(runs.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn an_answer_from_another_thread_that_took_it_keeps_nothing() {
        let (runs, missed) = kept();
        let labels = ["a".to_owned()];
        let mut threads = Vec::new();
        assert!(offer(&labels, missed, |_, answer| {
            threads.push(std::thread::spawn(move || answer(true)));
            true
        }));
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(runs.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn standing_down_keeps_nothing() {
        let (runs, missed) = counted();
        missed.stand_down();
        drop(missed);
        assert_eq!(runs.load(Ordering::Relaxed), 0);
    }
}
