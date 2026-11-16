//! Canvas images. The page hands an image over as base64, with a smaller
//! preview when it is large; Rust checks the type by its bytes and names it by
//! its content.
//!
//! Images are files per workspace (`canvas-images/<workspace>/<id>`,
//! the preview beside it as `<id>.small`), kept out of the database; private
//! workspaces keep theirs in memory. Canvas tabs of the same workspace read
//! them at `/image/<id>` and `/image/<id>/small`. A paste in another
//! workspace takes what the last copy offered (`offer.rs`).

mod files;
mod offer;
mod private;

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::SystemTime;

use base64::Engine;
use sha2::{Digest, Sha256};
use wis_core::canvas::image::{
    is_image_id, ImageBytes, IMAGE_ID_LEN, MAX_IMAGE_BYTES, MAX_PREVIEW_BYTES,
};
use wis_core::{WisError, WisResult, WorkspaceId};

use crate::canvas::store::CanvasTab;
use files::ImageFiles;
use offer::Offer;
use private::{Kept, PrivateImages};

pub const MAX_PUT_MESSAGE: usize = (MAX_IMAGE_BYTES + MAX_PREVIEW_BYTES).div_ceil(3) * 4 + 4096;
const DIR: &str = "canvas-images";
const PATH: &str = "/image/";
const PREVIEW: &str = "/small";
const PUT_HEAD: &str = r#","op":"putImage""#;
/// Maximum cards a copy can hold (`MAX_CARDS` in canvas.ts).
const MAX_OFFERED: usize = 5000;

static FILES: OnceLock<ImageFiles> = OnceLock::new();
static PRIVATE: LazyLock<Mutex<PrivateImages>> = LazyLock::new(Default::default);
static OFFER: Mutex<Option<Offer>> = Mutex::new(None);

pub fn start(app_data: &Path) {
    let _ = FILES.set(ImageFiles::new(app_data.join(DIR)));
}

/// Only a message that opens `{"id":<n>,"op":"putImage"` may be as large as an image.
pub fn is_put_request(text: &str) -> bool {
    let Some(rest) = text.strip_prefix(r#"{"id":"#) else {
        return false;
    };
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    digits > 0 && rest[digits..].starts_with(PUT_HEAD)
}

fn refused(message: &str) -> WisError {
    WisError::InvalidInput {
        message: message.into(),
    }
}

fn decode(data: &str, max: usize) -> WisResult<ImageBytes> {
    let too_big = || refused("That image is too large for a canvas.");
    if data.len() > max.div_ceil(3) * 4 {
        return Err(too_big());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| refused("Wis could not read that image."))?;
    if bytes.len() > max {
        return Err(too_big());
    }
    ImageBytes::read(bytes, max)
        .ok_or_else(|| refused("Canvases show PNG, JPEG, GIF and WebP images."))
}

pub fn image_id(bytes: &[u8]) -> String {
    let mut id = String::with_capacity(IMAGE_ID_LEN);
    for byte in Sha256::digest(bytes).iter().take(IMAGE_ID_LEN / 2) {
        let _ = write!(id, "{byte:02x}");
    }
    id
}

/// Keeps the image for the tab's workspace and returns its id.
pub fn put(tab: CanvasTab, data: &str, preview: Option<&str>) -> WisResult<String> {
    let full = decode(data, MAX_IMAGE_BYTES)?;
    let preview = preview.map(|p| decode(p, MAX_PREVIEW_BYTES)).transpose()?;
    store(tab, full, preview)
}

/// Blocking for a stored workspace: keeps an image as it came, with no preview.
pub fn put_bytes(tab: CanvasTab, full: ImageBytes) -> WisResult<String> {
    store(tab, full, None)
}

/// Blocking for a stored workspace: keeps an image and its preview as they came.
pub fn put_pair(tab: CanvasTab, full: ImageBytes, preview: ImageBytes) -> WisResult<String> {
    store(tab, full, Some(preview))
}

fn store(tab: CanvasTab, full: ImageBytes, preview: Option<ImageBytes>) -> WisResult<String> {
    let id = image_id(&full.bytes);
    if tab.private {
        PRIVATE.lock().expect("canvas images poisoned").put(
            tab.workspace,
            &id,
            Kept { full, preview },
        )?;
        return Ok(id);
    }

    let files = FILES
        .get()
        .ok_or_else(|| refused("Wis could not keep that image."))?;
    files
        .put(tab.workspace, &id, &full, preview.as_ref())
        .map_err(|err| WisError::PersistenceFailed {
            reason: format!("writing a canvas image: {err}"),
        })?;

    Ok(id)
}

