//! Page dialogs on macOS: a tab's `alert`, `confirm` and `prompt`, and a page
//! asking before it is left. wry hands each to [`install`]'s hook on the main
//! thread, where its reply waits until the dialog card answers through
//! [`page_dialog_respond`]. Closing or navigating the tab, or quitting, gives
//! what waits the engine's default. Windows and Linux show their engines' own
//! dialogs.

#[cfg(any(target_os = "macos", test))]
use std::cell::RefCell;
use std::collections::HashMap;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use wis_core::{WisError, WisResult};

/// Event that raises a dialog card in `window`.
const REQUEST_EVENT: &str = "wis-page-dialog-request";
/// Event that withdraws a card whose page went away.
const DISMISS_EVENT: &str = "wis-page-dialog-dismiss";
/// A tab whose leave card waits out of view: [`RevealRequest`].
const REVEAL_EVENT: &str = "wis-page-dialog-reveal";

const MAX_PER_TAB: usize = 4;
const MAX_WAITING: usize = 32;
const MAX_MESSAGE: usize = 4000;
const MAX_ANSWER: usize = 65_536;

/// An engine's answer to one dialog. Dropping it unanswered gives the
/// engine's default: as Cancel, except that a page asking to be left is left.
pub(crate) trait Answer {
    fn accept(self, text: &str);
    fn cancel(self);
}

/// A dialog [`Waiting::add`] holds.
#[derive(Debug)]
pub(crate) struct Waits {
    pub id: u64,
    pub offer_stop: bool,
}

/// A tab's page since it started loading.
#[derive(Default)]
struct Page {
    opened: u32,
    stopped: bool,
}

pub(crate) struct Held<R> {
    pub id: u64,
    pub tab: String,
    /// The window whose chrome shows the card.
    window: String,
    /// The page asks before it is left.
    pub leave: bool,
    pub reply: R,
}

/// Dialogs waiting for the card, in the order they came.
pub(crate) struct Waiting<R> {
    next_id: u64,
    dialogs: Vec<Held<R>>,
    pages: HashMap<String, Page>,
}

impl<R> Default for Waiting<R> {
    fn default() -> Self {
        Self {
            next_id: 1,
            dialogs: Vec::new(),
            pages: HashMap::new(),
        }
    }
}

impl<R> Waiting<R> {
    /// Holds `reply` for the tab `label`, or hands it back when its page
    /// stopped dialogs or too many wait.
    pub fn add(&mut self, label: &str, window: &str, reply: R) -> Result<Waits, R> {
        self.hold(label, window, false, reply)
    }

    /// As [`add`](Self::add), for a page asking before it is left, which does
    /// not count as one of its dialogs.
    pub fn add_leave(&mut self, label: &str, window: &str, reply: R) -> Result<Waits, R> {
        self.hold(label, window, true, reply)
    }

    fn hold(&mut self, label: &str, window: &str, leave: bool, reply: R) -> Result<Waits, R> {
        let stopped = self.pages.get(label).is_some_and(|page| page.stopped);
        let on_tab = self.dialogs.iter().filter(|held| held.tab == label).count();
        if stopped || on_tab >= MAX_PER_TAB || self.dialogs.len() >= MAX_WAITING {
            return Err(reply);
        }

        let offer_stop = !leave && {
            let page = self.pages.entry(label.to_owned()).or_default();
            page.opened = page.opened.saturating_add(1);
            page.opened >= 2
        };
        let id = self.next_id;
        self.next_id += 1;
        let (tab, window) = (label.to_owned(), window.to_owned());
        self.dialogs.push(Held {
            id,
            tab,
            window,
            leave,
            reply,
        });
        Ok(Waits { id, offer_stop })
    }

    /// The window showing tab `label`'s page asking before it is left.
    pub fn leave_window(&self, label: &str) -> Option<String> {
        self.dialogs
            .iter()
            .find(|held| held.leave && held.tab == label)
            .map(|held| held.window.clone())
    }

    /// Whether tab `label`'s page waits on an alert, confirm or prompt.
    pub fn has_dialog(&self, label: &str) -> bool {
        self.dialogs
            .iter()
            .any(|held| !held.leave && held.tab == label)
    }

