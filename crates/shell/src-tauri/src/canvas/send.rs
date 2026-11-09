//! Send to canvas from the page menu. An image goes by its address: Rust
//! fetches it the way Save image does (the workspace's proxy, no cookies) and
//! keeps it as it came; the canvas page that places it scales it and adds a
//! preview when it is large.

use std::sync::Arc;

use tauri::{AppHandle, State};
use wis_core::canvas::board::CanvasSummary;
use wis_core::canvas::image::{ImageBytes, ImageType, MAX_IMAGE_BYTES};
use wis_core::{CanvasId, WisError, WisResult, WorkspaceId};
use wis_storage::Storage;

use crate::canvas::handover;
use crate::canvas::images;
use crate::canvas::inbox::{self, refused, Delivery, Sent, TOO_LARGE_IMAGE, UNREADABLE_IMAGE};
use crate::canvas::page;
use crate::canvas::store::{CanvasMemory, CanvasTab};
use crate::data::favicons::Format;
use crate::pages::image::{image_dimensions, load_image};
use crate::state::AppState;

/// What the page menu sends by value; an image goes by its address instead.
fn from_menu(item: Sent) -> WisResult<Sent> {
    match item {
        Sent::Image { .. } => Err(refused(UNREADABLE_IMAGE)),
        other => other.checked(),
    }
}

async fn canvas_tab(state: &AppState, workspace: WorkspaceId) -> WisResult<CanvasTab> {
    let browser = state.browser.lock().await;
    let found = browser
        .workspaces
        .iter()
        .find(|w| w.id == workspace)
        .ok_or(WisError::WorkspaceNotFound { id: workspace })?;
    Ok(CanvasTab {
        workspace,
        ephemeral: found.ephemeral,
    })
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> WisResult<T> + Send + 'static,
) -> WisResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| WisError::PersistenceFailed {
            reason: format!("sending to a canvas panicked: {err}"),
        })?
}

#[tauri::command]
pub async fn canvas_targets(
    state: State<'_, AppState>,
    workspace_id: WorkspaceId,
) -> WisResult<Vec<CanvasSummary>> {
    let tab = canvas_tab(&state, workspace_id).await?;
    let storage = state.storage.clone();
    blocking(move || page::with_memory(|memory| inbox::targets(memory, storage.as_ref(), tab)))
        .await
}

/// Sends an item to the canvas named, a new one, or else the one opened last
/// (a new one when there is none); resolves to that canvas's name.
#[tauri::command]
pub async fn send_to_canvas(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: WorkspaceId,
    canvas_id: Option<CanvasId>,
    fresh: bool,
    item: Sent,
) -> WisResult<String> {
    let item = from_menu(item)?;
    let tab = canvas_tab(&state, workspace_id).await?;
    send(&app, &state.storage, tab, canvas_id, fresh, item, None)
        .await
        .map_err(told)
}

/// Sends the image at `src` like `send_to_canvas` sends an item; `name` is
/// what its card is called.
#[tauri::command]
pub async fn send_image_to_canvas(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: WorkspaceId,
    canvas_id: Option<CanvasId>,
    fresh: bool,
    src: String,
    name: String,
) -> WisResult<String> {
    let sending = async {
        canvas_tab(&state, workspace_id).await?;
        let (bytes, _) = load_image(&state, workspace_id, &src, MAX_IMAGE_BYTES).await?;
        // The fetch can take 30 s; the workspace may be gone by now.
        let tab = canvas_tab(&state, workspace_id).await?;
        let (item, held) = blocking(move || image_item(tab, bytes, name)).await?;
        send(&app, &state.storage, tab, canvas_id, fresh, item, held).await
    };
    sending.await.map_err(told)
}

/// A refusal as it stands; anything else in plain words.
fn told(err: WisError) -> WisError {
    match err {
        WisError::InvalidInput { .. } => err,
        other => {
            log::warn!("sending to a canvas: {other}");
            refused("Wis could not send that to the canvas.")
        }
    }
}

fn format_of(kind: ImageType) -> Format {
    match kind {
        ImageType::Png => Format::Png,
        ImageType::Jpeg => Format::Jpeg,
        ImageType::Gif => Format::Gif,
        ImageType::Webp => Format::Webp,
    }
}

