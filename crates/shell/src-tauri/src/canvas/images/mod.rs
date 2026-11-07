//! Canvas images. The page hands an image over as base64, with a smaller
//! preview when it is large; Rust checks the type by its bytes and names it by
//! its content.
//!
//! Images are files per workspace (`canvas-images/<workspace>/<id>`,
//! the preview beside it as `<id>.small`), kept out of the database; private
//! workspaces keep theirs in memory. Canvas tabs of the same workspace read
//! them at `/image/<id>` and `/image/<id>/small`.

mod files;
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
use private::{Kept, PrivateImages};

pub const MAX_PUT_MESSAGE: usize = (MAX_IMAGE_BYTES + MAX_PREVIEW_BYTES).div_ceil(3) * 4 + 4096;
const DIR: &str = "canvas-images";
const PATH: &str = "/image/";
const PREVIEW: &str = "/small";
const PUT_HEAD: &str = r#","op":"putImage""#;

static FILES: OnceLock<ImageFiles> = OnceLock::new();
static PRIVATE: LazyLock<Mutex<PrivateImages>> = LazyLock::new(Default::default);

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
    let id = image_id(&full.bytes);
    if tab.ephemeral {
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

/// The image id a path names, and whether it asks for the preview.
pub fn image_path(path: &str) -> Option<(&str, bool)> {
    let rest = path.strip_prefix(PATH)?;
    let (id, preview) = match rest.strip_suffix(PREVIEW) {
        Some(id) => (id, true),
        None => (rest, false),
    };
    is_image_id(id).then_some((id, preview))
}

/// Blocking for a stored workspace, which reads its file.
pub fn find(tab: CanvasTab, id: &str, preview: bool) -> Option<ImageBytes> {
    if tab.ephemeral {
        let kept = PRIVATE
            .lock()
            .expect("canvas images poisoned")
            .get(tab.workspace, id)?;
        let shown = match (&kept.preview, preview) {
            (Some(small), true) => small,
            _ => &kept.full,
        };
        return Some(shown.clone());
    }
    FILES
        .get()?
        .read(tab.workspace, id, preview)
        .unwrap_or_else(|err| {
            log::warn!("reading a canvas image: {err}");
            None
        })
}

/// Blocking: a stored image and its own preview, for a backup.
pub fn backed_up(workspace: WorkspaceId, id: &str) -> Option<(ImageBytes, Option<ImageBytes>)> {
    let files = FILES.get()?;
    let logged = |err: std::io::Error| {
        log::warn!("reading a canvas image for a backup: {err}");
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
            ephemeral: true,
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