    /// Takes the dialogs whose card is in `window`.
    pub fn take_window(&mut self, window: &str) -> Vec<Held<R>> {
        let (gone, kept) = std::mem::take(&mut self.dialogs)
            .into_iter()
            .partition(|held| held.window == window);
        self.dialogs = kept;
        gone
    }

    /// The tab of dialog `id`, when it is a page asking before it is left.
    pub fn leave_tab(&self, id: u64) -> Option<String> {
        self.dialogs
            .iter()
            .find(|held| held.id == id && held.leave)
            .map(|held| held.tab.clone())
    }

    /// Stops dialogs from the page dialog `id` came from, and takes the
    /// others it has waiting.
    pub fn stop_page_of(&mut self, id: u64) -> Vec<(u64, R)> {
        let Some(label) = self
            .dialogs
            .iter()
            .find(|held| held.id == id)
            .map(|held| held.tab.clone())
        else {
            return Vec::new();
        };
        self.pages.entry(label.clone()).or_default().stopped = true;
        let (gone, kept) = std::mem::take(&mut self.dialogs)
            .into_iter()
            .partition(|held| held.tab == label && held.id != id);
        self.dialogs = kept;
        gone.into_iter().map(|held| (held.id, held.reply)).collect()
    }

    pub fn take(&mut self, id: u64) -> Option<R> {
        let at = self.dialogs.iter().position(|held| held.id == id)?;
        Some(self.dialogs.remove(at).reply)
    }

    /// Takes a tab's dialogs and forgets its page.
    pub fn take_label(&mut self, label: &str) -> Vec<(u64, R)> {
        self.pages.remove(label);
        let (gone, kept) = std::mem::take(&mut self.dialogs)
            .into_iter()
            .partition(|held| held.tab == label);
        self.dialogs = kept;
        gone.into_iter().map(|held| (held.id, held.reply)).collect()
    }
}

/// `text`, cut to `max` characters.
fn clipped(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

/// A prompt's default text, whole up to the longest answer.
fn kept_default(text: String) -> String {
    if text.chars().count() <= MAX_ANSWER {
        return text;
    }
    text.chars().take(MAX_ANSWER).collect()
}

/// What the card names: the asking frame's host, and whether that frame
/// belongs to another site than the page. A frame with no host counts
/// as another site.
fn asker(page_url: Option<&str>, host: &str, main_frame: bool) -> (Option<String>, bool) {
    if host.is_empty() {
        return (None, !main_frame);
    }
    let embedded = !main_frame && !super::http_auth::same_host(page_url, host);
    (Some(host.to_owned()), embedded)
}

/// A prompt's answer, or why it cannot be sent.
fn checked_answer(text: Option<String>) -> WisResult<Option<String>> {
    if text
        .as_ref()
        .is_some_and(|text| text.chars().count() > MAX_ANSWER)
    {
        return Err(WisError::InvalidInput {
            message: "that answer is too long".into(),
        });
    }
    Ok(text)
}

/// The card shown in `window` for one dialog.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PageDialogRequest {
    request_id: u64,
    window: String,
    /// The tab's webview label.
    tab: String,
    kind: &'static str,
    message: String,
    default_text: Option<String>,
    /// The asking frame's host; `None` for a frame without one.
    host: Option<String>,
    /// A frame from another site asked.
    embedded: bool,
    /// The page's second dialog or later.
    offer_stop: bool,
    /// A page asking to be left as its tab closes.
    closing: bool,
    /// The chrome may bring the closing tab forward to ask.
    bring: bool,
}

/// A tab whose page asks to be left, to show in `window`.
#[derive(Clone, Serialize)]
struct RevealRequest<'a> {
    window: &'a str,
    tab: &'a str,
    bring: bool,
}

#[cfg(target_os = "macos")]
type Reply = wry::DialogReply;

#[cfg(target_os = "macos")]
impl Answer for wry::DialogReply {
    fn accept(self, text: &str) {
        wry::DialogReply::accept(self, text);
    }