/// Keeps a private workspace's image again if it was freed meanwhile.
pub fn hold_private(tab: CanvasTab, id: &str, full: &ImageBytes) -> WisResult<()> {
    let mut private = PRIVATE.lock().expect("canvas images poisoned");
    if private.get(tab.workspace, id).is_some() {
        return Ok(());
    }
    private.put(
        tab.workspace,
        id,
        Kept {
            full: full.clone(),
            preview: None,
        },
    )
}

/// The image id a path names, and whether it asks for the preview.
pub fn image_path(path: &str) -> Option<(&str, bool)> {
    let rest = path.strip_prefix(PATH)?;
    let (id, preview) = match rest.strip_suffix(PREVIEW) {
        Some(id) => (id, true),
        None => (rest, false),
    };
    is_image_id(id).then_some((id, preview))
}

#[cfg(test)]
pub fn find(tab: CanvasTab, id: &str, preview: bool) -> Option<ImageBytes> {
    shown(tab, id, preview).map(|(image, _)| image)
}

/// Blocking for a stored workspace: the image a path asks for, and whether it
/// is the full image standing in for a preview not stored yet.
pub fn shown(tab: CanvasTab, id: &str, preview: bool) -> Option<(ImageBytes, bool)> {
    if tab.private {
        let kept = PRIVATE
            .lock()
            .expect("canvas images poisoned")
            .get(tab.workspace, id)?;
        return Some(match (&kept.preview, preview) {
            (Some(small), true) => (small.clone(), false),
            _ => (kept.full.clone(), preview),
        });
    }

    let files = FILES.get()?;
    let logged = |err: std::io::Error| {
        log::warn!("reading a canvas image: {err}");
        None
    };
    if preview {
        if let Some(small) = files.preview(tab.workspace, id).unwrap_or_else(logged) {
            return Some((small, false));
        }
    }

    files
        .read(tab.workspace, id, false)
        .unwrap_or_else(logged)
        .map(|full| (full, preview))
}

/// Blocking: a stored image and its own preview, for a backup or a paste.
pub fn backed_up(workspace: WorkspaceId, id: &str) -> Option<(ImageBytes, Option<ImageBytes>)> {
    let files = FILES.get()?;
    let logged = |err: std::io::Error| {
        log::warn!("reading a canvas image to copy: {err}");
        None
    };
    let full = files.read(workspace, id, false).unwrap_or_else(logged)?;
    let preview = files
        .preview(workspace, id)
        .unwrap_or_else(logged)
        .filter(|small| small.bytes.len() <= MAX_PREVIEW_BYTES);
    Some((full, preview))
}

/// Blocking: keeps an image restored from a backup for each workspace, as one
/// copy the others link to.
pub fn restore(
    workspaces: &[WorkspaceId],
    id: &str,
    full: &ImageBytes,
    preview: Option<&ImageBytes>,
) -> WisResult<()> {
    if !is_image_id(id) {
        return Err(refused("Wis could not read that image."));
    }

    let files = FILES
        .get()
        .ok_or_else(|| refused("Wis could not keep that image."))?;
    let Some((first, rest)) = workspaces.split_first() else {
        return Ok(());
    };
    let failed = |err: std::io::Error| WisError::PersistenceFailed {
        reason: format!("writing a canvas image: {err}"),
    };
    files.put(*first, id, full, preview).map_err(failed)?;

    let mut kept = Ok(());
    for workspace in rest {
        let placed = files.link(*first, *workspace, id).or_else(|err| {
            log::warn!("linking a restored canvas image, copying it instead: {err}");
            files.put(*workspace, id, full, preview)
        });
        if let Err(err) = placed {
            kept = Err(failed(err));
        }
    }

    kept
}

fn checked(ids: &[String]) -> WisResult<()> {
    if ids.len() > MAX_OFFERED || !ids.iter().all(|id| is_image_id(id)) {
        return Err(refused("Wis could not read that image."));
    }
    Ok(())
}

