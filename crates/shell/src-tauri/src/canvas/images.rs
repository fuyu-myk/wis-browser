//! Canvas images. The page hands an image over as base64, with a smaller
//! preview when it is large; Rust checks the type by its bytes and names it by
//! its content.
//! 
//! Images are files per workspace (`canvas-images/<workspace>/<id>`,
//! the preview beside it as `<id>.small`), kept out of the database; private
//! workspaces keep theirs in memory. Canvas tabs of the same workspace read
//! them at `/image/<id>` and `/image/<id>/small`.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::SystemTime;

use base64::Engine;
use sha2::{Digest, Sha256};
use wis_core::canvas::image::{
    is_image_id, ImageBytes, IMAGE_ID_LEN, MAX_IMAGE_BYTES, MAX_PREVIEW_BYTES,
};
use wis_core::{WisError, WisResult, WorkspaceId};

use crate::canvas::store::CanvasTab;

pub const MAX_PUT_MESSAGE: usize = (MAX_IMAGE_BYTES + MAX_PREVIEW_BYTES).div_ceil(3) * 4 + 4096;
const MAX_PRIVATE_BYTES: usize = 256 * 1024 * 1024;
const DIR: &str = "canvas-images";
const PATH: &str = "/image/";
const PREVIEW: &str = "/small";
const PREVIEW_FILE: &str = ".small";
const PUT_HEAD: &str = r#","op":"putImage""#;

static FILES: OnceLock<ImageFiles> = OnceLock::new();
/// Taken by every write and by the prune for each file it judges.
static IO: Mutex<()> = Mutex::new(());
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