    fn cancel(self) {
        wry::DialogReply::cancel(self);
    }
}

#[cfg(target_os = "macos")]
thread_local! {
    /// Main thread only.
    static WAITING: RefCell<Waiting<Reply>> = RefCell::new(Waiting::default());
}

/// Routes WebKit's page dialogs to the card.
#[cfg(target_os = "macos")]
pub fn install(app: AppHandle) {
    wry::set_page_dialog_hook(Box::new(move |dialog, reply| {
        // SAFETY: wry calls the hook on the main thread with a live WKWebView.
        let Some(label) = (unsafe { crate::platform::native_webview::label(dialog.webview) })
        else {
            return drop(reply);
        };
        // SAFETY: as above. Only a committed document runs script.
        let page = unsafe { crate::platform::native_webview::committed_url(dialog.webview) };
        offer(&app, label, page.as_deref(), dialog, reply);
    }));
}

/// On the main thread: raises the card for `dialog`, or gives the engine's
/// default where this webview may not show one.
#[cfg(target_os = "macos")]
fn offer(
    app: &AppHandle,
    label: String,
    page: Option<&str>,
    dialog: wry::PageDialog,
    reply: Reply,
) {
    use tauri::Manager;

    use super::http_auth::{prompts_for, shows_cards};

    let window = app
        .webviews()
        .get(&label)
        .map(|webview| webview.window().label().to_string())
        .filter(|window| prompts_for(&label) && shows_cards(window));
    let Some(window) = window else {
        return drop(reply);
    };
    let leave = dialog.kind == wry::PageDialogKind::Leave;
    let route = if leave {
        super::page_close::card_route(&label).filter(|route| shows_cards(&route.window))
    } else {
        None
    };
    let closing = route.is_some();
    let bring = route.as_ref().is_some_and(|route| route.bring);
    let window = route.map_or(window, |route| route.window);
    let added = WAITING.with_borrow_mut(|waiting| {
        if leave {
            waiting.add_leave(&label, &window, reply)
        } else {
            waiting.add(&label, &window, reply)
        }
    });
    let Waits {
        id: request_id,
        offer_stop,
    } = match added {
        Ok(waits) => waits,
        Err(reply) => return drop(reply),
    };
    let (host, embedded) = asker(page, &dialog.host, dialog.main_frame);
    let closing_tab = closing.then(|| label.clone());
    let request = PageDialogRequest {
        request_id,
        window,
        tab: label,
        kind: match dialog.kind {
            wry::PageDialogKind::Alert => "alert",
            wry::PageDialogKind::Confirm => "confirm",
            wry::PageDialogKind::Prompt => "prompt",
            wry::PageDialogKind::Leave => "leave",
        },
        message: if leave {
            String::new()
        } else {
            clipped(&dialog.message, MAX_MESSAGE)
        },
        default_text: dialog.default_text.map(kept_default),
        host,
        embedded,
        offer_stop,
        closing,
        bring,
    };
    if let Err(err) = app.emit(REQUEST_EVENT, request) {
        log::warn!("page dialog {request_id} not shown: {err}");
        drop(WAITING.with_borrow_mut(|waiting| waiting.take(request_id)));
        dismiss(app, request_id);
    } else if let Some(label) = closing_tab {
        super::page_close::asking(&label);
    }
}

/// The window showing tab `label`'s page asking before it is left, on the
/// main thread.
pub(crate) fn leave_waiting(label: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    return WAITING.with_borrow(|waiting| waiting.leave_window(label));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = label;
        None
    }
}

/// Whether tab `label`'s page waits on an alert, confirm or prompt, which
/// keeps it from running `beforeunload`, on the main thread.
pub(crate) fn dialog_waiting(label: &str) -> bool {
    #[cfg(target_os = "macos")]
    return WAITING.with_borrow(|waiting| waiting.has_dialog(label));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = label;
        false
    }
}

/// As `window` closes, on the main thread.
pub(crate) fn window_gone(app: &AppHandle, window: &str) {
    #[cfg(target_os = "macos")]
    for held in WAITING.with_borrow_mut(|waiting| waiting.take_window(window)) {
        if held.leave {
            settle(held.reply, false, None);
            if !super::page_close::kept(&held.tab) {
                kept_page(app, &held.tab);
            }
        } else {
            drop(held.reply);
        }
        dismiss(app, held.id);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, window);
}

