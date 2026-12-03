//! Asking a page before its tab closes (macOS). `_tryClose` runs the page's
//! `beforeunload`, which asks through the leave card (`page_dialogs`); WebKit
//! then calls `webViewDidClose:` once the page may close, and  nothing when
//! the user stays.

#[cfg(any(target_os = "macos", test))]
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// WebKit closes a page that has not answered `_tryClose` within 50 ms
/// without asking it; a close WebKit reports later did not hear the page.
const DEADLINE: Duration = Duration::from_millis(45);

/// How long a close waits on a page that never answers.
const HUNG: Duration = Duration::from_secs(3);

pub(crate) trait Settle {
    fn settle(self, close: bool);
}

/// The window whose chrome shows a close's leave card, and whether it may
/// bring the tab forward to ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Route {
    pub window: String,
    pub bring: bool,
}

/// A tab in window `own` asks in the window showing its workspace, except
/// that a closing window asks over its own content.
pub(crate) fn route(own: &str, own_closing: bool, showing: Option<&str>) -> Route {
    match showing {
        Some(window) if own_closing && window != own => Route {
            window: own.to_owned(),
            bring: false,
        },
        Some(window) => Route {
            window: window.to_owned(),
            bring: true,
        },
        None => Route {
            window: own.to_owned(),
            bring: true,
        },
    }
}

struct Pending<S> {
    done: S,
    route: Route,
    asked: bool,
    left: bool,
    id: u64,
    since: Instant,
}

/// Closes waiting on their page, by tab label.
pub(crate) struct Closes<S> {
    tabs: HashMap<String, Pending<S>>,
    next: u64,
}

impl<S> Default for Closes<S> {
    fn default() -> Self {
        Self {
            tabs: HashMap::new(),
            next: 1,
        }
    }
}

impl<S: Settle> Closes<S> {
    pub fn holds(&self, label: &str) -> bool {
        self.tabs.contains_key(label)
    }

    /// Waits on `label`'s page from `now`, with the close's id. A second close
    /// of a tab already waiting is declined.
    pub fn wait(&mut self, label: &str, done: S, route: Route, now: Instant) -> Option<u64> {
        if self.holds(label) {
            done.settle(false);
            return None;
        }
        let id = self.next;
        self.next += 1;
        let pending = Pending {
            done,
            route,
            asked: false,
            left: false,
            id,
            since: now,
        };
        self.tabs.insert(label.to_owned(), pending);
        Some(id)
    }

    /// Where `label`'s waiting close shows its card.
    pub fn route(&self, label: &str) -> Option<Route> {
        self.tabs.get(label).map(|pending| pending.route.clone())
    }

    /// Marks `label`'s close as asking.
    pub fn asking(&mut self, label: &str) {
        if let Some(pending) = self.tabs.get_mut(label) {
            pending.asked = true;
        }
    }

    /// WebKit closed the page at `now`.
    pub fn closed(&mut self, label: &str, now: Instant) {
        let heard =
            |pending: &Pending<S>| pending.asked || now.duration_since(pending.since) < DEADLINE;
        if self.tabs.get(label).is_some_and(heard) {
            self.settle(label, true);
        }
    }

    /// The page finished with close `id`, without asking or after Leave.
    pub fn answered(&mut self, label: &str, id: u64) {
        if self
            .tabs
            .get(label)
            .is_some_and(|pending| pending.id == id && (!pending.asked || pending.left))
        {
            self.settle(label, true);
        }
    }

    pub fn settle(&mut self, label: &str, close: bool) {
        if let Some(pending) = self.tabs.remove(label) {
            pending.done.settle(close);
        }
    }

    pub fn left(&mut self, label: &str) {
        if let Some(pending) = self.tabs.get_mut(label).filter(|pending| pending.asked) {
            pending.left = true;
        }
    }

    /// Goes ahead at `now` with a close the user left on its card, or whose
    /// page never answered.
    pub fn give_up(&mut self, label: &str, now: Instant) {
        let gone = |pending: &Pending<S>| {
            pending.left || (!pending.asked && now.duration_since(pending.since) >= HUNG)
        };
        if self.tabs.get(label).is_some_and(gone) {
            self.settle(label, true);
        }
    }

