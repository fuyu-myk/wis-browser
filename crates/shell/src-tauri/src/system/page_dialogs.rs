//! Page dialogs on macOS: a tab's `alert`, `confirm` and `prompt`. wry hands
//! each to [`install`]'s hook on the main thread, where its reply waits until
//! the dialog card answers through [`page_dialog_respond`]. Closing or
//! navigating the tab, or quitting, answers what waits as Cancel. Windows and
//! Linux show their engines' own dialogs.

#[cfg(any(target_os = "macos", test))]
use std::cell::RefCell;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use wis_core::{WisError, WisResult};

/// Event that raises a dialog card in `window`.
const REQUEST_EVENT: &str = "wis-page-dialog-request";
/// Event that withdraws a card whose page went away.
const DISMISS_EVENT: &str = "wis-page-dialog-dismiss";

const MAX_PER_TAB: usize = 4;
const MAX_WAITING: usize = 32;
const MAX_MESSAGE: usize = 4000;
const MAX_ANSWER: usize = 65_536;

/// An engine's answer to one dialog. Dropping it unanswered cancels.
pub(crate) trait Answer {
    fn accept(self, text: &str);
    fn cancel(self);
}

/// Dialogs waiting for the card, in the order they came.
pub(crate) struct Waiting<R> {
    next_id: u64,
    dialogs: Vec<(u64, String, R)>,
}

impl<R> Default for Waiting<R> {
    fn default() -> Self {
        Self {
            next_id: 1,
            dialogs: Vec::new(),
        }
    }
}

impl<R> Waiting<R> {
    /// Holds `reply` for the tab `label`, or hands it back when too many wait.
    pub fn add(&mut self, label: &str, reply: R) -> Result<u64, R> {
        let on_tab = self.dialogs.iter().filter(|(_, tab, _)| tab == label).count();
        if on_tab >= MAX_PER_TAB || self.dialogs.len() >= MAX_WAITING {
            return Err(reply);
        }

        let id = self.next_id;
        self.next_id += 1;
        self.dialogs.push((id, label.to_owned(), reply));
        Ok(id)
    }

    pub fn take(&mut self, id: u64) -> Option<R> {
        let at = self.dialogs.iter().position(|(each, _, _)| *each == id)?;
        Some(self.dialogs.remove(at).2)
    }

    pub fn take_label(&mut self, label: &str) -> Vec<(u64, R)> {
        let (gone, kept) = std::mem::take(&mut self.dialogs)
            .into_iter()
            .partition(|(_, tab, _)| tab == label);
        self.dialogs = kept;
        gone.into_iter().map(|(id, _, reply)| (id, reply)).collect()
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
    if text.as_ref().is_some_and(|text| text.chars().count() > MAX_ANSWER) {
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
            return reply.cancel();
        };
        // SAFETY: as above. Only a committed document runs script.
        let page = unsafe { crate::platform::native_webview::committed_url(dialog.webview) };
        offer(&app, label, page.as_deref(), dialog, reply);
    }));
}

/// On the main thread: raises the card for `dialog`, or cancels it where
/// this webview may not show one.
#[cfg(target_os = "macos")]
fn offer(app: &AppHandle, label: String, page: Option<&str>, dialog: wry::PageDialog, reply: Reply) {
    use tauri::Manager;

    use super::http_auth::{prompts_for, shows_cards};

    let window = app
        .webviews()
        .get(&label)
        .map(|webview| webview.window().label().to_string())
        .filter(|window| prompts_for(&label) && shows_cards(window));
    let Some(window) = window else {
        return reply.cancel();
    };
    let request_id = match WAITING.with_borrow_mut(|waiting| waiting.add(&label, reply)) {
        Ok(id) => id,
        Err(reply) => return reply.cancel(),
    };
    let (host, embedded) = asker(page, &dialog.host, dialog.main_frame);
    let request = PageDialogRequest {
        request_id,
        window,
        tab: label,
        kind: match dialog.kind {
            wry::PageDialogKind::Alert => "alert",
            wry::PageDialogKind::Confirm => "confirm",
            wry::PageDialogKind::Prompt => "prompt",
        },
        message: clipped(&dialog.message, MAX_MESSAGE),
        default_text: dialog.default_text.map(kept_default),
        host,
        embedded,
    };
    if let Err(err) = app.emit(REQUEST_EVENT, request) {
        log::warn!("page dialog {request_id} not shown: {err}");
        if let Some(reply) = WAITING.with_borrow_mut(|waiting| waiting.take(request_id)) {
            reply.cancel();
        }
        dismiss(app, request_id);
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
        reply.cancel();
        dismiss(app, request_id);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, label);
}