pub fn forget_private(workspace: WorkspaceId) {
    PRIVATE
        .lock()
        .expect("canvas images poisoned")
        .release(workspace);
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

struct ImageFiles {
    root: PathBuf,
}

impl ImageFiles {
    fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn dir(&self, workspace: WorkspaceId) -> PathBuf {
        self.root.join(workspace.as_uuid().to_string())
    }

    fn put(
        &self,
        workspace: WorkspaceId,
        id: &str,
        full: &ImageBytes,
        preview: Option<&ImageBytes>,
    ) -> std::io::Result<()> {
        let dir = self.dir(workspace);
        let _io = IO.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        fs::create_dir_all(&dir)?;
        keep(&dir, id, &full.bytes)?;
        match preview {
            Some(small) => keep(&dir, &format!("{id}{PREVIEW_FILE}"), &small.bytes),
            None => Ok(()),
        }
    }

    fn read(
        &self,
        workspace: WorkspaceId,
        id: &str,
        preview: bool,
    ) -> std::io::Result<Option<ImageBytes>> {
        let dir = self.dir(workspace);
        if preview {
            if let Some(small) = read_image(&dir.join(format!("{id}{PREVIEW_FILE}")))? {
                return Ok(Some(small));
            }
        }
        read_image(&dir.join(id))
    }

    fn remove_workspace(&self, workspace: WorkspaceId) -> std::io::Result<()> {
        match fs::remove_dir_all(self.dir(workspace)) {
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    fn prune(
        &self,
        before: SystemTime,
        known: &HashSet<WorkspaceId>,
        named: impl Fn(WorkspaceId) -> WisResult<HashSet<String>>,
    ) -> std::io::Result<usize> {
        let entries = match fs::read_dir(&self.root) {
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(0),
            other => other?,
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }

            let Some(workspace) = entry
                .file_name()
                .to_str()
                .and_then(|name| uuid::Uuid::parse_str(name).ok())
                .map(WorkspaceId::from)
            else {
                continue;
            };
            if !known.contains(&workspace) {
                continue;
            }

            let Ok(named) = named(workspace) else {
                continue;
            };
            match prune_dir(&entry.path(), before, &named) {
                Ok(count) => removed += count,
                Err(err) => log::warn!("pruning a workspace's canvas images: {err}"),
            }
        }

        Ok(removed)
    }
}

fn prune_dir(dir: &Path, before: SystemTime, named: &HashSet<String>) -> std::io::Result<usize> {
    let mut removed = 0;
    for file in fs::read_dir(dir)?.flatten() {
        let name = file.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let id = name.strip_suffix(PREVIEW_FILE).unwrap_or(name);
        if is_image_id(id) && named.contains(id) {
            continue;
        }

        let path = file.path();
        let _io = IO.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let stale = fs::symlink_metadata(&path)
            .and_then(|m| m.modified())
            .is_ok_and(|at| at < before);
        if stale && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }

    let _io = IO.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = fs::remove_dir(dir);

    Ok(removed)
}

/// Writes a file once, through a synced temporary file; a whole file already
/// kept is only marked new, so a later prune spares it, and a damaged one is
/// written again.
fn keep(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let path = dir.join(name);
    match fs::File::options().append(true).open(&path) {
        Ok(file) if file.metadata()?.len() == bytes.len() as u64 => {
            return file.set_modified(SystemTime::now())
        }
        Ok(_) => {}
        Err(err) if err.kind() != ErrorKind::NotFound => return Err(err),
        Err(_) => {}
    }

    let partial = dir.join(format!("{name}.{}.part", uuid::Uuid::new_v4().simple()));
    let written = fs::File::create_new(&partial)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .and_then(|()| fs::rename(&partial, &path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }

    written
}

/// A kept file read back and checked again by its bytes; `None` when missing.
fn read_image(path: &Path) -> std::io::Result<Option<ImageBytes>> {
    let file = match fs::File::open(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let most = MAX_IMAGE_BYTES as u64 + 1;
    let mut bytes = Vec::with_capacity(file.metadata()?.len().min(most) as usize);
    file.take(most).read_to_end(&mut bytes)?;
    Ok(ImageBytes::read(bytes, MAX_IMAGE_BYTES))
}

struct Kept {
    full: ImageBytes,
    preview: Option<ImageBytes>,
}

impl Kept {
    fn weight(&self) -> usize {
        self.full.bytes.len() + self.preview.as_ref().map_or(0, |p| p.bytes.len())
    }
}

#[derive(Default)]
struct PrivateImages {
    images: HashMap<(WorkspaceId, String), Arc<Kept>>,
    bytes: HashMap<WorkspaceId, usize>,
}

impl PrivateImages {
    fn put(&mut self, workspace: WorkspaceId, id: &str, kept: Kept) -> WisResult<()> {
        let key = (workspace, id.to_owned());
        if self.images.contains_key(&key) {
            return Ok(());
        }

        let held = self.bytes.entry(workspace).or_default();
        if *held + kept.weight() > MAX_PRIVATE_BYTES {
            return Err(refused(
                "This private workspace is holding as many images as it can.",
            ));
        }

        *held += kept.weight();
        self.images.insert(key, Arc::new(kept));

        Ok(())
    }

    fn get(&self, workspace: WorkspaceId, id: &str) -> Option<Arc<Kept>> {
        self.images.get(&(workspace, id.to_owned())).cloned()
    }

    fn release(&mut self, workspace: WorkspaceId) {
        self.images.retain(|(owner, _), _| *owner != workspace);
        self.bytes.remove(&workspace);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use wis_core::canvas::image::ImageType;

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

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("wis-canvas-images-{}", uuid::Uuid::new_v4())))
        }

        fn files(&self) -> ImageFiles {
            ImageFiles::new(self.0.clone())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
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
    fn a_kept_image_reads_back_whole_or_as_its_preview_in_its_workspace_only() {
        let scratch = Scratch::new();
        let files = scratch.files();
        let (ws, other) = (WorkspaceId::new(), WorkspaceId::new());
        let id = image_id(PNG);
        files.put(ws, &id, &png(), Some(&jpeg())).unwrap();
        assert_eq!(files.read(ws, &id, false).unwrap(), Some(png()));
        assert_eq!(files.read(ws, &id, true).unwrap(), Some(jpeg()));
        assert_eq!(files.read(other, &id, false).unwrap(), None);
    }

    #[test]
    fn without_a_preview_the_full_image_stands_in_and_a_later_preview_is_kept() {
        let scratch = Scratch::new();
        let files = scratch.files();
        let ws = WorkspaceId::new();
        let id = image_id(PNG);
        files.put(ws, &id, &png(), None).unwrap();
        assert_eq!(files.read(ws, &id, true).unwrap(), Some(png()));
        files.put(ws, &id, &png(), Some(&jpeg())).unwrap();
        assert_eq!(files.read(ws, &id, true).unwrap(), Some(jpeg()));
    }

    #[test]
    fn a_file_that_is_no_known_image_reads_as_missing() {
        let scratch = Scratch::new();
        let files = scratch.files();
        let ws = WorkspaceId::new();
        let id = "0123456789abcdef0123456789abcdef";
        fs::create_dir_all(files.dir(ws)).unwrap();
        fs::write(files.dir(ws).join(id), b"<svg/>").unwrap();
        assert_eq!(files.read(ws, id, false).unwrap(), None);
    }

    #[test]
    fn a_prune_drops_older_images_no_canvas_names_and_spares_the_rest() {
        let scratch = Scratch::new();
        let files = scratch.files();
        let (ws, unlisted) = (WorkspaceId::new(), WorkspaceId::new());
        let named = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let orphan = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        for id in [named, orphan] {
            files.put(ws, id, &png(), Some(&jpeg())).unwrap();
        }
        files.put(unlisted, orphan, &png(), None).unwrap();
        fs::write(files.dir(ws).join("stray.part"), b"x").unwrap();
        let gone = WorkspaceId::new();
        files.put(gone, orphan, &png(), None).unwrap();
        fs::write(
            scratch.0.join(WorkspaceId::new().as_uuid().to_string()),
            b"not a folder",
        )
        .unwrap();
        let before = SystemTime::now() + Duration::from_secs(5);
        let known = HashSet::from([ws, unlisted]);
        let named_in = |w: WorkspaceId| {
            if w == ws {
                let mut ids = HashSet::new();
                named_ids(
                    &format!(r#"{{"cards":[{{"image":{{"id":"{named}"}}}}]}}"#),
                    &mut ids,
                );
                Ok(ids)
            } else {
                Err(refused("could not list"))
            }
        };

        assert_eq!(files.prune(before, &known, named_in).unwrap(), 3);
        assert_eq!(files.read(ws, named, true).unwrap(), Some(jpeg()));
        assert_eq!(files.read(ws, orphan, false).unwrap(), None);
        assert!(
            files.read(unlisted, orphan, false).unwrap().is_some(),
            "a workspace that cannot be listed keeps everything"
        );
        assert!(
            files.read(gone, orphan, false).unwrap().is_some(),
            "a workspace the browser does not know is left alone"
        );
    }

    #[test]
    fn an_image_kept_again_after_the_prune_began_survives_it() {
        let scratch = Scratch::new();
        let files = scratch.files();
        let ws = WorkspaceId::new();
        let id = image_id(PNG);
        files.put(ws, &id, &png(), None).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .append(true)
            .open(files.dir(ws).join(&id))
            .unwrap()
            .set_modified(old)
            .unwrap();
        let launched = SystemTime::now() - Duration::from_secs(60);
        files.put(ws, &id, &png(), None).unwrap();
        let known = HashSet::from([ws]);
        assert_eq!(
            files
                .prune(launched, &known, |_| Ok(HashSet::new()))
                .unwrap(),
            0
        );
        assert!(files.read(ws, &id, false).unwrap().is_some());
    }

    #[test]
    fn a_damaged_file_is_written_again_and_a_whole_one_is_kept() {
        let scratch = Scratch::new();
        let files = scratch.files();
        let ws = WorkspaceId::new();
        let id = image_id(PNG);
        fs::create_dir_all(files.dir(ws)).unwrap();
        fs::write(files.dir(ws).join(&id), &PNG[..4]).unwrap();
        files.put(ws, &id, &png(), None).unwrap();
        assert_eq!(files.read(ws, &id, false).unwrap(), Some(png()));
        files.put(ws, &id, &png(), None).unwrap();
        let left: Vec<_> = fs::read_dir(files.dir(ws))
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left.len(), 1, "no temporary files are left: {left:?}");
    }

    #[test]
    fn a_removed_workspace_takes_its_images() {
        let scratch = Scratch::new();
        let files = scratch.files();
        let (ws, other) = (WorkspaceId::new(), WorkspaceId::new());
        let id = image_id(PNG);
        files.put(ws, &id, &png(), None).unwrap();
        files.put(other, &id, &png(), None).unwrap();
        files.remove_workspace(ws).unwrap();
        files.remove_workspace(ws).unwrap();
        assert_eq!(files.read(ws, &id, false).unwrap(), None);
        assert!(files.read(other, &id, false).unwrap().is_some());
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
    fn each_private_workspace_has_its_own_cap_and_counts_an_image_once() {
        let mut memory = PrivateImages::default();
        let (ws, other) = (WorkspaceId::new(), WorkspaceId::new());
        let kept = |size: usize| Kept {
            full: ImageBytes {
                kind: ImageType::Png,
                bytes: vec![0; size],
            },
            preview: None,
        };
        memory.put(ws, "a", kept(MAX_PRIVATE_BYTES - 10)).unwrap();
        memory.put(ws, "a", kept(MAX_PRIVATE_BYTES - 10)).unwrap();
        assert!(memory.put(ws, "b", kept(11)).is_err());
        memory.put(ws, "c", kept(10)).unwrap();
        memory.put(other, "b", kept(11)).unwrap();
        memory.release(ws);
        assert_eq!(memory.bytes.get(&ws), None);
        assert!(memory.get(other, "b").is_some());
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
