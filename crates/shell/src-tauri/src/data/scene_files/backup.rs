//! Scene files in a backup: every kept file whole on export, and on restore a merge into the library that says
//! where each file went.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::PoisonError;

use tauri::AppHandle;
use wis_core::library::backup_scenes::SceneFileBackup;
use wis_core::{new_drop_scene_id, parse_scene_file, WisResult, MAX_SCENE_FILES};

use super::{
    changed, each_kept, find, invalid, library, on_disk, scenes_path, version_of, write,
    SceneFileInfo, SceneKind, LIBRARY,
};

/// The kept scene files, whole, for a backup.
fn backed_up(dir: &Path) -> WisResult<Vec<SceneFileBackup>> {
    let mut files = Vec::new();
    each_kept(dir, |info, text| {
        files.push(SceneFileBackup {
            id: info.id,
            text: text.to_string(),
        })
    })?;

    Ok(files)
}

/// What a restore did with a backup's scene files: how many it added and left out, and each one now kept under
/// another id.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Restored {
    pub added: usize,
    pub skipped: usize,
    pub renamed: BTreeMap<String, String>,
}

/// Brings a backup's scene files into the library. One whose name is kept already is that one; the rest are added
/// under their own ids, or fresh ones should theirs be taken, while there is room. Files this build cannot read, or
/// that cannot be written, are skipped.
fn restore(dir: &Path, files: &[SceneFileBackup]) -> WisResult<Restored> {
    let _one_at_a_time = LIBRARY.lock().unwrap_or_else(PoisonError::into_inner);
    fs::create_dir_all(dir).map_err(|err| invalid(format!("create the scenes folder: {err}")))?;
    let mut kept = library(dir)?;
    let mut restored = Restored::default();
    for file in files {
        let scene = match parse_scene_file(&file.text) {
            Ok(scene) => scene,
            Err(err) => {
                log::warn!("backed-up scene file {} skipped: {err}", file.id);
                restored.skipped += 1;
                continue;
            }
        };
        let id = match kept.iter().find(|f| f.name == scene.name()) {
            Some(same) => same.id.clone(),
            None if kept.len() >= MAX_SCENE_FILES => {
                log::warn!(
                    "backed-up scene file {} skipped: the library is full",
                    file.id
                );
                restored.skipped += 1;
                continue;
            }
            None => {
                let id = match find(dir, &file.id)? {
                    Some(_) => new_drop_scene_id(),
                    None => file.id.clone(),
                };
                if let Err(err) = write(dir, &id, scene.extension(), &file.text) {
                    log::warn!("backed-up scene file {} skipped: {err}", file.id);
                    restored.skipped += 1;
                    continue;
                }
                kept.push(SceneFileInfo {
                    id: id.clone(),
                    name: scene.name().to_string(),
                    kind: SceneKind::from(&scene),
                    version: version_of(&file.text),
                });
                restored.added += 1;
                id
            }
        };
        if id != file.id {
            restored.renamed.insert(file.id.clone(), id);
        }
    }

    Ok(restored)
}

pub(crate) async fn for_backup(app: &AppHandle) -> WisResult<Vec<SceneFileBackup>> {
    let dir = scenes_path(app)?;
    on_disk(move || backed_up(&dir)).await
}

