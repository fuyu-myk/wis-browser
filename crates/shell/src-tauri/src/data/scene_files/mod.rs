//! Drop-in launchpad scenes: each a `.wisscene` shader or a `.wisreel` of text frames in `<app_data>/scenes/`, named
//! by its id (see `wis_core::appearance::scene_file`). The folder is the library: each file's own header names it.

use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use wis_core::{
    is_drop_scene_id, new_drop_scene_id, parse_scene_file, Background, SceneFile, WisError,
    WisResult, MAX_REEL_FILE_BYTES, MAX_SCENE_FILES, SCENE_FILE_EXTENSIONS,
};

use crate::commands::mutate_immediate;
use crate::state::AppState;
use crate::system::held_files;

mod backup;

pub(crate) use backup::{for_backup, from_backup};

const SCENES_DIR: &str = "scenes";
const CHANGED: &str = "scene-files-changed";
const GONE: &str = "that scene file is gone";

/// Adds and removals run one at a time.
static LIBRARY: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneKind {
    Shader,
    Reel,
}

impl From<&SceneFile> for SceneKind {
    fn from(file: &SceneFile) -> Self {
        match file {
            SceneFile::Shader(_) => Self::Shader,
            SceneFile::Reel(_) => Self::Reel,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SceneFileInfo {
    pub id: String,
    pub name: String,
    pub kind: SceneKind,
    /// A digest of the file, so one replaced under the same name loads again.
    pub version: String,
}

fn invalid(message: impl Into<String>) -> WisError {
    WisError::InvalidInput {
        message: message.into(),
    }
}

fn scenes_path(app: &AppHandle) -> WisResult<PathBuf> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|err| invalid(format!("app data dir: {err}")))?
        .join(SCENES_DIR))
}

/// Where drop-in `id` is kept as a file with extension `ext`.
fn path_of(dir: &Path, id: &str, ext: &str) -> WisResult<PathBuf> {
    if !is_drop_scene_id(id) {
        return Err(invalid("not a scene file id"));
    }

    Ok(dir.join(format!("{id}.{ext}")))
}

/// The file drop-in `id` is kept in, of whichever kind: the newer, should a replace across kinds have left both.
fn find(dir: &Path, id: &str) -> WisResult<Option<PathBuf>> {
    let mut kept: Option<(SystemTime, PathBuf)> = None;
    for ext in SCENE_FILE_EXTENSIONS {
        let path = path_of(dir, id, ext)?;
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let when = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if meta.is_file() && kept.as_ref().is_none_or(|(newest, _)| when > *newest) {
            kept = Some((when, path));
        }
    }

    Ok(kept.map(|(_, path)| path))
}

fn version_of(text: &str) -> String {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// The file's text, read no further than the size cap; only a plain file is opened, as a pipe would block.
fn read_text(path: &Path) -> WisResult<String> {
    let gone = |err: std::io::Error| match err.kind() {
        ErrorKind::NotFound => invalid(GONE),
        _ => invalid(format!("read the scene file: {err}")),
    };
    if !fs::metadata(path).map_err(gone)?.is_file() {
        return Err(invalid("not a scene file"));
    }

    let mut text = String::new();
    File::open(path)
        .and_then(|file| {
            file.take(MAX_REEL_FILE_BYTES as u64 + 1)
                .read_to_string(&mut text)
        })
        .map_err(gone)?;
    if text.len() > MAX_REEL_FILE_BYTES {
        return Err(invalid("scene file is too large"));
    }

    Ok(text)
}

fn read(path: &Path) -> WisResult<SceneFile> {
    parse_scene_file(&read_text(path)?)
}

/// Visits every scene file kept, the newer one per id, with its text; files that do not read are left alone and
/// logged.
fn each_kept(dir: &Path, mut visit: impl FnMut(SceneFileInfo, &str)) -> WisResult<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(invalid(format!("read the scenes folder: {err}"))),
    };
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(err) => {
                log::warn!("scenes folder entry skipped: {err}");
                continue;
            }
        };
        let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        let ours = path
            .extension()
            .is_some_and(|ext| SCENE_FILE_EXTENSIONS.iter().any(|e| ext == *e));
        if !ours || !is_drop_scene_id(&id) {
            continue;
        }
        if find(dir, &id)?.as_ref() != Some(&path) {
            log::warn!("scene file {id}: an older file of another kind is left beside it");
            continue;
        }

        match read_text(&path).and_then(|text| Ok((parse_scene_file(&text)?, text))) {
            Ok((scene, text)) => visit(
                SceneFileInfo {
                    name: scene.name().to_string(),
                    kind: SceneKind::from(&scene),
                    version: version_of(&text),
                    id,
                },
                &text,
            ),
            Err(err) => log::warn!("scene file {id} skipped: {err}"),
        }
    }

    Ok(())
}

