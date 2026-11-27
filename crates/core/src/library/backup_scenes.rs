//! Drop-in scene files in a backup, taken with the workspaces. Each is kept whole. Only their ids are checked here,
//! as they name files and the restored workspaces follow them: a file this build cannot read, or one the library has
//! no room for, is skipped on restore.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::appearance::scene_file::{invalid, is_drop_scene_id};
use crate::error::WisResult;
use crate::workspaces::workspace::Workspace;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneFileBackup {
    pub id: String,
    pub text: String,
}

pub fn check_scene_files(files: &[SceneFileBackup]) -> WisResult<()> {
    let mut ids = HashSet::new();
    if files
        .iter()
        .any(|file| !is_drop_scene_id(&file.id) || !ids.insert(file.id.as_str()))
    {
        return Err(invalid("a backup's scene files need their own drop-in ids"));
    }

    Ok(())
}

/// `workspaces` showing or remembering a scene under its new id, where a restore kept it under another.
pub fn rename_scenes(
    workspaces: &[Workspace],
    renamed: &BTreeMap<String, String>,
) -> Vec<Workspace> {
    workspaces
        .iter()
        .map(|w| w.with_scenes_renamed(renamed))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance::background::{Background, SceneBackground};
    use crate::appearance::reel_file::MAX_REEL_FILE_BYTES;
    use crate::appearance::scene_file::MAX_SCENE_FILES;
    use crate::error::WisError;
    use crate::workspaces::workspace::AccentColor;

    fn file(id: &str) -> SceneFileBackup {
        SceneFileBackup {
            id: id.into(),
            text: "wisreel 1\nname: A\n---\nx\n".into(),
        }
    }

    fn refusal(files: &[SceneFileBackup]) -> String {
        match check_scene_files(files) {
            Err(WisError::InvalidInput { message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn scene(id: &str) -> SceneBackground {
        SceneBackground {
            scene: id.into(),
            dim: 20,
            options: Default::default(),
        }
    }

    #[test]
    fn backed_up_files_are_checked_by_their_ids_alone() {
        check_scene_files(&[file("drop-0123456789ab"), file("drop-0123456789ac")]).unwrap();
        // Text this build cannot read, and more files than the library holds, are left for the restore to skip.
        let newer = SceneFileBackup {
            text: "wisreel 9\n".into(),
            ..file("drop-0123456789ab")
        };
        check_scene_files(&[newer]).unwrap();
        let big = SceneFileBackup {
            text: " ".repeat(MAX_REEL_FILE_BYTES + 1),
            ..file("drop-0123456789ab")
        };
        check_scene_files(&[big]).unwrap();
        let many: Vec<_> = (0..=MAX_SCENE_FILES)
            .map(|i| file(&format!("drop-{i:012x}")))
            .collect();
        check_scene_files(&many).unwrap();
        let ids = "a backup's scene files need their own drop-in ids";
        assert_eq!(refusal(&[file("aurora")]), ids);
        assert_eq!(
            refusal(&[file("drop-0123456789ab"), file("drop-0123456789ab")]),
            ids
        );
    }

    #[test]
    fn a_payload_carries_its_scene_files_checked_and_an_older_one_has_none() {
        use crate::library::backup::BackupPayload;
        let payload = BackupPayload {
            scene_files: Some(vec![file("drop-0123456789ab")]),
            ..Default::default()
        };
        let json = serde_json::to_string(&payload).unwrap();
        let back: BackupPayload = serde_json::from_str(&json).unwrap();
        assert_eq!(back.scene_files, payload.scene_files);
        let older: BackupPayload = serde_json::from_str("{}").unwrap();
        assert_eq!(older.scene_files, None);
        assert!(!serde_json::to_string(&older)
            .unwrap()
            .contains("scene_files"));
        let bad = BackupPayload {
            scene_files: Some(vec![file("lava")]),
            ..Default::default()
        };
        match bad.validate() {
            Err(WisError::InvalidInput { message }) => {
                assert_eq!(message, "a backup's scene files need their own drop-in ids")
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn restored_workspaces_follow_their_scenes_to_the_ids_kept() {
        let mut shown = Workspace::new("A".into(), AccentColor::Primary);
        shown.background = Some(Background::Scene(scene("drop-0123456789ab")));
        shown.background_drafts.scene = Some(scene("drop-0123456789ac"));
        let mut other = Workspace::new("B".into(), AccentColor::Mint);
        other.background = Some(Background::Scene(scene("fuji")));
        let renamed = BTreeMap::from([
            (
                "drop-0123456789ab".to_string(),
                "drop-aaaaaaaaaaaa".to_string(),
            ),
            (
                "drop-0123456789ac".to_string(),
                "drop-bbbbbbbbbbbb".to_string(),
            ),
        ]);

        let out = rename_scenes(&[shown.clone(), other.clone()], &renamed);
        assert_eq!(
            out[0].background,
            Some(Background::Scene(scene("drop-aaaaaaaaaaaa")))
        );
        assert_eq!(
            out[0].background_drafts.scene,
            Some(scene("drop-bbbbbbbbbbbb"))
        );
        assert_eq!(out[1], other);
        assert_eq!(rename_scenes(&[shown.clone()], &BTreeMap::new()), [shown]);
    }
}