/// What a copy in `tab` offers to paste in other workspaces, in place of
/// the last copy's.
pub fn offer(tab: CanvasTab, ids: Vec<String>) -> WisResult<()> {
    checked(&ids)?;
    *OFFER.lock().expect("canvas image offer poisoned") = Some(Offer::new(tab, ids));
    Ok(())
}

/// Blocking: brings the offered images among `ids` into the tab's workspace.
pub fn take(tab: CanvasTab, ids: &[String]) -> WisResult<()> {
    checked(ids)?;
    let offered = OFFER
        .lock()
        .expect("canvas image offer poisoned")
        .as_ref()
        .map(|offer| (offer.from, offer.wanted(tab, ids)));
    let Some((from, wanted)) = offered else {
        return Ok(());
    };
    let mut gone = false;
    for id in &wanted {
        gone |= !carry(from, tab, id)?;
    }
    if gone {
        return Err(refused("That image is no longer on its canvas."));
    }
    Ok(())
}

/// Blocking: one workspace's image and its preview, kept for another; false
/// when the first no longer holds it.
fn carry(from: CanvasTab, to: CanvasTab, id: &str) -> WisResult<bool> {
    if !from.private && !to.private {
        let files = FILES
            .get()
            .ok_or_else(|| refused("Wis could not keep that image."))?;
        match files.link(from.workspace, to.workspace, id) {
            Ok(()) => return Ok(true),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(err) => log::warn!("linking a pasted canvas image, copying it instead: {err}"),
        }
    }
    let Some((full, preview)) = kept(from, id) else {
        return Ok(false);
    };
    store(to, full, preview)?;
    Ok(true)
}

/// Blocking for a stored workspace.
fn kept(tab: CanvasTab, id: &str) -> Option<(ImageBytes, Option<ImageBytes>)> {
    if !tab.private {
        return backed_up(tab.workspace, id);
    }
    let kept = PRIVATE
        .lock()
        .expect("canvas images poisoned")
        .get(tab.workspace, id)?;
    Some((kept.full.clone(), kept.preview.clone()))
}

/// The image store for tests, in a folder no test removes.
#[cfg(test)]
pub fn test_store() -> std::path::PathBuf {
    start(&std::env::temp_dir().join(format!("wis-canvas-store-{}", std::process::id())));
    FILES
        .get()
        .expect("the store was just started")
        .root()
        .to_path_buf()
}

pub fn forget_private(workspace: WorkspaceId) {
    let mut offer = OFFER.lock().expect("canvas image offer poisoned");
    if offer
        .as_ref()
        .is_some_and(|o| o.from.workspace == workspace)
    {
        *offer = None;
    }
    drop(offer);
    PRIVATE
        .lock()
        .expect("canvas images poisoned")
        .release(workspace);
}

/// Drops the private workspace's images that `named` leaves out.
pub fn keep_private(workspace: WorkspaceId, named: &HashSet<String>) {
    PRIVATE
        .lock()
        .expect("canvas images poisoned")
        .keep_only(workspace, named);
}

/// Blocking: removes a removed workspace's image files.
pub fn remove_workspace(workspace: WorkspaceId) {
    if let Some(files) = FILES.get() {
        if let Err(err) = files.remove_workspace(workspace) {
            log::warn!("removing a workspace's canvas images: {err}");
        }
    }
}

/// Blocking: drops images written before `before` that no canvas names, in
/// the `known` workspaces only; a workspace whose ids `named` cannot read keeps all.
/// What is left of removed workspaces' folders is removed too.
pub fn prune(
    before: SystemTime,
    known: &HashSet<WorkspaceId>,
    named: impl Fn(WorkspaceId) -> WisResult<HashSet<String>>,
) {
    let Some(files) = FILES.get() else { return };
    match files.prune(before, known, named) {
        Ok(0) => {}
        Ok(count) => log::info!("pruned {count} unused canvas images"),
        Err(err) => log::warn!("pruning canvas images: {err}"),
    }
}

