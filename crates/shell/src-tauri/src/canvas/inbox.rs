//! Items sent to a canvas from a page. A tab showing the canvas is handed the
//! item; otherwise it waits in the document's `inbox` until a tab opens the
//! canvas, which turns it into a card and saves.

use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use url::Url;
use wis_core::canvas::board::{CanvasSummary, MAX_DOC_BYTES};
use wis_core::canvas::image::is_image_id;
use wis_core::{CanvasId, WisError, WisResult, WorkspaceId};
use wis_storage::Storage;

use crate::canvas::page;
use crate::canvas::store::{CanvasMemory, CanvasTab};

const MAX_URL: usize = 4096;
/// What a card holds (`MAX_CARD_TEXT` on the page).
const MAX_TEXT: usize = 20_000;
const MAX_TITLE: usize = 500;
const MAX_WAITING: usize = 100;
/// Room left for what the page adds when items become cards.
const DOC_HEADROOM: usize = 1024;
pub(super) const UNREADABLE_IMAGE: &str = "Wis could not read that image.";
pub(super) const TOO_LARGE_IMAGE: &str = "That image is too large for a canvas.";
const SHOWING_LOCK: &str = "shown canvases poisoned";
const WAITING_LOCK: &str = "waiting canvas items poisoned";

/// Which canvas each canvas tab shows, by webview label.
static SHOWING: LazyLock<Mutex<HashMap<String, CanvasId>>> = LazyLock::new(Default::default);
/// Items kept since their canvas last loaded, as JSON.
type Waiting = HashMap<(WorkspaceId, CanvasId), Vec<String>>;
static WAITING: LazyLock<Mutex<Waiting>> = LazyLock::new(Default::default);

/// From the canvas page's load, under the memory lock. A tab forgotten in the
/// meantime is not recorded.
pub fn shown(label: &str, canvas: CanvasId) {
    let mut showing = SHOWING.lock().expect(SHOWING_LOCK);
    if page::is_canvas_tab(label) {
        showing.insert(label.to_owned(), canvas);
    }
}

/// When a canvas tab closes or starts loading a page.
pub fn forgotten(label: &str) {
    SHOWING.lock().expect(SHOWING_LOCK).remove(label);
}

/// A page has the canvas's waiting items now.
pub fn loaded(workspace: WorkspaceId, canvas: CanvasId) {
    WAITING
        .lock()
        .expect(WAITING_LOCK)
        .remove(&(workspace, canvas));
}

pub fn released(workspace: WorkspaceId) {
    WAITING
        .lock()
        .expect(WAITING_LOCK)
        .retain(|(owner, _), _| *owner != workspace);
}

/// A document a page saves, with any items kept since that canvas loaded.
pub fn saving(workspace: WorkspaceId, canvas: CanvasId, doc: String) -> WisResult<String> {
    match WAITING
        .lock()
        .expect(WAITING_LOCK)
        .get(&(workspace, canvas))
    {
        Some(waiting) if !waiting.is_empty() => with_inbox(&doc, waiting, Adding::Missing),
        _ => Ok(doc),
    }
}

fn showing(canvas: CanvasId) -> Vec<String> {
    SHOWING
        .lock()
        .expect(SHOWING_LOCK)
        .iter()
        .filter(|(_, shown)| **shown == canvas)
        .map(|(label, _)| label.clone())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Sent {
    Link {
        url: String,
        text: String,
    },
    Page {
        url: String,
        title: String,
    },
    Quote {
        text: String,
        url: String,
        title: String,
    },
    Image {
        id: String,
        w: u32,
        h: u32,
        name: String,
    },
}

pub(super) fn refused(message: &str) -> WisError {
    WisError::InvalidInput {
        message: message.into(),
    }
}

fn web(url: String) -> WisResult<String> {
    if url.len() > MAX_URL {
        return Err(refused("That address is too long to send."));
    }
    match Url::parse(&url) {
        Ok(parsed) if matches!(parsed.scheme(), "http" | "https") => Ok(parsed.into()),
        _ => Err(refused("Only web pages can be sent to a canvas.")),
    }
}

/// Within what a canvas decodes.
pub(super) fn sane_size(w: u32, h: u32) -> WisResult<()> {
    if w == 0 || h == 0 {
        return Err(refused(UNREADABLE_IMAGE));
    }
    if u64::from(w) * u64::from(h) > crate::pages::image::MAX_PIXELS {
        return Err(refused(TOO_LARGE_IMAGE));
    }
    Ok(())
}

fn cut(text: String, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => text[..at].to_owned(),
        None => text,
    }
}

