//! Stored workspaces' images, as files under `canvas-images/<workspace>/`.

use std::collections::HashSet;
use std::fs;
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use wis_core::canvas::image::{is_image_id, ImageBytes, MAX_IMAGE_BYTES};
use wis_core::{WisResult, WorkspaceId};

use crate::system::held_files::{self, held};

const PREVIEW_FILE: &str = ".small";
/// Marks a removed workspace.
const DELETED: &str = ".deleted";

/// Taken by every write and by the prune for each file it judges.
static IO: Mutex<()> = Mutex::new(());

pub(super) struct ImageFiles {
    root: PathBuf,
}

impl ImageFiles {
    pub(super) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    #[cfg(test)]
    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    fn dir(&self, workspace: WorkspaceId) -> PathBuf {
        self.root.join(workspace.as_uuid().to_string())
    }

    pub(super) fn put(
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

    pub(super) fn read(
        &self,
        workspace: WorkspaceId,
        id: &str,
        preview: bool,
    ) -> std::io::Result<Option<ImageBytes>> {
        if preview {
            if let Some(small) = self.preview(workspace, id)? {
                return Ok(Some(small));
            }
        }
        read_image(&self.dir(workspace).join(id))
    }

    pub(super) fn preview(
        &self,
        workspace: WorkspaceId,
        id: &str,
    ) -> std::io::Result<Option<ImageBytes>> {
        read_image(&self.dir(workspace).join(format!("{id}{PREVIEW_FILE}")))
    }

    /// Links a kept image, and its preview when it has one, into another
    /// workspace's folder, marked new as a write would be.
    pub(super) fn link(&self, from: WorkspaceId, to: WorkspaceId, id: &str) -> std::io::Result<()> {
        let (source, dir) = (self.dir(from), self.dir(to));
        let _io = IO.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        fs::create_dir_all(&dir)?;
        for (name, needed) in [
            (id.to_owned(), true),
            (format!("{id}{PREVIEW_FILE}"), false),
        ] {
            let target = dir.join(&name);
            match held_files::hard_link(&source.join(&name), &target) {
                Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
                Err(err) if err.kind() == ErrorKind::NotFound && !needed => continue,
                other => other?,
            }
            fs::File::options()
                .append(true)
                .open(&target)?
                .set_modified(SystemTime::now())?;
        }
        Ok(())
    }

    fn mark(&self, workspace: WorkspaceId) -> PathBuf {
        self.root.join(format!("{}{DELETED}", workspace.as_uuid()))
    }

    pub(super) fn remove_workspace(&self, workspace: WorkspaceId) -> std::io::Result<()> {
        match fs::File::create(self.mark(workspace)) {
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
            marked => {
                if let Err(err) = marked {
                    log::warn!("marking a removed workspace's canvas images: {err}");
                }
                remove_all(&self.dir(workspace))
            }
        }
    }

    pub(super) fn prune(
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
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let kind = entry.file_type();
            let workspace = |name: &str| uuid::Uuid::parse_str(name).ok().map(WorkspaceId::from);
            if let Some(removed) = name.strip_suffix(DELETED).and_then(workspace) {
                let marked = entry.metadata().and_then(|m| m.modified());
                if kind.is_ok_and(|kind| kind.is_file()) && marked.is_ok_and(|at| at < before) {
                    self.finish_removal(removed, &entry.path());
                }
                continue;
            }

            if !kind.is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let Some(workspace) = workspace(name) else {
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

    fn finish_removal(&self, workspace: WorkspaceId, mark: &Path) {
        if let Err(err) = remove_all(&self.dir(workspace)).and_then(|()| fs::remove_file(mark)) {
            log::warn!("removing a removed workspace's canvas images: {err}");
        }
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
/// kept is only marked new.
fn keep(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let path = dir.join(name);
    match fs::File::options().append(true).open(&path) {
        Ok(file) if file.metadata()?.len() == bytes.len() as u64 => {
            return file.set_modified(SystemTime::now())
        }
        Ok(_) => {}
        Err(err) if err.kind() != ErrorKind::NotFound && !held(&err) => return Err(err),
        Err(_) => {}
    }

    let partial = dir.join(format!("{name}.{}.part", uuid::Uuid::new_v4().simple()));
    let written = fs::File::create_new(&partial)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .and_then(|()| held_files::rename(&partial, &path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }

    written
}

fn remove_all(dir: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        other => other,
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::images::{image_id, named_ids};
    use std::time::Duration;
    use wis_core::WisError;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\npixels";
    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2];

    fn png() -> ImageBytes {
        ImageBytes::read(PNG.to_vec(), 100).unwrap()
    }

    fn jpeg() -> ImageBytes {
        ImageBytes::read(JPEG.to_vec(), 100).unwrap()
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

    fn left_in(scratch: &Scratch) -> Vec<String> {
        fs::read_dir(&scratch.0)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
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
        assert_eq!(files.preview(ws, &id).unwrap(), None);
        files.put(ws, &id, &png(), Some(&jpeg())).unwrap();
        assert_eq!(files.read(ws, &id, true).unwrap(), Some(jpeg()));
        assert_eq!(files.preview(ws, &id).unwrap(), Some(jpeg()));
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
                Err(WisError::InvalidInput {
                    message: "could not list".into(),
                })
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
    fn a_linked_image_outlives_the_workspace_it_came_from() {
        let scratch = Scratch::new();
        let files = scratch.files();
        let (from, to, bare) = (WorkspaceId::new(), WorkspaceId::new(), WorkspaceId::new());
        let id = image_id(PNG);
        files.put(from, &id, &png(), Some(&jpeg())).unwrap();
        files.link(from, to, &id).unwrap();
        files.link(from, to, &id).unwrap();
        files.remove_workspace(from).unwrap();
        assert_eq!(files.read(to, &id, false).unwrap(), Some(png()));
        assert_eq!(files.preview(to, &id).unwrap(), Some(jpeg()));
        assert!(files.link(from, bare, &id).is_err(), "nothing to link from");
    }

    #[test]
    fn a_linked_image_is_new_to_a_prune_that_began_before_it() {
        let scratch = Scratch::new();
        let files = scratch.files();
        let (from, to) = (WorkspaceId::new(), WorkspaceId::new());
        let id = image_id(PNG);
        files.put(from, &id, &png(), Some(&jpeg())).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        for name in [id.clone(), format!("{id}{PREVIEW_FILE}")] {
            fs::File::options()
                .append(true)
                .open(files.dir(from).join(name))
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let launched = SystemTime::now() - Duration::from_secs(60);
        files.link(from, to, &id).unwrap();
        let known = HashSet::from([to]);
        let pruned = files.prune(launched, &known, |_| Ok(HashSet::new()));
        assert_eq!(pruned.unwrap(), 0);
        assert_eq!(files.read(to, &id, true).unwrap(), Some(jpeg()));

        fs::File::options()
            .append(true)
            .open(files.dir(to).join(&id))
            .unwrap()
            .set_modified(old)
            .unwrap();
        files.link(from, to, &id).unwrap();
        let pruned = files.prune(launched, &known, |_| Ok(HashSet::new()));
        assert_eq!(pruned.unwrap(), 0, "one already there is marked new too");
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

    #[cfg(unix)]
    #[test]
    fn a_removed_workspace_whose_files_stay_put_is_cleared_by_the_next_prune() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new();
        let files = scratch.files();
        let ws = WorkspaceId::new();
        let id = image_id(PNG);
        files.put(ws, &id, &png(), None).unwrap();
        let locked = |mode| fs::set_permissions(files.dir(ws), fs::Permissions::from_mode(mode));
        locked(0o555).unwrap();

        let removed = files.remove_workspace(ws);
        locked(0o755).unwrap();
        assert!(removed.is_err());
        fs::write(scratch.0.join("not-a-workspace.deleted"), b"").unwrap();
        files
            .prune(SystemTime::now(), &HashSet::new(), |_| Ok(HashSet::new()))
            .unwrap();
        assert!(!files.dir(ws).exists(), "the next prune finishes the job");
        assert_eq!(left_in(&scratch), ["not-a-workspace.deleted"]);
    }

    #[test]
    fn an_image_written_as_its_workspace_goes_is_cleared_by_the_next_prune() {
        let scratch = Scratch::new();
        let files = scratch.files();
        let ws = WorkspaceId::new();
        let id = image_id(PNG);
        files.put(ws, &id, &png(), None).unwrap();
        let launched = SystemTime::now() - Duration::from_secs(60);
        files.remove_workspace(ws).unwrap();
        files
            .prune(launched, &HashSet::new(), |_| Ok(HashSet::new()))
            .unwrap();
        assert_eq!(left_in(&scratch).len(), 1, "a mark made since launch waits");
        files.put(ws, &id, &png(), None).unwrap();
        files
            .prune(SystemTime::now(), &HashSet::new(), |_| Ok(HashSet::new()))
            .unwrap();
        assert!(left_in(&scratch).is_empty());
    }

    #[test]
    fn removing_a_workspace_with_no_images_leaves_nothing() {
        let scratch = Scratch::new();
        scratch
            .files()
            .remove_workspace(WorkspaceId::new())
            .unwrap();
        assert!(!scratch.0.exists());
    }
}