#[tauri::command]
pub async fn page_dialog_respond(
    app: AppHandle,
    request_id: u64,
    accepted: bool,
    text: Option<String>,
) -> WisResult<()> {
    let text = checked_answer(text)?;
    #[cfg(target_os = "macos")]
    {
        let reply = move || {
            let reply = WAITING.with_borrow_mut(|waiting| waiting.take(request_id));
            if let Some(reply) = reply {
                settle(reply, accepted, text.as_deref());
            }
        };
        app.run_on_main_thread(reply)
            .map_err(|err| WisError::InvalidInput {
                message: format!("run_on_main_thread: {err}"),
            })
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, request_id, accepted, text);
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
        let first = waiting.add("tab-a", "first").ok().unwrap();
        let second = waiting.add("tab-b", "second").ok().unwrap();
        assert_ne!(first, second);
        assert_eq!(waiting.take(second), Some("second"));
        assert_eq!(waiting.take(second), None);
        assert_eq!(waiting.take(first), Some("first"));
    }

    #[test]
    fn a_closing_tab_takes_only_its_own_dialogs() {
        let mut waiting = Waiting::default();
        let a = waiting.add("tab-a", "a1").ok().unwrap();
        let b = waiting.add("tab-b", "b1").ok().unwrap();
        let a2 = waiting.add("tab-a", "a2").ok().unwrap();
        assert_eq!(waiting.take_label("tab-a"), vec![(a, "a1"), (a2, "a2")]);
        assert_eq!(waiting.take(b), Some("b1"));
        assert!(waiting.take_label("tab-a").is_empty());
    }

    #[test]
    fn one_tab_cannot_stack_endless_dialogs_or_crowd_out_others() {
        let mut waiting = Waiting::default();
        for _ in 0..MAX_PER_TAB {
            assert!(waiting.add("tab-a", ()).is_ok());
        }
        assert!(waiting.add("tab-a", ()).is_err());
        for i in 0..(MAX_WAITING - MAX_PER_TAB) {
            assert!(waiting.add(&format!("tab-{i}"), ()).is_ok());
        }
        assert!(waiting.add("tab-last", ()).is_err());
    }

    #[test]
    fn ok_and_cancel_reach_the_right_dialog() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut waiting = Waiting::default();
        let first = waiting.add("tab-a", Fake(log.clone())).ok().unwrap();
        let second = waiting.add("tab-a", Fake(log.clone())).ok().unwrap();
        settle(waiting.take(second).unwrap(), true, Some("typed"));
        settle(waiting.take(first).unwrap(), false, Some("ignored"));
        assert!(waiting.take(first).is_none());
        assert_eq!(*log.borrow(), ["ok:typed", "cancel"]);
    }

    #[test]
    fn ok_without_text_answers_a_prompt_with_empty_text() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut waiting = Waiting::default();
        let id = waiting.add("tab-a", Fake(log.clone())).ok().unwrap();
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
        assert_eq!(asker(page, "shop.example.com", true), (Some("shop.example.com".into()), false));
        assert_eq!(asker(page, "shop.example.com", false), (Some("shop.example.com".into()), false));
        assert_eq!(asker(page, "ads.tracker.net", false), (Some("ads.tracker.net".into()), true));
        assert_eq!(asker(Some("file:///Users/me/a.html"), "", true), (None, false));
        // A sandboxed or `data:` frame has no host, and is still not the page.
        assert_eq!(asker(page, "", false), (None, true));
        // Mid-navigation the tab's URL is already the next site's.
        let next = Some("https://next.example.org/");
        assert_eq!(asker(next, "shop.example.com", true), (Some("shop.example.com".into()), false));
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
        assert_eq!(checked_answer(Some("fine".into())).unwrap().as_deref(), Some("fine"));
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
        };
        assert_eq!(
            serde_json::to_value(request).unwrap(),
            serde_json::json!({
                "requestId": 7, "window": "main", "tab": "tab-a", "kind": "prompt",
                "message": "Name?", "defaultText": "Ada", "host": "example.com", "embedded": false
            })
        );
    }
}