/// Every scene file that reads, by name.
fn library(dir: &Path) -> WisResult<Vec<SceneFileInfo>> {
    let mut files = Vec::new();
    each_kept(dir, |info, _| files.push(info))?;
    files.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });

    Ok(files)
}

/// Writes `text` beside the file and moves it into place, so a reader never sees half a file.
fn write(dir: &Path, id: &str, ext: &str, text: &str) -> WisResult<()> {
    let path = path_of(dir, id, ext)?;
    let partial = dir.join(format!("{id}.{}.part", uuid::Uuid::new_v4().simple()));
    let written = File::create_new(&partial)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())
                .and_then(|()| file.sync_all())
        })
        .and_then(|()| held_files::rename(&partial, &path));
    if let Err(err) = written {
        if let Err(left) = fs::remove_file(&partial) {
            if left.kind() != ErrorKind::NotFound {
                log::warn!("scene file {id}: partial file left: {left}");
            }
        }
        return Err(invalid(format!("keep the scene file: {err}")));
    }

    Ok(())
}

/// Keeps `text`, replacing the scene file of the same name if there is one, of either kind.
fn add(dir: &Path, text: &str) -> WisResult<SceneFileInfo> {
    let scene = parse_scene_file(text)?;
    let _one_at_a_time = LIBRARY.lock().unwrap_or_else(PoisonError::into_inner);
    fs::create_dir_all(dir).map_err(|err| invalid(format!("create the scenes folder: {err}")))?;
    let files = library(dir)?;
    let id = match files.iter().find(|f| f.name == scene.name()) {
        Some(same) => same.id.clone(),
        None if files.len() >= MAX_SCENE_FILES => {
            return Err(invalid(format!(
                "Wis keeps up to {MAX_SCENE_FILES} scene files; remove one first"
            )));
        }
        None => new_drop_scene_id(),
    };
    write(dir, &id, scene.extension(), text)?;
    for ext in SCENE_FILE_EXTENSIONS
        .into_iter()
        .filter(|e| *e != scene.extension())
    {
        if let Err(err) = remove_file(&path_of(dir, &id, ext)?) {
            log::warn!("scene file {id}: {err}");
        }
    }

    Ok(SceneFileInfo {
        id,
        name: scene.name().to_string(),
        kind: SceneKind::from(&scene),
        version: version_of(text),
    })
}

fn remove_file(path: &Path) -> WisResult<()> {
    match held_files::remove(path) {
        Err(err) if err.kind() != ErrorKind::NotFound => {
            Err(invalid(format!("remove the scene file: {err}")))
        }
        _ => Ok(()),
    }
}

fn remove(dir: &Path, id: &str) -> WisResult<()> {
    let paths = SCENE_FILE_EXTENSIONS.map(|ext| path_of(dir, id, ext));
    let _one_at_a_time = LIBRARY.lock().unwrap_or_else(PoisonError::into_inner);
    for path in paths {
        remove_file(&path?)?;
    }

    Ok(())
}

/// Refuses a drop-in background whose file is not in the library. Best effort: a file removed just after leaves a
/// dangling id, which draws nothing, as one restored from a backup does.
fn refuse_missing(dir: &Path, background: Option<&Background>) -> WisResult<()> {
    match background {
        Some(Background::Scene(scene))
            if is_drop_scene_id(&scene.scene) && find(dir, &scene.scene)?.is_none() =>
        {
            Err(invalid(GONE))
        }
        _ => Ok(()),
    }
}

/// [`refuse_missing`] for a background a workspace is picking.
pub(crate) async fn check_picked(
    app: &AppHandle,
    background: Option<&Background>,
) -> WisResult<()> {
    let Some(Background::Scene(scene)) = background else {
        return Ok(());
    };
    if !is_drop_scene_id(&scene.scene) {
        return Ok(());
    }
    let (dir, picked) = (scenes_path(app)?, background.cloned());
    on_disk(move || refuse_missing(&dir, picked.as_ref())).await
}

fn changed(app: &AppHandle) {
    if let Err(err) = app.emit(CHANGED, ()) {
        log::warn!("emit {CHANGED} failed: {err}");
    }
}

