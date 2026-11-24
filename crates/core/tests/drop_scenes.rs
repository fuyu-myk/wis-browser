//! Removing a drop-in scene takes it out of every workspace in one step, keeping the rest of each workspace's scene
//! setup, its dim and its picks for the built-in scenes.

use wis_core::{AccentColor, Background, BrowserState, SceneBackground, SCENES};

const DROP: &str = "drop-0123456789ab";

fn scene(id: &str) -> Background {
    Background::Scene(SceneBackground {
        scene: id.into(),
        dim: 10,
        options: Default::default(),
    })
}

#[test]
fn removing_a_drop_in_clears_it_from_the_workspaces_showing_it_and_their_remembered_setup() {
    let s0 = BrowserState::new_with_defaults();
    let (s1, a) = s0.with_new_workspace("A".into(), AccentColor::Primary);
    let (s2, b) = s1.with_new_workspace("B".into(), AccentColor::Mint);
    let (s3, c) = s2.with_new_workspace("C".into(), AccentColor::Rose);
    let s4 = s3
        .with_workspace_background(a.id, Some(scene(DROP)))
        .unwrap()
        .with_workspace_background(b.id, Some(scene(DROP)))
        .unwrap()
        .with_workspace_background(b.id, Some(scene("aurora")))
        .unwrap()
        .with_workspace_background(c.id, Some(scene("fuji")))
        .unwrap();

    let s5 = s4.without_scene(DROP);
    let ws = |id| s5.workspace(id).unwrap().clone();
    assert_eq!(ws(a.id).background, None);
    let kept = ws(a.id).background_drafts.scene.unwrap();
    assert_eq!((kept.scene.as_str(), kept.dim), (SCENES[0], 10));
    // B shows the Aurora now but remembered the drop-in as its last scene setup until the Aurora replaced it.
    assert_eq!(ws(b.id).background, Some(scene("aurora")));
    assert_eq!(
        ws(b.id).background_drafts.scene.map(|s| s.scene),
        Some("aurora".into())
    );
    assert_eq!(ws(c.id), s4.workspace(c.id).unwrap().clone());
}

#[test]
fn a_drop_in_kept_only_in_a_workspace_s_remembered_setup_is_swapped_there_too() {
    let s0 = BrowserState::new_with_defaults();
    let (s1, a) = s0.with_new_workspace("A".into(), AccentColor::Primary);
    let s2 = s1
        .with_workspace_background(a.id, Some(scene(DROP)))
        .unwrap()
        .with_workspace_background(a.id, None)
        .unwrap();
    assert!(s2
        .workspace(a.id)
        .unwrap()
        .background_drafts
        .scene
        .is_some());

    let s3 = s2.without_scene(DROP);
    let kept = s3
        .workspace(a.id)
        .unwrap()
        .background_drafts
        .scene
        .clone()
        .unwrap();
    assert_eq!((kept.scene.as_str(), kept.dim), (SCENES[0], 10));
    assert_eq!(s3.without_scene(DROP), s3);
}