    pub fn withdraw(&mut self, label: &str) {
        if self
            .tabs
            .get(label)
            .is_some_and(|pending| pending.asked && !pending.left)
        {
            self.settle(label, false);
        }
    }

    fn settle_all(&mut self) {
        for (_, pending) in self.tabs.drain() {
            pending.done.settle(false);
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

/// How often a waiting close is looked at again.
#[cfg(target_os = "macos")]
const RECHECK: Duration = Duration::from_secs(1);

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
        CLOSES.with_borrow_mut(|closes| closes.closed(&label, Instant::now()));
    }));
}

/// Whether tab `label` may close, asking its page first. A tab with no page
/// open closes.
pub async fn may_close(app: &tauri::AppHandle, label: &str) -> bool {
    may_close_with(app, label, false).await
}

/// [`may_close`], for a tab of a window whose close asks its pages when
/// `closing_window`.
pub(crate) async fn may_close_with(
    app: &tauri::AppHandle,
    label: &str,
    closing_window: bool,
) -> bool {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;

        let Some(webview) = app.get_webview(label) else {
            return true;
        };
        let route = route_for(app, &webview, closing_window).await;
        let (done, mut answer) = tokio::sync::oneshot::channel();
        let (tab, revealing, checking) = (label.to_owned(), app.clone(), webview.clone());
        let tried = webview.with_webview(move |webview| {
            if let Some(shown_in) = crate::system::page_dialogs::leave_waiting(&tab) {
                let bring = route.bring && route.window == shown_in;
                crate::system::page_dialogs::reveal(&revealing, &shown_in, &tab, bring);
                return done.settle(false);
            }
            if CLOSES.with_borrow(|closes| closes.holds(&tab)) {
                return done.settle(false);
            }
            if crate::system::page_dialogs::dialog_waiting(&tab) {
                return done.settle(true);
            }

            let tried_at = Instant::now();
            // SAFETY: `with_webview` runs on the main thread with the live
            // WKWebView, which Wis never suspends.
            if unsafe { crate::platform::native_webview::try_close(webview.inner()) } {
                return done.settle(true);
            }
            let waiting = CLOSES.with_borrow_mut(|closes| closes.wait(&tab, done, route, tried_at));
            if let Some(id) = waiting {
                hear_when_done(&checking, tab, id);
            }
        });
        if tried.is_err() {
            return true;
        }
        loop {
            if let Ok(answer) = tokio::time::timeout(RECHECK, &mut answer).await {
                return answer.unwrap_or(true);
            }
            let tab = label.to_owned();
            let give_up =
                move || CLOSES.with_borrow_mut(|closes| closes.give_up(&tab, Instant::now()));
            if app.run_on_main_thread(give_up).is_err() {
                return true;
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, label, closing_window);
        true
    }
}

/// Hears the page finish close `id`: a script sent after `_tryClose` is
/// answered once the page has run `beforeunload`, and after its card if it
/// asked. On the main thread.
#[cfg(target_os = "macos")]
fn hear_when_done(webview: &tauri::Webview, label: String, id: u64) {
    let answered = move |_: String| CLOSES.with_borrow_mut(|closes| closes.answered(&label, id));
    if let Err(err) = webview.eval_with_callback("0", answered) {
        log::debug!("a close will wait for its page: {err}");
    }
}

#[cfg(target_os = "macos")]
async fn route_for(app: &tauri::AppHandle, webview: &tauri::Webview, closing: bool) -> Route {
    use tauri::Manager;

    let own = webview.window().label().to_owned();
    let state = app.state::<crate::state::AppState>();
    let workspace = match crate::tabs::busy::tab_of_label(webview.label()) {
        Some(id) => state
            .browser
            .lock()
            .await
            .tab(id)
            .ok()
            .map(|tab| tab.workspace_id),
        None => None,
    };
    let live = crate::chrome::multi_window::is_live(app);
    let showing = workspace.and_then(|id| state.window_for_workspace(id, live));
    route(&own, closing, showing.as_deref())
}

