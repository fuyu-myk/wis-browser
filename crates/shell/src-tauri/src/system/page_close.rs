//! Asking a page before its tab closes (macOS). `_tryClose` runs the page's
//! `beforeunload`, which asks through the leave card (`page_dialogs`); WebKit
//! then calls `webViewDidClose:` once the page may close, and  nothing when
//! the user stays.

#[cfg(any(target_os = "macos", test))]
use std::cell::RefCell;
use std::collections::HashMap;

pub(crate) trait Settle {
    fn settle(self, close: bool);
}

/// Closes waiting on their page, by tab label, with whether the page asks.
pub(crate) struct Closes<S> {
    tabs: HashMap<String, (S, bool)>,
}

impl<S> Default for Closes<S> {
    fn default() -> Self {
        Self {
            tabs: HashMap::new(),
        }
    }
}

impl<S: Settle> Closes<S> {
    /// Waits on `label`'s page. A second close of a tab already waiting is
    /// declined.
    pub fn wait(&mut self, label: &str, done: S) {
        if self.tabs.contains_key(label) {
            return done.settle(false);
        }
        self.tabs.insert(label.to_owned(), (done, false));
    }

    pub fn asking(&mut self, label: &str) -> bool {
        self.tabs
            .get_mut(label)
            .map(|(_, asked)| *asked = true)
            .is_some()
    }

    pub fn settle(&mut self, label: &str, close: bool) {
        if let Some((done, _)) = self.tabs.remove(label) {
            done.settle(close);
        }
    }

    /// Goes ahead with a close WebKit has not answered, unless its page asks.
    pub fn give_up(&mut self, label: &str) {
        if self.tabs.get(label).is_some_and(|(_, asked)| !asked) {
            self.settle(label, true);
        }
    }

    fn settle_all(&mut self) {
        for (_, (done, _)) in self.tabs.drain() {
            done.settle(false);
        }
    }
}

#[cfg(target_os = "macos")]
impl Settle for tokio::sync::oneshot::Sender<bool> {
    fn settle(self, close: bool) {
        // The close that waited may have gone already.
        let _ = self.send(close);
    }
}

/// How long a close waits for WebKit before going ahead, unless its page asks.
#[cfg(target_os = "macos")]
const FALLBACK: std::time::Duration = std::time::Duration::from_secs(1);

#[cfg(target_os = "macos")]
thread_local! {
    /// Main thread only.
    static CLOSES: RefCell<Closes<tokio::sync::oneshot::Sender<bool>>> =
        RefCell::new(Closes::default());
}

/// Hears WebKit agree to close a page.
#[cfg(target_os = "macos")]
pub fn install() {
    wry::set_web_view_closed_hook(Box::new(|webview| {
        // SAFETY: wry calls the hook on the main thread with a live WKWebView.
        let Some(label) = (unsafe { crate::platform::native_webview::label(webview) }) else {
            return;
        };
        CLOSES.with_borrow_mut(|closes| closes.settle(&label, true));
    }));
}

/// Whether tab `label` may close, asking its page first. A tab with no page
/// open closes.
pub async fn may_close(app: &tauri::AppHandle, label: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;

        let Some(webview) = app.get_webview(label) else {
            return true;
        };
        let (done, mut answer) = tokio::sync::oneshot::channel();
        let tab = label.to_owned();
        let tried = webview.with_webview(move |webview| {
            if crate::system::page_dialogs::leave_waiting(&tab) {
                return done.settle(false);
            }

            // SAFETY: `with_webview` runs on the main thread with the live
            // WKWebView, which Wis never suspends.
            if unsafe { crate::platform::native_webview::try_close(webview.inner()) } {
                done.settle(true);
            } else {
                CLOSES.with_borrow_mut(|closes| closes.wait(&tab, done));
            }
        });
        if tried.is_err() {
            return true;
        }
        if let Ok(answer) = tokio::time::timeout(FALLBACK, &mut answer).await {
            return answer.unwrap_or(true);
        }

        let tab = label.to_owned();
        let give_up = move || CLOSES.with_borrow_mut(|closes| closes.give_up(&tab));
        if app.run_on_main_thread(give_up).is_err() {
            return true;
        }

        answer.await.unwrap_or(true)
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, label);
        true
    }
}