impl Sent {
    /// Web addresses only, text cut to what a card holds.
    pub fn checked(self) -> WisResult<Self> {
        Ok(match self {
            Self::Link { url, text } => Self::Link {
                url: web(url)?,
                text: cut(text, MAX_TEXT),
            },
            Self::Page { url, title } => Self::Page {
                url: web(url)?,
                title: cut(title, MAX_TITLE),
            },
            Self::Quote { text, url, title } => {
                if text.trim().is_empty() {
                    return Err(refused("There is nothing selected to send."));
                }
                Self::Quote {
                    text: cut(text, MAX_TEXT),
                    url: web(url)?,
                    title: cut(title, MAX_TITLE),
                }
            }
            Self::Image { id, w, h, name } => {
                if !is_image_id(&id) {
                    return Err(refused(UNREADABLE_IMAGE));
                }
                sane_size(w, h)?;
                Self::Image {
                    id,
                    w,
                    h,
                    name: cut(name, MAX_TITLE),
                }
            }
        })
    }
}

#[derive(Debug)]
pub enum Delivery {
    /// The webview labels of the tabs showing the canvas.
    Tabs(Vec<String>),
    Kept,
}

/// Under the memory lock, so a tab cannot open the canvas in between.
pub fn deliver(
    memory: &mut CanvasMemory,
    storage: &dyn Storage,
    tab: CanvasTab,
    canvas: CanvasId,
    item: &Sent,
    now: i64,
) -> WisResult<Delivery> {
    let labels = showing(canvas);
    if !labels.is_empty() {
        return Ok(Delivery::Tabs(labels));
    }
    keep(memory, storage, tab, canvas, item, now)?;
    Ok(Delivery::Kept)
}