/// Brings tab `label`'s waiting leave card into view in `window`.
pub(crate) fn reveal(app: &AppHandle, window: &str, label: &str, bring: bool) {
    let request = RevealRequest {
        window,
        tab: label,
        bring,
    };
    if let Err(err) = app.emit(REVEAL_EVENT, request) {
        log::warn!("leave card for {label} not brought forward: {err}");
    }
}

fn dismiss(app: &AppHandle, request_id: u64) {
    if let Err(err) = app.emit(DISMISS_EVENT, request_id) {
        log::warn!("page dialog {request_id} not withdrawn: {err}");
    }
}

fn settle<R: Answer>(reply: R, accepted: bool, text: Option<&str>) {
    if accepted {
        reply.accept(text.unwrap_or_default());
    } else {
        reply.cancel();
    }
}

/// At quit, on the main thread. Cancels every waiting dialog while WebKit can
/// still take the answer.
pub fn cancel_all() {
    #[cfg(target_os = "macos")]
    drop(WAITING.with_borrow_mut(std::mem::take));
}

/// For a tab being torn down or navigating, on the main thread. Cancels its
/// dialogs and withdraws their cards.
pub fn forget(app: &AppHandle, label: &str) {
    #[cfg(target_os = "macos")]
    for (request_id, reply) in WAITING.with_borrow_mut(|waiting| waiting.take_label(label)) {
        drop(reply);
        dismiss(app, request_id);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, label);
}

#[cfg(target_os = "macos")]
fn kept_page(app: &AppHandle, label: &str) {
    use tauri::Manager;

    use crate::platform::native_webview;

    let (Some(webview), Some(id)) = (
        app.get_webview(label),
        crate::tabs::busy::tab_of_label(label),
    ) else {
        return;
    };
    let app = app.clone();
    let read = webview.with_webview(move |webview| {
        // SAFETY: `with_webview` runs on the main thread with the live WKWebView.
        let (url, title) = unsafe {
            (
                native_webview::committed_url(webview.inner()),
                native_webview::title(webview.inner()),
            )
        };
        let Some(url) = url else {
            return;
        };
        tauri::async_runtime::spawn(async move {
            let state = app.state::<crate::state::AppState>();
            let set_back = crate::commands::mutate_unit(&app, &state, |s| {
                let s = s.with_tab_url_synced(id, &url)?;
                match title {
                    Some(title) => s.with_tab_title(id, title),
                    None => Ok(s),
                }
            })
            .await;
            if let Err(err) = set_back {
                log::warn!("tab not set back after staying on its page: {err}");
            }
        });
    });
    if let Err(err) = read {
        log::warn!("tab not set back after staying on its page: {err}");
    }
}