/// On the main thread.
pub(crate) fn asking(label: &str) -> bool {
    #[cfg(target_os = "macos")]
    return CLOSES.with_borrow_mut(|closes| closes.asking(label));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = label;
        false
    }
}

/// On the main thread.
pub(crate) fn kept(label: &str) -> bool {
    #[cfg(target_os = "macos")]
    return CLOSES.with_borrow_mut(|closes| {
        let waiting = closes.tabs.contains_key(label);
        closes.settle(label, false);
        waiting
    });
    #[cfg(not(target_os = "macos"))]
    {
        let _ = label;
        false
    }
}

/// On the main thread.
pub(crate) fn forget(label: &str) {
    #[cfg(target_os = "macos")]
    CLOSES.with_borrow_mut(|closes| closes.settle(label, true));
    #[cfg(not(target_os = "macos"))]
    let _ = label;
}

/// At quit, on the main thread.
pub(crate) fn settle_all() {
    #[cfg(target_os = "macos")]
    CLOSES.with_borrow_mut(Closes::settle_all);
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    /// Records each answer.
    struct Fake(Rc<RefCell<Vec<bool>>>);

    impl Settle for Fake {
        fn settle(self, close: bool) {
            self.0.borrow_mut().push(close);
        }
    }

    fn fake() -> (Fake, Rc<RefCell<Vec<bool>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        (Fake(log.clone()), log)
    }

    #[test]
    fn a_close_waits_until_its_page_answers() {
        let mut closes = Closes::default();
        let (done, log) = fake();
        closes.wait("tab-a", done);
        assert!(log.borrow().is_empty());
        closes.settle("tab-b", true);
        assert!(log.borrow().is_empty());
        closes.settle("tab-a", false);
        assert_eq!(*log.borrow(), [false]);
        closes.settle("tab-a", true);
        assert_eq!(*log.borrow(), [false]);
    }

    #[test]
    fn closing_a_waiting_tab_again_is_declined() {
        let mut closes = Closes::default();
        let (first, first_log) = fake();
        let (second, second_log) = fake();
        closes.wait("tab-a", first);
        closes.wait("tab-a", second);
        assert_eq!(*second_log.borrow(), [false]);
        closes.settle("tab-a", true);
        assert_eq!(*first_log.borrow(), [true]);
    }

    #[test]
    fn only_a_waiting_close_counts_as_asking() {
        let mut closes = Closes::default();
        let (done, _log) = fake();
        assert!(!closes.asking("tab-a"));
        closes.wait("tab-a", done);
        assert!(closes.asking("tab-a"));
    }

    #[test]
    fn quitting_keeps_every_waiting_tab() {
        let mut closes = Closes::default();
        let (a, a_log) = fake();
        let (b, b_log) = fake();
        closes.wait("tab-a", a);
        closes.wait("tab-b", b);
        closes.settle_all();
        assert_eq!(*a_log.borrow(), [false]);
        assert_eq!(*b_log.borrow(), [false]);
        assert!(!closes.asking("tab-a"));
    }

    #[test]
    fn an_unanswered_close_goes_ahead_unless_its_page_asks() {
        let mut closes = Closes::default();
        let (quiet, quiet_log) = fake();
        let (asking, asking_log) = fake();
        closes.wait("tab-a", quiet);
        closes.wait("tab-b", asking);
        closes.asking("tab-b");
        closes.give_up("tab-a");
        closes.give_up("tab-b");
        assert_eq!(*quiet_log.borrow(), [true]);
        assert!(asking_log.borrow().is_empty());
    }
}