/// Every image id a document names: each quoted run of 32 lowercase hex digits.
pub fn named_ids(doc: &str, into: &mut HashSet<String>) {
    let bytes = doc.as_bytes();
    let span = IMAGE_ID_LEN + 2;
    let mut at = 0;
    while at + span <= bytes.len() {
        if bytes[at] == b'"' && bytes[at + span - 1] == b'"' {
            if let Some(id) = doc.get(at + 1..at + span - 1).filter(|id| is_image_id(id)) {
                into.insert(id.to_owned());
                at += span;
                continue;
            }
        }
        at += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\npixels";
    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2];

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    fn png() -> ImageBytes {
        ImageBytes::read(PNG.to_vec(), 100).unwrap()
    }

    fn jpeg() -> ImageBytes {
        ImageBytes::read(JPEG.to_vec(), 100).unwrap()
    }

    fn private_tab() -> CanvasTab {
        CanvasTab {
            workspace: WorkspaceId::new(),
            private: true,
        }
    }

    fn stored_tab() -> CanvasTab {
        CanvasTab {
            workspace: WorkspaceId::new(),
            private: false,
        }
    }

    #[test]
    fn an_id_is_the_start_of_the_bytes_hash() {
        let id = image_id(b"abc");
        assert_eq!(id, "ba7816bf8f01cfea414140de5dae2223");
        assert!(is_image_id(&id));
    }

    #[test]
    fn paths_name_an_image_or_its_preview_and_nothing_else() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(image_path(&format!("/image/{id}")), Some((id, false)));
        assert_eq!(image_path(&format!("/image/{id}/small")), Some((id, true)));
        for refused in [
            "/image/".to_string(),
            "/image/../canvas.html".to_string(),
            format!("/image/{id}/large"),
            format!("/image/{id}/"),
            format!("/assets/{id}"),
            format!("/image/{}", id.to_uppercase()),
        ] {
            assert_eq!(image_path(&refused), None, "{refused}");
        }
    }

    #[test]
    fn documents_name_images_by_quoted_ids_only() {
        let a = "0123456789abcdef0123456789abcdef";
        let doc = format!(
            r#"{{"cards":[{{"id":"c1","image":{{"id":"{a}","w":2,"h":1}}}},{{"text":"x{a}"}},{{"id":"{}"}}]}}"#,
            a.to_uppercase()
        );
        let mut named = HashSet::new();
        named_ids(&doc, &mut named);
        assert_eq!(named, HashSet::from([a.to_string()]));
    }

    #[test]
    fn a_restore_carries_on_past_a_workspace_it_cannot_reach() {
        let store = test_store();
        let (first, blocked, last) = (WorkspaceId::new(), WorkspaceId::new(), WorkspaceId::new());
        let blocked_dir = store.join(blocked.as_uuid().to_string());
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(&blocked_dir, b"not a folder").unwrap();
        let id = image_id(PNG);

        let restored = restore(&[first, blocked, last], &id, &png(), Some(&jpeg()));
        assert!(restored.is_err(), "the blocked workspace is reported");
        assert_eq!(backed_up(last, &id), Some((png(), Some(jpeg()))));
        assert_eq!(backed_up(first, &id), Some((png(), Some(jpeg()))));
        assert!(restore(&[first], "../escape", &png(), None).is_err());

        let _ = std::fs::remove_file(blocked_dir);
        for ws in [first, last] {
            let _ = std::fs::remove_dir_all(store.join(ws.as_uuid().to_string()));
        }
    }

    #[test]
    fn private_images_stay_in_memory_per_workspace_until_it_closes() {
        let (one, two) = (private_tab(), private_tab());
        let id = put(one, &b64(PNG), Some(&b64(JPEG))).unwrap();
        assert_eq!(find(one, &id, false), Some(png()));
        assert_eq!(find(one, &id, true), Some(jpeg()));
        assert_eq!(find(two, &id, false), None, "never across workspaces");
        forget_private(one.workspace);
        assert_eq!(find(one, &id, false), None);
    }

    #[test]
    fn a_preview_asked_for_before_it_exists_is_the_full_image_standing_in() {
        test_store();
        for tab in [private_tab(), stored_tab()] {
            let id = put_bytes(tab, png()).unwrap();
            assert_eq!(shown(tab, &id, true), Some((png(), true)));
            assert_eq!(shown(tab, &id, false), Some((png(), false)));
            put(tab, &b64(PNG), Some(&b64(JPEG))).unwrap();
            assert_eq!(shown(tab, &id, true), Some((jpeg(), false)));
        }
    }

    #[test]
    fn a_carried_image_arrives_with_its_preview_between_any_two_stores() {
        test_store();
        let pairs = [
            (stored_tab(), stored_tab()),
            (private_tab(), stored_tab()),
            (stored_tab(), private_tab()),
            (private_tab(), private_tab()),
        ];
        for (from, to) in pairs {
            let id = put(from, &b64(PNG), Some(&b64(JPEG))).unwrap();
            carry(from, to, &id).unwrap();
            assert_eq!(shown(to, &id, false), Some((png(), false)));
            assert_eq!(shown(to, &id, true), Some((jpeg(), false)));
            assert_eq!(
                shown(from, &id, false),
                Some((png(), false)),
                "the original stays"
            );
            for tab in [from, to] {
                forget_private(tab.workspace);
                remove_workspace(tab.workspace);
            }
        }
    }

    #[test]
    fn an_image_its_workspace_no_longer_holds_is_not_carried() {
        test_store();
        let (from, to) = (stored_tab(), private_tab());
        let gone = image_id(b"never kept");
        assert!(!carry(from, to, &gone).unwrap());
        assert_eq!(find(to, &gone, false), None);
    }

    /// The only test that offers, since every paste reads the one offer.
    #[test]
    fn a_paste_takes_only_what_the_last_copy_offered() {
        test_store();
        let (a, b, c) = (stored_tab(), private_tab(), private_tab());
        let offered = put(a, &b64(PNG), None).unwrap();
        let held_back = put(a, &b64(JPEG), None).unwrap();
        offer(a, vec![offered.clone()]).unwrap();
        take(b, &[offered.clone(), held_back.clone()]).unwrap();
        assert_eq!(find(b, &offered, false), Some(png()));
        assert_eq!(find(b, &held_back, false), None, "never offered");

        let gone = image_id(b"never kept");
        let d = private_tab();
        offer(a, vec![gone.clone(), offered.clone()]).unwrap();
        assert!(
            take(d, &[gone, offered.clone()]).is_err(),
            "the missing one is told"
        );
        assert_eq!(find(d, &offered, false), Some(png()), "the rest still come");
        forget_private(d.workspace);

        offer(b, Vec::new()).unwrap();
        take(c, std::slice::from_ref(&offered)).unwrap();
        assert_eq!(
            find(c, &offered, false),
            None,
            "a later copy replaced the offer"
        );

        offer(b, vec![offered.clone()]).unwrap();
        forget_private(b.workspace);
        take(c, std::slice::from_ref(&offered)).unwrap();
        assert_eq!(
            find(c, &offered, false),
            None,
            "a closed private workspace withdraws it"
        );

        assert!(take(c, &["../canvas.html".to_owned()]).is_err());
        assert!(offer(a, vec![offered.clone(); MAX_OFFERED + 1]).is_err());
        forget_private(c.workspace);
        remove_workspace(a.workspace);
    }

    #[test]
    fn only_known_image_types_within_their_limits_are_taken() {
        let private = private_tab();
        let error = |data: &str, preview: Option<&str>| match put(private, data, preview) {
            Err(WisError::InvalidInput { message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        };
        assert_eq!(
            error(&b64(b"<svg onload=alert(1)/>"), None),
            "Canvases show PNG, JPEG, GIF and WebP images."
        );
        assert_eq!(error("not base64!", None), "Wis could not read that image.");
        assert_eq!(
            error(&b64(PNG), Some(&b64(&[0u8; MAX_PREVIEW_BYTES + 1]))),
            "That image is too large for a canvas."
        );
        assert_eq!(
            error(&"A".repeat(MAX_IMAGE_BYTES.div_ceil(3) * 4 + 4), None),
            "That image is too large for a canvas."
        );
    }

    #[test]
    fn only_a_message_that_opens_as_a_put_counts_as_one() {
        assert!(is_put_request(r#"{"id":7,"op":"putImage","data":"..."}"#));
        assert!(!is_put_request(r#"{"id":7,"op":"putImages","data":"..."}"#));
        assert!(!is_put_request(r#"{"id":7,"op":"save","doc":"putImage"}"#));
        assert!(!is_put_request(
            r#"{"id":1,"x":{"a":0,"op":"putImage"},"op":"save"}"#
        ));
        assert!(!is_put_request(r#"{"id":,"op":"putImage"}"#));
    }
}