fn unreadable() -> WisError {
    refused("That canvas could not be read.")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Adding {
    /// Every item, within the cap on waiting items.
    All,
    /// Only items the inbox does not already hold, as many times as given.
    Missing,
}

/// The document with `items` (JSON) in its `inbox`; the rest stays as it was.
fn with_inbox(doc: &str, items: &[String], adding: Adding) -> WisResult<String> {
    let mut fields: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(doc).map_err(|_| unreadable())?;
    let mut inbox: Vec<Box<RawValue>> = fields
        .get("inbox")
        .and_then(|raw| serde_json::from_str(raw.get()).ok())
        .unwrap_or_default();
    let mut matched = vec![false; inbox.len()];
    for item in items {
        if adding == Adding::Missing {
            let held = inbox
                .iter()
                .zip(&mut matched)
                .find(|(have, used)| !**used && have.get() == item);
            if let Some((_, used)) = held {
                *used = true;
                continue;
            }
        } else if inbox.len() >= MAX_WAITING {
            return Err(refused(
                "That canvas has too many items waiting. Open it first.",
            ));
        }
        inbox.push(RawValue::from_string(item.clone()).map_err(|_| unreadable())?);
    }

    let inbox = serde_json::value::to_raw_value(&inbox).map_err(|_| unreadable())?;
    fields.insert("inbox".to_owned(), inbox);
    serde_json::to_string(&fields).map_err(|_| unreadable())
}

/// Adds the item to the document's `inbox`, leaving the rest as it was.
pub fn keep(
    memory: &mut CanvasMemory,
    storage: &dyn Storage,
    tab: CanvasTab,
    canvas: CanvasId,
    item: &Sent,
    now: i64,
) -> WisResult<()> {
    let doc = memory.load(storage, tab, canvas)?.doc;
    let item = serde_json::to_string(item).map_err(|_| unreadable())?;
    if doc.len() + 2 * item.len() + DOC_HEADROOM > MAX_DOC_BYTES {
        return Err(refused(
            "That canvas is too full to take more. Open it first.",
        ));
    }

    let next = with_inbox(&doc, std::slice::from_ref(&item), Adding::All)?;
    memory.save(tab, canvas, next, now)?;
    WAITING
        .lock()
        .expect(WAITING_LOCK)
        .entry((tab.workspace, canvas))
        .or_default()
        .push(item);

    Ok(())
}

/// The workspace's canvases, the one opened last first.
pub fn targets(
    memory: &CanvasMemory,
    storage: &dyn Storage,
    tab: CanvasTab,
) -> WisResult<Vec<CanvasSummary>> {
    let mut canvases = memory.list(storage, tab)?;
    let last = memory
        .opened(tab.workspace)
        .and_then(|id| canvases.iter().position(|canvas| canvas.id == id));
    if let Some(at) = last {
        let opened = canvases.remove(at);
        canvases.insert(0, opened);
    }
    Ok(canvases)
}

pub(super) fn choose(
    memory: &mut CanvasMemory,
    storage: &dyn Storage,
    tab: CanvasTab,
    canvas: Option<CanvasId>,
    fresh: bool,
    now: i64,
) -> WisResult<CanvasSummary> {
    if fresh {
        return memory.create(storage, tab, None, now);
    }
    let mut listed = targets(memory, storage, tab)?.into_iter();
    match canvas {
        Some(id) => listed
            .find(|summary| summary.id == id)
            .ok_or_else(|| refused("That canvas no longer exists.")),
        None => match listed.next() {
            Some(last) => Ok(last),
            None => memory.create(storage, tab, None, now),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use wis_storage::SqliteStorage;

    fn setup() -> (SqliteStorage, CanvasMemory, CanvasTab) {
        let storage = SqliteStorage::open_in_memory().unwrap();
        let tab = CanvasTab {
            workspace: wis_core::WorkspaceId::new(),
            ephemeral: false,
        };
        (storage, CanvasMemory::default(), tab)
    }

    fn link(url: &str) -> Sent {
        Sent::Link {
            url: url.into(),
            text: "Read".into(),
        }
    }

    fn message<T: std::fmt::Debug>(result: WisResult<T>) -> String {
        match result {
            Err(WisError::InvalidInput { message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn only_web_addresses_are_sent_and_text_is_cut_to_a_card() {
        assert_eq!(
            link("https://a.example/a\tb c").checked().unwrap(),
            link("https://a.example/ab%20c"),
            "addresses come back as the URL parser writes them"
        );
        for bad in ["javascript:alert(1)", "file:///etc/passwd", "not a url", ""] {
            assert_eq!(
                message(link(bad).checked()),
                "Only web pages can be sent to a canvas.",
                "{bad}"
            );
        }
        let long = Sent::Quote {
            text: "x".repeat(50_000),
            url: "https://a.example/".into(),
            title: "t".repeat(5_000),
        }
        .checked()
        .unwrap();
        let Sent::Quote { text, title, .. } = long else {
            panic!("still a quote")
        };
        assert_eq!(text.chars().count(), MAX_TEXT);
        assert_eq!(title.chars().count(), MAX_TITLE);
        let blank = Sent::Quote {
            text: "  ".into(),
            url: "https://a.example/".into(),
            title: String::new(),
        };
        assert_eq!(
            message(blank.checked()),
            "There is nothing selected to send."
        );
    }

    #[test]
    fn an_item_for_a_closed_canvas_waits_in_its_document() {
        let (storage, mut memory, tab) = setup();
        let canvas = memory.create(&storage, tab, Some("Plans"), 1).unwrap();
        memory
            .save(
                tab,
                canvas.id,
                r#"{"version":1,"cards":[{"id":"a"}]}"#.into(),
                2,
            )
            .unwrap();

        let sent = link("https://a.example/x");
        assert!(matches!(
            deliver(&mut memory, &storage, tab, canvas.id, &sent, 3).unwrap(),
            Delivery::Kept
        ));
        keep(&mut memory, &storage, tab, canvas.id, &sent, 4).unwrap();

        let doc: serde_json::Value =
            serde_json::from_str(&memory.load(&storage, tab, canvas.id).unwrap().doc).unwrap();
        assert_eq!(doc["cards"][0]["id"], "a", "the document is kept as it was");
        assert_eq!(doc["inbox"].as_array().unwrap().len(), 2);
        assert_eq!(doc["inbox"][0]["kind"], "link");
        assert_eq!(doc["inbox"][0]["url"], "https://a.example/x");
    }

    #[test]
    fn a_released_workspace_keeps_no_waiting_item() {
        let (storage, mut memory, tab) = setup();
        let canvas = memory.create(&storage, tab, None, 1).unwrap();
        memory.release_workspace(tab.workspace);
        let sent = link("https://a.example/");
        assert_eq!(
            message(keep(&mut memory, &storage, tab, canvas.id, &sent, 2)),
            crate::canvas::store::RELEASED
        );
        assert_eq!(
            saving(tab.workspace, canvas.id, "{}".into()).unwrap(),
            "{}",
            "nothing waits to be put back"
        );
    }

    #[test]
    fn a_canvas_holds_only_so_many_waiting_items() {
        let (storage, mut memory, tab) = setup();
        let canvas = memory.create(&storage, tab, None, 1).unwrap();
        let sent = link("https://a.example/x");
        for _ in 0..MAX_WAITING {
            keep(&mut memory, &storage, tab, canvas.id, &sent, 2).unwrap();
        }
        assert_eq!(
            message(keep(&mut memory, &storage, tab, canvas.id, &sent, 3)),
            "That canvas has too many items waiting. Open it first."
        );
    }

    #[test]
    fn a_canvas_near_its_size_limit_takes_no_more() {
        let (storage, mut memory, tab) = setup();
        let canvas = memory.create(&storage, tab, None, 1).unwrap();
        let filler = "x".repeat(MAX_DOC_BYTES - 30_000);
        let doc = format!(r#"{{"version":1,"cards":[{{"text":"{filler}"}}]}}"#);
        memory.save(tab, canvas.id, doc, 2).unwrap();
        let quote = Sent::Quote {
            text: "y".repeat(MAX_TEXT),
            url: "https://a.example/".into(),
            title: "T".into(),
        };
        assert_eq!(
            message(keep(&mut memory, &storage, tab, canvas.id, &quote, 3)),
            "That canvas is too full to take more. Open it first."
        );
    }

    #[test]
    fn an_inbox_that_is_not_a_list_is_started_again() {
        let (storage, mut memory, tab) = setup();
        let canvas = memory.create(&storage, tab, None, 1).unwrap();
        memory
            .save(tab, canvas.id, r#"{"version":1,"inbox":5}"#.into(), 2)
            .unwrap();
        keep(
            &mut memory,
            &storage,
            tab,
            canvas.id,
            &link("https://a.example/"),
            3,
        )
        .unwrap();
        let doc: Value =
            serde_json::from_str(&memory.load(&storage, tab, canvas.id).unwrap().doc).unwrap();
        assert_eq!(doc["inbox"].as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn an_item_kept_since_the_canvas_loaded_outlives_a_stale_save() {
        let (storage, mut memory, tab) = setup();
        let canvas = memory.create(&storage, tab, None, 1).unwrap();
        keep(
            &mut memory,
            &storage,
            tab,
            canvas.id,
            &link("https://a.example/"),
            2,
        )
        .unwrap();
        let stale = r#"{"version":1,"cards":[{"id":"z"}]}"#.to_string();
        let saved: Value =
            serde_json::from_str(&saving(tab.workspace, canvas.id, stale.clone()).unwrap())
                .unwrap();
        assert_eq!(saved["cards"][0]["id"], "z");
        assert_eq!(saved["inbox"][0]["url"], "https://a.example/");

        loaded(tab.workspace, canvas.id);
        assert_eq!(
            saving(tab.workspace, canvas.id, stale.clone()).unwrap(),
            stale,
            "once a page has loaded it, the page owns the items"
        );
    }

    #[test]
    fn the_canvas_chosen_is_the_one_named_a_new_one_or_the_last() {
        let (storage, mut memory, tab) = setup();
        let made = choose(&mut memory, &storage, tab, None, false, 1).unwrap();
        assert_eq!(
            targets(&memory, &storage, tab).unwrap().len(),
            1,
            "none yet: one is made"
        );
        assert_eq!(
            choose(&mut memory, &storage, tab, None, false, 2)
                .unwrap()
                .id,
            made.id
        );
        let fresh = choose(&mut memory, &storage, tab, None, true, 3).unwrap();
        assert_ne!(fresh.id, made.id);
        assert_eq!(
            choose(&mut memory, &storage, tab, Some(made.id), false, 4)
                .unwrap()
                .id,
            made.id
        );
        let elsewhere = CanvasTab {
            workspace: wis_core::WorkspaceId::new(),
            ephemeral: false,
        };
        let theirs = memory.create(&storage, elsewhere, None, 5).unwrap();
        assert_eq!(
            message(choose(
                &mut memory,
                &storage,
                tab,
                Some(theirs.id),
                false,
                6
            )),
            "That canvas no longer exists."
        );
    }

    #[test]
    fn a_tab_showing_the_canvas_is_handed_the_item() {
        let (storage, mut memory, tab) = setup();
        let canvas = memory.create(&storage, tab, None, 1).unwrap();
        let label = format!("tab-inbox-{}", uuid::Uuid::new_v4());
        shown(&label, canvas.id);
        assert!(
            matches!(
                deliver(
                    &mut memory,
                    &storage,
                    tab,
                    canvas.id,
                    &link("https://a.example/"),
                    2
                )
                .unwrap(),
                Delivery::Kept
            ),
            "a label that is no canvas tab is not recorded"
        );
        page::register(&label, tab);
        shown(&label, canvas.id);
        let sent = link("https://a.example/x");
        match deliver(&mut memory, &storage, tab, canvas.id, &sent, 2).unwrap() {
            Delivery::Tabs(to) => assert_eq!(to, std::slice::from_ref(&label)),
            Delivery::Kept => panic!("the open tab should take it"),
        }

        let second = format!("tab-inbox-{}", uuid::Uuid::new_v4());
        page::register(&second, tab);
        shown(&second, canvas.id);
        match deliver(&mut memory, &storage, tab, canvas.id, &sent, 2).unwrap() {
            Delivery::Tabs(mut to) => {
                to.sort();
                let mut both = [label.clone(), second.clone()];
                both.sort();
                assert_eq!(to, both, "every tab showing the canvas takes it");
            }
            Delivery::Kept => panic!("the open tabs should take it"),
        }
        forgotten(&second);
        page::unregister(&second);
        forgotten(&label);
        page::unregister(&label);
        assert!(matches!(
            deliver(&mut memory, &storage, tab, canvas.id, &sent, 3).unwrap(),
            Delivery::Kept
        ));
    }

    #[test]
    fn the_canvas_opened_last_leads_the_targets() {
        let (storage, mut memory, tab) = setup();
        let older = memory.create(&storage, tab, Some("Older"), 1).unwrap();
        let newer = memory.create(&storage, tab, Some("Newer"), 5).unwrap();
        let names = |memory: &CanvasMemory| -> Vec<String> {
            targets(memory, &storage, tab)
                .unwrap()
                .into_iter()
                .map(|c| c.name)
                .collect()
        };
        assert_eq!(names(&memory), ["Newer", "Older"]);
        memory.mark_opened(tab.workspace, older.id);
        assert_eq!(names(&memory), ["Older", "Newer"]);
        assert_eq!(memory.opened(tab.workspace), Some(older.id));
        assert_ne!(newer.id, older.id);
    }

    const IMAGE: &str = "0123456789abcdef0123456789abcdef";

    fn image(id: &str, w: u32, h: u32) -> Sent {
        Sent::Image {
            id: id.into(),
            w,
            h,
            name: "photo.jpg".into(),
        }
    }

    #[test]
    fn an_image_names_a_stored_image_of_a_sane_size() {
        assert_eq!(
            image(IMAGE, 640, 480).checked().unwrap(),
            image(IMAGE, 640, 480)
        );
        for bad in [
            image("../x", 1, 1),
            image(&IMAGE.to_uppercase(), 1, 1),
            image(IMAGE, 0, 5),
            image(IMAGE, 5, 0),
        ] {
            assert_eq!(message(bad.checked()), "Wis could not read that image.");
        }
        assert_eq!(
            message(image(IMAGE, 10_000, 10_000).checked()),
            "That image is too large for a canvas."
        );
        let named = Sent::Image {
            id: IMAGE.into(),
            w: 1,
            h: 1,
            name: "n".repeat(5_000),
        };
        let Sent::Image { name, .. } = named.checked().unwrap() else {
            panic!("still an image")
        };
        assert_eq!(name.chars().count(), MAX_TITLE);
    }

    #[test]
    fn a_sent_item_reads_back_as_the_page_expects() {
        assert_eq!(
            serde_json::to_value(image(IMAGE, 2, 3)).unwrap(),
            serde_json::json!({"kind": "image", "id": IMAGE, "w": 2, "h": 3, "name": "photo.jpg"})
        );
        let item = Sent::Quote {
            text: "Said".into(),
            url: "https://a.example/".into(),
            title: "T".into(),
        };
        assert_eq!(
            serde_json::to_value(&item).unwrap(),
            serde_json::json!({"kind": "quote", "text": "Said", "url": "https://a.example/", "title": "T"})
        );
    }
}