/// Blocking for a stored workspace, which keeps the image now. A private
/// workspace's image comes back to be held with each write that names it.
fn image_item(
    tab: CanvasTab,
    bytes: Vec<u8>,
    name: String,
) -> WisResult<(Sent, Option<Arc<ImageBytes>>)> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(refused(TOO_LARGE_IMAGE));
    }

    let full = ImageBytes::read(bytes, MAX_IMAGE_BYTES)
        .ok_or_else(|| refused("Canvases show PNG, JPEG, GIF and WebP images."))?;
    let (w, h) = image_dimensions(&full.bytes, format_of(full.kind))
        .ok_or_else(|| refused(UNREADABLE_IMAGE))?;
    inbox::sane_size(w, h)?;
    let (id, held) = if tab.ephemeral {
        (images::image_id(&full.bytes), Some(Arc::new(full)))
    } else {
        (images::put_bytes(tab, full)?, None)
    };

    Ok((Sent::Image { id, w, h, name }.checked()?, held))
}

/// Under the memory lock, so the last canvas tab closing cannot free a
/// private image between its keeping and the write that names it.
fn hold(tab: CanvasTab, item: &Sent, held: Option<&ImageBytes>) -> WisResult<()> {
    match (item, held) {
        (Sent::Image { id, .. }, Some(full)) => images::hold_private(tab, id, full),
        _ => Ok(()),
    }
}

struct Target {
    canvas: Option<CanvasId>,
    fresh: bool,
}

/// Under the memory lock: the canvas chosen, and whether tabs show it or the
/// item waits in it.
fn route(
    memory: &mut CanvasMemory,
    storage: &dyn Storage,
    tab: CanvasTab,
    to: Target,
    item: &Sent,
    held: Option<&ImageBytes>,
    now: i64,
) -> WisResult<(CanvasSummary, Delivery)> {
    memory.check_open(tab.workspace)?;
    hold(tab, item, held)?;
    let target = inbox::choose(memory, storage, tab, to.canvas, to.fresh, now)?;
    let delivery = inbox::deliver(memory, storage, tab, target.id, item, now)?;
    Ok((target, delivery))
}