/// [`restore`], which never fails should the library not open or if every file is left out.
pub(crate) async fn from_backup(app: &AppHandle, files: Vec<SceneFileBackup>) -> Restored {
    let count = files.len();
    let restored = match scenes_path(app) {
        Ok(dir) => on_disk(move || restore(&dir, &files)).await,
        Err(err) => Err(err),
    };
    match restored {
        Ok(restored) => {
            if restored.added > 0 {
                changed(app);
            }
            restored
        }
        Err(err) => {
            log::warn!("backed-up scene files left out: {err}");
            Restored {
                skipped: count,
                ..Restored::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::scene_files::tests::{glsl, names, reel, scene, shader_path, Scratch};
    use crate::data::scene_files::{add, is_drop_scene_id, read};

    fn backed(id: &str, text: String) -> SceneFileBackup {
        SceneFileBackup {
            id: id.into(),
            text,
        }
    }

    #[test]
    fn a_backup_takes_every_kept_file_whole() {
        let scratch = Scratch::new();
        let lava = add(&scratch.0, &scene("Lava")).unwrap();
        let nap = add(&scratch.0, &reel("Nap")).unwrap();
        fs::write(scratch.0.join("drop-0123456789ab.wisscene"), "not a scene").unwrap();
        let mut files = backed_up(&scratch.0).unwrap();
        files.sort_by(|a, b| a.id.cmp(&b.id));
        let mut expected = vec![
            backed(&lava.id, scene("Lava")),
            backed(&nap.id, reel("Nap")),
        ];
        expected.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(files, expected);
    }

    #[test]
    fn a_restore_keeps_files_by_name_adds_the_rest_and_says_where_each_went() {
        let scratch = Scratch::new();
        let mine = add(&scratch.0, &scene("Lava")).unwrap();
        let other = add(&scratch.0, &scene("Other")).unwrap();
        let files = [
            // Kept already under another id: the kept one stands.
            backed("drop-aaaaaaaaaaaa", scene("Lava").replace("0.0", "1.0")),
            // New, under an id that is free.
            backed("drop-bbbbbbbbbbbb", reel("Nap")),
            // New, but its id is taken by another file.
            backed(&other.id, scene("Tide")),
            // Unreadable here, as from a newer Wis.
            backed("drop-cccccccccccc", "wisreel 9\n".into()),
        ];
        let restored = restore(&scratch.0, &files).unwrap();
        assert_eq!((restored.added, restored.skipped), (2, 1));
        assert_eq!(restored.renamed.get("drop-aaaaaaaaaaaa"), Some(&mine.id));
        assert!(!restored.renamed.contains_key("drop-bbbbbbbbbbbb"));
        let tide = restored
            .renamed
            .get(&other.id)
            .expect("a fresh id for Tide")
            .clone();
        assert!(is_drop_scene_id(&tide) && tide != other.id);
        assert_eq!(names(&scratch.0), ["Lava", "Nap", "Other", "Tide"]);
        assert_eq!(
            glsl(read(&shader_path(&scratch.0, &mine.id)).unwrap()),
            scene("Lava")
        );
        assert_eq!(
            glsl(read(&shader_path(&scratch.0, &other.id)).unwrap()),
            scene("Other")
        );
        assert!(!restored.renamed.contains_key("drop-cccccccccccc"));
    }

    #[test]
    fn a_restore_adds_no_more_than_the_library_holds() {
        let scratch = Scratch::new();
        for i in 0..MAX_SCENE_FILES - 1 {
            add(&scratch.0, &scene(&format!("Scene {i}"))).unwrap();
        }
        let files = [
            backed("drop-aaaaaaaaaaaa", scene("One")),
            backed("drop-bbbbbbbbbbbb", scene("Two")),
        ];
        let restored = restore(&scratch.0, &files).unwrap();
        assert_eq!((restored.added, restored.skipped), (1, 1));
        assert_eq!(library(&scratch.0).unwrap().len(), MAX_SCENE_FILES);
        assert!(restored.renamed.is_empty());
    }

    #[test]
    fn a_name_twice_in_a_backup_or_kept_as_another_kind_comes_to_one_file() {
        let scratch = Scratch::new();
        let mine = add(&scratch.0, &scene("Lava")).unwrap();
        let files = [
            backed("drop-aaaaaaaaaaaa", reel("Lava")),
            backed("drop-bbbbbbbbbbbb", reel("Nap")),
            backed("drop-cccccccccccc", scene("Nap")),
        ];
        let restored = restore(&scratch.0, &files).unwrap();
        assert_eq!((restored.added, restored.skipped), (1, 0));
        assert_eq!(restored.renamed.get("drop-aaaaaaaaaaaa"), Some(&mine.id));
        assert_eq!(
            restored
                .renamed
                .get("drop-cccccccccccc")
                .map(String::as_str),
            Some("drop-bbbbbbbbbbbb")
        );
        assert_eq!(names(&scratch.0), ["Lava", "Nap"]);
        assert_eq!(
            glsl(read(&shader_path(&scratch.0, &mine.id)).unwrap()),
            scene("Lava")
        );
    }

    #[test]
    fn restoring_again_adds_nothing_and_says_the_same() {
        let scratch = Scratch::new();
        add(&scratch.0, &scene("Lava")).unwrap();
        let files = [
            backed("drop-aaaaaaaaaaaa", scene("Lava")),
            backed("drop-bbbbbbbbbbbb", reel("Nap")),
        ];
        let first = restore(&scratch.0, &files).unwrap();
        let again = restore(&scratch.0, &files).unwrap();
        assert_eq!((again.added, again.skipped), (0, 0));
        assert_eq!(again.renamed, first.renamed);
        assert_eq!(names(&scratch.0), ["Lava", "Nap"]);
    }
}