async fn on_disk<T: Send + 'static>(
    job: impl FnOnce() -> WisResult<T> + Send + 'static,
) -> WisResult<T> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|err| invalid(format!("scene files: {err}")))?
}

#[tauri::command]
pub async fn list_scene_files(app: AppHandle) -> WisResult<Vec<SceneFileInfo>> {
    let dir = scenes_path(&app)?;
    on_disk(move || library(&dir)).await
}

/// Reads a file the user chose without keeping it, so the shell can build its shader first.
#[tauri::command]
pub async fn check_scene_file(text: String) -> WisResult<SceneFile> {
    on_disk(move || parse_scene_file(&text)).await
}

#[tauri::command]
pub async fn add_scene_file(app: AppHandle, text: String) -> WisResult<SceneFileInfo> {
    let dir = scenes_path(&app)?;
    let added = on_disk(move || add(&dir, &text)).await?;
    changed(&app);
    Ok(added)
}

#[tauri::command]
pub async fn read_scene_file(app: AppHandle, id: String) -> WisResult<SceneFile> {
    let dir = scenes_path(&app)?;
    on_disk(move || read(&find(&dir, &id)?.ok_or_else(|| invalid(GONE))?)).await
}

/// Takes the scene out of every workspace, then deletes its file.
#[tauri::command]
pub async fn remove_scene_file(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> WisResult<()> {
    let dir = scenes_path(&app)?;
    if !is_drop_scene_id(&id) {
        return Err(invalid("not a scene file id"));
    }
    let gone = id.clone();
    mutate_immediate(&app, &state, move |s| Ok((s.without_scene(&gone), ()))).await?;
    on_disk(move || remove(&dir, &id)).await?;
    changed(&app);
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use wis_core::SceneBackground;

    pub(super) fn shader_path(dir: &Path, id: &str) -> PathBuf {
        path_of(dir, id, "wisscene").unwrap()
    }

    pub(super) fn glsl(file: SceneFile) -> String {
        match file {
            SceneFile::Shader(scene) => scene.glsl,
            other => panic!("expected a shader, got {other:?}"),
        }
    }

    pub(super) fn reel(name: &str) -> String {
        format!("wisreel 1\nname: {name}\nfps: 4\n---\n o\n---\n O\n")
    }

    pub(super) struct Scratch(pub(super) PathBuf);

    impl Scratch {
        pub(super) fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("wis-scene-files-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub(super) fn scene(name: &str) -> String {
        format!(
            "// wisscene 1\n// name: {name}\n// ramp: \" .#\"\n\
             vec4 scene(vec2 c, vec2 g, float t, inout int r, inout vec3 b) {{ return vec4(0.0); }}\n"
        )
    }

    pub(super) fn names(dir: &Path) -> Vec<String> {
        library(dir).unwrap().into_iter().map(|f| f.name).collect()
    }

    fn message(err: WisError) -> String {
        match err {
            WisError::InvalidInput { message } => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    pub(super) fn left_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn added_files_are_listed_by_name_and_read_back() {
        let scratch = Scratch::new();
        let lava = add(&scratch.0, &scene("lava")).unwrap();
        add(&scratch.0, &scene("Aurora two")).unwrap();
        assert!(is_drop_scene_id(&lava.id));
        assert_eq!(names(&scratch.0), ["Aurora two", "lava"]);
        assert_eq!(
            glsl(read(&shader_path(&scratch.0, &lava.id)).unwrap()),
            scene("lava")
        );
        assert_eq!(left_in(&scratch.0).len(), 2, "no partial files are left");
    }

    #[test]
    fn a_file_with_the_same_name_replaces_the_one_kept_keeping_its_id_with_a_new_version() {
        let scratch = Scratch::new();
        let first = add(&scratch.0, &scene("Lava")).unwrap();
        let newer = scene("Lava").replace("0.0", "1.0");
        let second = add(&scratch.0, &newer).unwrap();
        assert_eq!(second.id, first.id);
        assert_ne!(second.version, first.version);
        assert_eq!(library(&scratch.0).unwrap(), std::slice::from_ref(&second));
        assert_eq!(
            glsl(read(&shader_path(&scratch.0, &first.id)).unwrap()),
            newer
        );
    }

    #[test]
    fn adds_at_once_keep_one_file_of_a_name() {
        let scratch = Scratch::new();
        let dir = scratch.0.clone();
        let adds: Vec<_> = (0..8)
            .map(|_| {
                let dir = dir.clone();
                std::thread::spawn(move || add(&dir, &scene("Lava")).unwrap().id)
            })
            .collect();
        let ids: Vec<String> = adds.into_iter().map(|a| a.join().unwrap()).collect();
        assert!(ids.iter().all(|id| *id == ids[0]));
        assert_eq!(left_in(&scratch.0), [format!("{}.wisscene", ids[0])]);
    }

    #[test]
    fn a_bad_file_is_refused_and_nothing_is_kept() {
        let scratch = Scratch::new();
        assert!(add(&scratch.0, "// wisscene 1\n// name: A\n").is_err());
        assert!(left_in(&scratch.0).is_empty());
    }

    #[test]
    fn a_failed_write_leaves_no_partial_file() {
        let scratch = Scratch::new();
        let id = new_drop_scene_id();
        // A folder where the file should go: the move into place fails.
        fs::create_dir(shader_path(&scratch.0, &id)).unwrap();
        assert!(
            message(write(&scratch.0, &id, "wisscene", &scene("Lava")).unwrap_err())
                .starts_with("keep the scene file: ")
        );
        assert_eq!(left_in(&scratch.0), [format!("{id}.wisscene")]);
    }

    #[test]
    fn the_library_holds_a_limited_number_of_files_but_a_replacement_still_fits() {
        let scratch = Scratch::new();
        for i in 0..MAX_SCENE_FILES {
            add(&scratch.0, &scene(&format!("Scene {i}"))).unwrap();
        }
        let refused = message(add(&scratch.0, &scene("One more")).unwrap_err());
        assert_eq!(
            refused,
            format!("Wis keeps up to {MAX_SCENE_FILES} scene files; remove one first")
        );
        add(&scratch.0, &scene("Scene 3")).unwrap();
    }

    #[test]
    fn files_that_do_not_read_or_are_not_scene_files_are_left_out() {
        let scratch = Scratch::new();
        add(&scratch.0, &scene("Kept")).unwrap();
        fs::write(scratch.0.join("drop-0123456789ab.wisscene"), "not a scene").unwrap();
        fs::write(scratch.0.join("notes.wisscene"), scene("Stray")).unwrap();
        fs::write(scratch.0.join("drop-0123456789ac.txt"), scene("Text")).unwrap();
        fs::write(scratch.0.join("drop-0123456789ad.part"), scene("Half")).unwrap();
        fs::create_dir(scratch.0.join("drop-0123456789ae.wisscene")).unwrap();
        assert_eq!(names(&scratch.0), ["Kept"]);
        assert!(library(&scratch.0.join("missing")).unwrap().is_empty());
    }

    #[test]
    fn a_file_grown_too_large_on_disk_is_refused_when_read() {
        let scratch = Scratch::new();
        let path = shader_path(&scratch.0, "drop-0123456789ab");
        fs::write(&path, scene("Big") + &" ".repeat(MAX_REEL_FILE_BYTES)).unwrap();
        assert_eq!(message(read(&path).unwrap_err()), "scene file is too large");
        assert_eq!(
            message(read(&scratch.0.join("drop-0123456789ac.wisscene")).unwrap_err()),
            GONE
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_named_like_a_scene_file_is_never_opened() {
        let scratch = Scratch::new();
        let pipe = shader_path(&scratch.0, "drop-0123456789ab");
        let made = std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap();
        assert!(made.success());
        // Opening a pipe with no writer would block, so the read runs aside and must answer at once.
        let (tx, rx) = std::sync::mpsc::channel();
        let dir = scratch.0.clone();
        std::thread::spawn(move || {
            let _ = tx.send((
                library(&dir).map(|l| l.len()),
                read(&pipe).map(|s| s.name().to_string()),
            ));
        });
        let (listed, read) = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the read blocked");
        assert_eq!(listed.unwrap(), 0);
        assert_eq!(message(read.unwrap_err()), "not a scene file");
    }

    #[test]
    fn ids_that_are_not_drop_ids_never_reach_the_folder() {
        let scratch = Scratch::new();
        for id in ["../settings", "drop-../../x", "aurora", ""] {
            assert!(path_of(&scratch.0, id, "wisscene").is_err(), "{id}");
            assert!(remove(&scratch.0, id).is_err(), "{id}");
        }
    }

    #[test]
    fn removing_deletes_the_file_and_a_missing_one_is_not_an_error() {
        let scratch = Scratch::new();
        let lava = add(&scratch.0, &scene("Lava")).unwrap();
        remove(&scratch.0, &lava.id).unwrap();
        assert!(library(&scratch.0).unwrap().is_empty());
        remove(&scratch.0, &lava.id).unwrap();
        assert_eq!(
            message(read(&shader_path(&scratch.0, &lava.id)).unwrap_err()),
            GONE
        );
    }

    #[test]
    fn reels_are_kept_listed_and_read_beside_shaders() {
        let scratch = Scratch::new();
        let nap = add(&scratch.0, &reel("Nap")).unwrap();
        add(&scratch.0, &scene("Lava")).unwrap();
        assert_eq!(nap.kind, SceneKind::Reel);
        assert_eq!(
            left_in(&scratch.0)
                .iter()
                .filter(|f| f.ends_with(".wisreel"))
                .count(),
            1
        );
        let kinds: Vec<_> = library(&scratch.0)
            .unwrap()
            .into_iter()
            .map(|f| (f.name, f.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                ("Lava".into(), SceneKind::Shader),
                ("Nap".into(), SceneKind::Reel)
            ]
        );
        let path = find(&scratch.0, &nap.id).unwrap().unwrap();
        assert!(matches!(read(&path).unwrap(), SceneFile::Reel(r) if r.frames.len() == 2));
    }

    #[test]
    fn a_reel_of_a_shader_s_name_replaces_it_under_the_same_id() {
        let scratch = Scratch::new();
        let lava = add(&scratch.0, &scene("Lava")).unwrap();
        let replaced = add(&scratch.0, &reel("Lava")).unwrap();
        assert_eq!(
            (replaced.id.as_str(), replaced.kind),
            (lava.id.as_str(), SceneKind::Reel)
        );
        assert_eq!(left_in(&scratch.0), [format!("{}.wisreel", lava.id)]);
        remove(&scratch.0, &lava.id).unwrap();
        assert!(left_in(&scratch.0).is_empty());
    }

    #[test]
    fn a_shader_of_a_reel_s_name_replaces_it_under_the_same_id() {
        let scratch = Scratch::new();
        let nap = add(&scratch.0, &reel("Nap")).unwrap();
        let replaced = add(&scratch.0, &scene("Nap")).unwrap();
        assert_eq!(
            (replaced.id.as_str(), replaced.kind),
            (nap.id.as_str(), SceneKind::Shader)
        );
        assert_eq!(left_in(&scratch.0), [format!("{}.wisscene", nap.id)]);
    }

    #[test]
    fn both_kinds_left_under_one_id_count_as_the_newer_alone() {
        let scratch = Scratch::new();
        let id = "drop-0123456789ab";
        let (old, new) = (
            shader_path(&scratch.0, id),
            path_of(&scratch.0, id, "wisreel").unwrap(),
        );
        fs::write(&old, scene("Old")).unwrap();
        fs::write(&new, reel("New")).unwrap();
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(then)
            .unwrap();
        assert_eq!(find(&scratch.0, id).unwrap(), Some(new.clone()));
        let listed: Vec<_> = library(&scratch.0)
            .unwrap()
            .into_iter()
            .map(|f| (f.id, f.name))
            .collect();
        assert_eq!(listed, [(id.to_string(), "New".to_string())]);
        // Turned the other way, the shader is the one.
        File::options()
            .write(true)
            .open(&new)
            .unwrap()
            .set_modified(then - std::time::Duration::from_secs(60))
            .unwrap();
        assert_eq!(find(&scratch.0, id).unwrap(), Some(old));
        assert_eq!(names(&scratch.0), ["Old"]);
    }

    #[test]
    fn a_workspace_may_pick_only_a_drop_in_that_is_kept() {
        let scratch = Scratch::new();
        let kept = add(&scratch.0, &scene("Lava")).unwrap();
        let pick = |id: &str| {
            Background::Scene(SceneBackground {
                scene: id.into(),
                dim: 0,
                options: Default::default(),
            })
        };
        refuse_missing(&scratch.0, Some(&pick(&kept.id))).unwrap();
        let nap = add(&scratch.0, &reel("Nap")).unwrap();
        refuse_missing(&scratch.0, Some(&pick(&nap.id))).unwrap();
        refuse_missing(&scratch.0, Some(&pick("aurora"))).unwrap();
        refuse_missing(&scratch.0, None).unwrap();
        let missing = refuse_missing(&scratch.0, Some(&pick("drop-0123456789ab"))).unwrap_err();
        assert_eq!(message(missing), GONE);
    }
}