async fn send(
    app: &AppHandle,
    storage: &Arc<dyn Storage>,
    tab: CanvasTab,
    canvas_id: Option<CanvasId>,
    fresh: bool,
    item: Sent,
    held: Option<Arc<ImageBytes>>,
) -> WisResult<String> {
    let now = chrono::Utc::now().timestamp_millis();
    let (store, sending, holding) = (storage.clone(), item.clone(), held.clone());
    let (target, delivery) = blocking(move || {
        page::with_memory(|memory| {
            let to = Target {
                canvas: canvas_id,
                fresh,
            };
            route(
                memory,
                store.as_ref(),
                tab,
                to,
                &sending,
                holding.as_deref(),
                now,
            )
        })
    })
    .await?;

    let canvas = target.id;
    let keep = {
        let (storage, item, held) = (storage.clone(), item.clone(), held.clone());
        move || {
            page::with_memory(|memory| {
                memory.check_open(tab.workspace)?;
                hold(tab, &item, held.as_deref())?;
                inbox::keep(memory, storage.as_ref(), tab, canvas, &item, now)
            })
        }
    };
    let keeping = {
        let (app, keep) = (app.clone(), keep.clone());
        move || {
            tauri::async_runtime::spawn_blocking(move || match keep() {
                Ok(()) => page::flush_soon(&app),
                Err(err) => log::warn!("keeping an item a canvas tab missed: {err}"),
            });
        }
    };
    match delivery {
        Delivery::Kept => page::flush_soon(app),
        Delivery::Tabs(labels) => {
            if !handover::hand_over(app, &labels, canvas, &item, keeping) {
                blocking(keep).await?;
                page::flush_soon(app);
            }
        }
    }

    Ok(target.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str = "0123456789abcdef0123456789abcdef";

    fn tab(ephemeral: bool) -> CanvasTab {
        CanvasTab {
            workspace: WorkspaceId::new(),
            ephemeral,
        }
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend_from_slice(&w.to_be_bytes());
        bytes.extend_from_slice(&h.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes
    }

    fn message<T: std::fmt::Debug>(result: WisResult<T>) -> String {
        match result {
            Err(WisError::InvalidInput { message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn the_menu_sends_images_by_their_address_only() {
        let image = Sent::Image {
            id: IMAGE.into(),
            w: 1,
            h: 1,
            name: String::new(),
        };
        assert_eq!(message(from_menu(image)), UNREADABLE_IMAGE);
        let link = Sent::Link {
            url: "https://a.example/".into(),
            text: "A".into(),
        };
        assert_eq!(from_menu(link.clone()).unwrap(), link);
    }

    #[test]
    fn a_stored_workspace_keeps_the_image_as_it_came() {
        images::test_store();
        let tab = tab(false);
        let bytes = png(640, 480);
        let (item, held) = image_item(tab, bytes.clone(), "photo.png".into()).unwrap();
        assert_eq!(
            item,
            Sent::Image {
                id: images::image_id(&bytes),
                w: 640,
                h: 480,
                name: "photo.png".into(),
            }
        );
        assert!(held.is_none());
        let Sent::Image { id, .. } = item else {
            panic!("an image")
        };
        assert_eq!(images::find(tab, &id, false).unwrap().bytes, bytes);
    }

    #[test]
    fn a_private_image_is_held_with_the_write_that_names_it() {
        let tab = tab(true);
        let bytes = png(10, 20);
        let (item, held) = image_item(tab, bytes.clone(), String::new()).unwrap();
        let Sent::Image { ref id, .. } = item else {
            panic!("an image")
        };
        assert!(
            images::find(tab, id, false).is_none(),
            "not kept until held"
        );

        hold(tab, &item, held.as_deref()).unwrap();
        assert_eq!(images::find(tab, id, false).unwrap().bytes, bytes);
        hold(tab, &item, held.as_deref()).unwrap();
        assert_eq!(images::find(tab, id, false).unwrap().bytes, bytes);
    }

    #[test]
    fn a_workspace_released_before_the_send_keeps_nothing_of_it() {
        let storage = wis_storage::SqliteStorage::open_in_memory().unwrap();
        let mut memory = CanvasMemory::default();
        let tab = tab(true);
        let (item, held) = image_item(tab, png(10, 20), String::new()).unwrap();
        memory.release_workspace(tab.workspace);

        let to = Target {
            canvas: None,
            fresh: true,
        };
        let routed = route(&mut memory, &storage, tab, to, &item, held.as_deref(), 1);
        assert_eq!(message(routed), crate::canvas::store::RELEASED);
        let Sent::Image { ref id, .. } = item else {
            panic!("an image")
        };
        assert!(images::find(tab, id, false).is_none(), "no image held");
        assert!(
            memory.list(&storage, tab).unwrap().is_empty(),
            "no canvas made"
        );
    }

    #[test]
    fn only_images_a_canvas_shows_are_kept() {
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec();
        assert_eq!(
            message(image_item(tab(true), svg, String::new())),
            "Canvases show PNG, JPEG, GIF and WebP images."
        );
        let ico = vec![0, 0, 1, 0, 1, 0, 16, 16];
        assert_eq!(
            message(image_item(tab(true), ico, String::new())),
            "Canvases show PNG, JPEG, GIF and WebP images."
        );
        let truncated = png(10, 10)[..18].to_vec();
        assert_eq!(
            message(image_item(tab(true), truncated, String::new())),
            UNREADABLE_IMAGE
        );
    }

    #[test]
    fn an_image_too_large_to_decode_or_keep_is_refused() {
        assert_eq!(
            message(image_item(tab(true), png(20_000, 20_000), String::new())),
            TOO_LARGE_IMAGE
        );
        let mut heavy = png(10, 10);
        heavy.resize(MAX_IMAGE_BYTES + 1, 0);
        assert_eq!(
            message(image_item(tab(true), heavy, String::new())),
            TOO_LARGE_IMAGE
        );
    }
}