/// On the main thread: where tab `label`'s close shows its card, for a close
/// waiting on its page.
pub(crate) fn card_route(label: &str) -> Option<Route> {
    #[cfg(target_os = "macos")]
    return CLOSES.with_borrow(|closes| closes.route(label));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = label;
        None
    }
}

/// On the main thread, once tab `label`'s card for its close is up.
pub(crate) fn asking(label: &str) {
    #[cfg(target_os = "macos")]
    CLOSES.with_borrow_mut(|closes| closes.asking(label));
    #[cfg(not(target_os = "macos"))]
    let _ = label;
}

/// On the main thread.
pub(crate) fn kept(label: &str) -> bool {
    #[cfg(target_os = "macos")]
    return CLOSES.with_borrow_mut(|closes| {
        let waiting = closes.holds(label);
        closes.settle(label, false);
        waiting
    });
    #[cfg(not(target_os = "macos"))]
    {
        let _ = label;
        false
    }
}

/// On the main thread, as the user chooses Leave on tab `label`'s card.
pub(crate) fn left(label: &str) {
    #[cfg(target_os = "macos")]
    CLOSES.with_borrow_mut(|closes| closes.left(label));
    #[cfg(not(target_os = "macos"))]
    let _ = label;
}

/// On the main thread, as tab `label` navigates.
pub(crate) fn withdrawn(label: &str) {
    #[cfg(target_os = "macos")]
    CLOSES.with_borrow_mut(|closes| closes.withdraw(label));
    #[cfg(not(target_os = "macos"))]
    let _ = label;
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

    fn main() -> Route {
        Route {
            window: "main".into(),
            bring: true,
        }
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_close_waits_until_its_page_answers() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (done, log) = fake();
        closes.wait("tab-a", done, main(), t0);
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
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (first, first_log) = fake();
        let (second, second_log) = fake();
        assert!(!closes.holds("tab-a"));
        assert!(closes.wait("tab-a", first, main(), t0).is_some());
        assert!(closes.holds("tab-a"));
        assert_eq!(closes.wait("tab-a", second, main(), t0), None);
        assert_eq!(*second_log.borrow(), [false]);
        closes.settle("tab-a", true);
        assert_eq!(*first_log.borrow(), [true]);
        assert!(!closes.holds("tab-a"));
    }

    #[test]
    fn a_waiting_close_names_the_window_its_card_goes_to() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (done, _log) = fake();
        assert_eq!(closes.route("tab-a"), None);
        let route = Route {
            window: "win-2".into(),
            bring: false,
        };
        closes.wait("tab-a", done, route.clone(), t0);
        assert_eq!(closes.route("tab-a"), Some(route));
    }

    #[test]
    fn quitting_keeps_every_waiting_tab() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (a, a_log) = fake();
        let (b, b_log) = fake();
        closes.wait("tab-a", a, main(), t0);
        closes.wait("tab-b", b, main(), t0);
        closes.settle_all();
        assert_eq!(*a_log.borrow(), [false]);
        assert_eq!(*b_log.borrow(), [false]);
        assert!(!closes.holds("tab-a"));
    }

    #[test]
    fn webkit_closing_in_time_means_the_page_agreed() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (done, log) = fake();
        closes.wait("tab-a", done, main(), t0);
        closes.closed("tab-a", t0 + ms(5));
        assert_eq!(*log.borrow(), [true]);
    }

    #[test]
    fn webkit_closing_late_waits_to_hear_from_the_page() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (quiet, quiet_log) = fake();
        let (asking, asking_log) = fake();
        let quiet_id = closes.wait("tab-a", quiet, main(), t0).unwrap();
        let asking_id = closes.wait("tab-b", asking, main(), t0).unwrap();
        closes.closed("tab-a", t0 + ms(60));
        closes.closed("tab-b", t0 + ms(60));
        assert!(quiet_log.borrow().is_empty());
        assert!(asking_log.borrow().is_empty());

        closes.answered("tab-a", quiet_id + 100);
        assert!(quiet_log.borrow().is_empty());
        closes.answered("tab-a", quiet_id);
        assert_eq!(*quiet_log.borrow(), [true]);

        closes.asking("tab-b");
        closes.answered("tab-b", asking_id);
        assert!(asking_log.borrow().is_empty());
    }

    #[test]
    fn a_close_the_user_left_goes_ahead_once_webkit_reports_it() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (done, log) = fake();
        closes.wait("tab-a", done, main(), t0);
        closes.asking("tab-a");
        closes.closed("tab-a", t0 + ms(4000));
        assert_eq!(*log.borrow(), [true]);
    }

    #[test]
    fn leave_on_a_late_card_closes_once_the_page_has_answered() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (stayed, stayed_log) = fake();
        let (left, left_log) = fake();
        let stayed_id = closes.wait("tab-a", stayed, main(), t0).unwrap();
        let left_id = closes.wait("tab-b", left, main(), t0).unwrap();
        closes.asking("tab-a");
        closes.asking("tab-b");
        closes.left("tab-b");
        closes.answered("tab-a", stayed_id);
        closes.answered("tab-b", left_id);
        assert!(stayed_log.borrow().is_empty());
        assert_eq!(*left_log.borrow(), [true]);
    }

    #[test]
    fn a_page_that_never_answers_lets_the_close_go_ahead_in_the_end() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (quiet, quiet_log) = fake();
        let (asking, asking_log) = fake();
        closes.wait("tab-a", quiet, main(), t0);
        closes.wait("tab-b", asking, main(), t0);
        closes.asking("tab-b");
        closes.give_up("tab-a", t0 + ms(1000));
        assert!(quiet_log.borrow().is_empty());
        closes.give_up("tab-a", t0 + HUNG);
        closes.give_up("tab-b", t0 + HUNG);
        assert_eq!(*quiet_log.borrow(), [true]);
        assert!(asking_log.borrow().is_empty());
    }

    #[test]
    fn a_card_withdrawn_unanswered_keeps_the_tab() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (asked, asked_log) = fake();
        let (quiet, quiet_log) = fake();
        closes.wait("tab-a", asked, main(), t0);
        closes.wait("tab-b", quiet, main(), t0);
        closes.asking("tab-a");
        closes.withdraw("tab-a");
        closes.withdraw("tab-b");
        assert_eq!(*asked_log.borrow(), [false]);
        assert!(quiet_log.borrow().is_empty());
        closes.settle("tab-b", true);
        assert_eq!(*quiet_log.borrow(), [true]);
    }

    #[test]
    fn a_close_left_on_its_card_goes_ahead_when_webkit_is_silent() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (done, log) = fake();
        closes.wait("tab-a", done, main(), t0);
        closes.asking("tab-a");
        closes.give_up("tab-a", t0 + HUNG);
        assert!(log.borrow().is_empty());
        closes.left("tab-a");
        closes.withdraw("tab-a");
        assert!(log.borrow().is_empty());
        closes.give_up("tab-a", t0 + ms(10));
        assert_eq!(*log.borrow(), [true]);
    }

    #[test]
    fn leave_counts_only_for_a_close_that_asked() {
        let (mut closes, t0) = (Closes::default(), Instant::now());
        let (done, log) = fake();
        closes.wait("tab-a", done, main(), t0);
        closes.left("tab-a");
        closes.asking("tab-a");
        closes.give_up("tab-a", t0 + HUNG);
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn a_tab_asks_where_its_workspace_is_shown() {
        let at = |window: &str, bring| Route {
            window: window.into(),
            bring,
        };
        assert_eq!(route("main", false, Some("main")), at("main", true));
        assert_eq!(route("main", false, None), at("main", true));
        assert_eq!(route("main", false, Some("win-2")), at("win-2", true));
    }

    #[test]
    fn a_closing_window_asks_over_its_own_content() {
        let at = |window: &str, bring| Route {
            window: window.into(),
            bring,
        };
        assert_eq!(route("main", true, Some("main")), at("main", true));
        assert_eq!(route("main", true, None), at("main", true));
        assert_eq!(route("main", true, Some("win-2")), at("main", false));
    }
}