#[tauri::command]
pub async fn page_dialog_respond(
    app: AppHandle,
    request_id: u64,
    accepted: bool,
    text: Option<String>,
    stop_page: bool,
) -> WisResult<()> {
    let text = checked_answer(text)?;
    #[cfg(target_os = "macos")]
    {
        let main = app.clone();
        let reply = move || {
            let (reply, others, leave) = WAITING.with_borrow_mut(|waiting| {
                let leave = waiting.leave_tab(request_id);
                let others = if stop_page {
                    waiting.stop_page_of(request_id)
                } else {
                    Vec::new()
                };
                (waiting.take(request_id), others, leave)
            });
            if let Some(reply) = reply {
                settle(reply, accepted, text.as_deref());
            }
            for (id, other) in others {
                drop(other);
                dismiss(&main, id);
            }
            match leave {
                Some(label) if accepted => super::page_close::left(&label),
                Some(label) if !super::page_close::kept(&label) => kept_page(&main, &label),
                _ => {}
            }
        };
        app.run_on_main_thread(reply)
            .map_err(|err| WisError::InvalidInput {
                message: format!("run_on_main_thread: {err}"),
            })
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, request_id, accepted, text, stop_page);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    /// Records how it was answered.
    struct Fake(Rc<RefCell<Vec<String>>>);

    impl Answer for Fake {
        fn accept(self, text: &str) {
            self.0.borrow_mut().push(format!("ok:{text}"));
        }

        fn cancel(self) {
            self.0.borrow_mut().push("cancel".into());
        }
    }

    #[test]
    fn a_dialog_is_answered_once_by_its_id() {
        let mut waiting = Waiting::default();
        let first = waiting.add("tab-a", "main", "first").ok().unwrap().id;
        let second = waiting.add("tab-b", "main", "second").ok().unwrap().id;
        assert_ne!(first, second);
        assert_eq!(waiting.take(second), Some("second"));
        assert_eq!(waiting.take(second), None);
        assert_eq!(waiting.take(first), Some("first"));
    }

    #[test]
    fn a_closing_tab_takes_only_its_own_dialogs() {
        let mut waiting = Waiting::default();
        let a = waiting.add("tab-a", "main", "a1").ok().unwrap().id;
        let b = waiting.add("tab-b", "main", "b1").ok().unwrap().id;
        let a2 = waiting.add("tab-a", "main", "a2").ok().unwrap().id;
        assert_eq!(waiting.take_label("tab-a"), vec![(a, "a1"), (a2, "a2")]);
        assert_eq!(waiting.take(b), Some("b1"));
        assert!(waiting.take_label("tab-a").is_empty());
    }

    #[test]
    fn one_tab_cannot_stack_endless_dialogs_or_crowd_out_others() {
        let mut waiting = Waiting::default();
        for _ in 0..MAX_PER_TAB {
            assert!(waiting.add("tab-a", "main", ()).is_ok());
        }
        assert!(waiting.add("tab-a", "main", ()).is_err());
        for i in 0..(MAX_WAITING - MAX_PER_TAB) {
            assert!(waiting.add(&format!("tab-{i}"), "main", ()).is_ok());
        }
        assert!(waiting.add("tab-last", "main", ()).is_err());
    }

    #[test]
    fn a_page_s_second_dialog_offers_to_stop_them() {
        let mut waiting = Waiting::default();
        let first = waiting.add("tab-a", "main", ()).ok().unwrap();
        assert!(!first.offer_stop);
        waiting.take(first.id);
        assert!(waiting.add("tab-a", "main", ()).ok().unwrap().offer_stop);
        assert!(!waiting.add("tab-b", "main", ()).ok().unwrap().offer_stop);
    }

    #[test]
    fn a_stopped_page_s_dialogs_are_answered_at_once() {
        let mut waiting = Waiting::default();
        let first = waiting.add("tab-a", "main", "a1").ok().unwrap().id;
        let second = waiting.add("tab-a", "main", "a2").ok().unwrap().id;
        let other = waiting.add("tab-b", "main", "b1").ok().unwrap().id;
        assert_eq!(waiting.stop_page_of(second), vec![(first, "a1")]);
        assert_eq!(waiting.take(second), Some("a2"));
        assert_eq!(waiting.add("tab-a", "main", "a3").err(), Some("a3"));
        assert_eq!(waiting.take(other), Some("b1"));
        assert!(waiting.add("tab-b", "main", "b2").is_ok());
    }

    #[test]
    fn a_new_page_in_the_tab_starts_afresh() {
        let mut waiting = Waiting::default();
        let first = waiting.add("tab-a", "main", ()).ok().unwrap().id;
        let second = waiting.add("tab-a", "main", ()).ok().unwrap().id;
        waiting.stop_page_of(second);
        waiting.take_label("tab-a");
        assert!(!waiting.add("tab-a", "main", ()).ok().unwrap().offer_stop);
        assert_eq!(waiting.take(first), None);
    }

    #[test]
    fn stopping_needs_a_dialog_that_still_waits() {
        let mut waiting = Waiting::default();
        let id = waiting.add("tab-a", "main", ()).ok().unwrap().id;
        waiting.take(id);
        assert!(waiting.stop_page_of(id).is_empty());
        assert!(waiting.add("tab-a", "main", ()).is_ok());
    }

    #[test]
    fn a_page_asking_to_leave_is_not_counted_or_offered_the_stop() {
        let mut waiting = Waiting::default();
        let first = waiting.add("tab-a", "main", ()).ok().unwrap().id;
        waiting.take(first);
        assert!(
            !waiting
                .add_leave("tab-a", "main", ())
                .ok()
                .unwrap()
                .offer_stop
        );
        assert!(waiting.add("tab-a", "main", ()).ok().unwrap().offer_stop);
        let mut fresh = Waiting::default();
        fresh.add_leave("tab-a", "main", ()).ok().unwrap();
        assert!(!fresh.add("tab-a", "main", ()).ok().unwrap().offer_stop);
    }

    #[test]
    fn a_stopped_page_is_left_without_asking() {
        let mut waiting = Waiting::default();
        waiting.add("tab-a", "main", ()).ok().unwrap();
        let second = waiting.add("tab-a", "main", ()).ok().unwrap().id;
        waiting.stop_page_of(second);
        assert!(waiting.add_leave("tab-a", "main", ()).is_err());
    }

    #[test]
    fn a_tab_with_a_leave_card_up_is_known_with_its_window() {
        let mut waiting = Waiting::default();
        waiting.add("tab-a", "main", ()).ok().unwrap();
        let leave = waiting.add_leave("tab-b", "win-2", ()).ok().unwrap().id;
        assert_eq!(waiting.leave_window("tab-a"), None);
        assert_eq!(waiting.leave_window("tab-b").as_deref(), Some("win-2"));
        waiting.take(leave);
        assert_eq!(waiting.leave_window("tab-b"), None);
    }

    #[test]
    fn a_tab_waiting_on_a_dialog_is_known() {
        let mut waiting = Waiting::default();
        waiting.add_leave("tab-a", "main", ()).ok().unwrap();
        let alert = waiting.add("tab-b", "main", ()).ok().unwrap().id;
        assert!(!waiting.has_dialog("tab-a"));
        assert!(waiting.has_dialog("tab-b"));
        waiting.take(alert);
        assert!(!waiting.has_dialog("tab-b"));
    }

    #[test]
    fn a_closing_window_takes_the_cards_waiting_in_it() {
        let mut waiting = Waiting::default();
        let alert = waiting.add("tab-a", "win-2", "alert").ok().unwrap().id;
        waiting.add("tab-b", "main", "other").ok().unwrap();
        let leave = waiting
            .add_leave("tab-c", "win-2", "leave")
            .ok()
            .unwrap()
            .id;
        let gone = waiting.take_window("win-2");
        let gone: Vec<_> = gone
            .iter()
            .map(|held| (held.id, held.tab.as_str(), held.leave))
            .collect();
        assert_eq!(gone, [(alert, "tab-a", false), (leave, "tab-c", true)]);
        assert!(waiting.take_window("win-2").is_empty());
        assert_eq!(waiting.take_label("tab-b").len(), 1);
    }

    #[test]
    fn staying_on_a_page_names_its_tab_to_set_back() {
        let mut waiting = Waiting::default();
        let alert = waiting.add("tab-a", "main", ()).ok().unwrap().id;
        let leave = waiting.add_leave("tab-b", "main", ()).ok().unwrap().id;
        assert_eq!(waiting.leave_tab(alert), None);
        assert_eq!(waiting.leave_tab(leave).as_deref(), Some("tab-b"));
        waiting.take(leave);
        assert_eq!(waiting.leave_tab(leave), None);
    }

    #[test]
    fn ok_and_cancel_reach_the_right_dialog() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut waiting = Waiting::default();
        let first = waiting
            .add("tab-a", "main", Fake(log.clone()))
            .ok()
            .unwrap()
            .id;
        let second = waiting
            .add("tab-a", "main", Fake(log.clone()))
            .ok()
            .unwrap()
            .id;
        settle(waiting.take(second).unwrap(), true, Some("typed"));
        settle(waiting.take(first).unwrap(), false, Some("ignored"));
        assert!(waiting.take(first).is_none());
        assert_eq!(*log.borrow(), ["ok:typed", "cancel"]);
    }

    #[test]
    fn ok_without_text_answers_a_prompt_with_empty_text() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut waiting = Waiting::default();
        let id = waiting
            .add("tab-a", "main", Fake(log.clone()))
            .ok()
            .unwrap()
            .id;
        settle(waiting.take(id).unwrap(), true, None);
        assert_eq!(*log.borrow(), ["ok:"]);
    }

    #[test]
    fn a_long_message_is_cut_for_the_card() {
        assert_eq!(clipped("short", 10), "short");
        let cut = clipped(&"é".repeat(20), 10);
        assert_eq!(cut.chars().count(), 10);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn the_card_names_who_asked() {
        let page = Some("https://shop.example.com/cart");
        assert_eq!(
            asker(page, "shop.example.com", true),
            (Some("shop.example.com".into()), false)
        );
        assert_eq!(
            asker(page, "shop.example.com", false),
            (Some("shop.example.com".into()), false)
        );
        assert_eq!(
            asker(page, "ads.tracker.net", false),
            (Some("ads.tracker.net".into()), true)
        );
        assert_eq!(
            asker(Some("file:///Users/me/a.html"), "", true),
            (None, false)
        );
        // A sandboxed or `data:` frame has no host, and is still not the page.
        assert_eq!(asker(page, "", false), (None, true));
        // Mid-navigation the tab's URL is already the next site's.
        let next = Some("https://next.example.org/");
        assert_eq!(
            asker(next, "shop.example.com", true),
            (Some("shop.example.com".into()), false)
        );
    }

    #[test]
    fn a_prompt_s_default_text_is_kept_whole_up_to_the_answer_limit() {
        assert_eq!(kept_default("Ada".into()), "Ada");
        let long = kept_default("x".repeat(MAX_ANSWER + 5));
        assert_eq!(long.chars().count(), MAX_ANSWER);
        assert!(!long.ends_with('…'));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_lone_surrogate_from_a_page_reads_as_a_replacement_not_a_crash() {
        use objc2_06::AllocAnyThread;
        use objc2_foundation::NSString;

        let mut units = [u16::from(b'a'), 0xD800, u16::from(b'b')];
        let buffer = std::ptr::NonNull::new(units.as_mut_ptr()).unwrap();
        // SAFETY: `units` holds the three UTF-16 units passed.
        let text = unsafe { NSString::initWithCharacters_length(NSString::alloc(), buffer, 3) };
        assert_eq!(wry::page_text(&text, 100), "a\u{FFFD}b");
        assert_eq!(wry::page_text(&text, 1), "a");
    }

    #[test]
    fn a_prompt_answer_has_a_size_limit() {
        assert_eq!(checked_answer(None).unwrap(), None);
        assert_eq!(
            checked_answer(Some("fine".into())).unwrap().as_deref(),
            Some("fine")
        );
        let err = checked_answer(Some("x".repeat(MAX_ANSWER + 1))).unwrap_err();
        assert!(matches!(err, WisError::InvalidInput { .. }));
    }

    #[test]
    fn the_chrome_reads_the_request_in_camel_case() {
        let request = PageDialogRequest {
            request_id: 7,
            window: "main".into(),
            tab: "tab-a".into(),
            kind: "prompt",
            message: "Name?".into(),
            default_text: Some("Ada".into()),
            host: Some("example.com".into()),
            embedded: false,
            offer_stop: true,
            closing: false,
            bring: false,
        };
        assert_eq!(
            serde_json::to_value(request).unwrap(),
            serde_json::json!({
                "requestId": 7, "window": "main", "tab": "tab-a", "kind": "prompt",
                "message": "Name?", "defaultText": "Ada", "host": "example.com", "embedded": false,
                "offerStop": true,
                "closing": false,
                "bring": false
            })
        );
        let reveal = RevealRequest {
            window: "main",
            tab: "tab-a",
            bring: true,
        };
        assert_eq!(
            serde_json::to_value(reveal).unwrap(),
            serde_json::json!({ "window": "main", "tab": "tab-a", "bring": true })
        );
    }
}
