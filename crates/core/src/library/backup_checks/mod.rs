//! What a backup may bring in. A backup file is untrusted input.

use std::collections::HashSet;
use std::hash::Hash;

use crate::appearance::background::is_valid_hex_color;
use crate::appearance::icon::parse_icon_ref;
use crate::library::backup::ProfileBackup;
use crate::library::backup_merge::{merge_profile, Merged};
use crate::state::BrowserState;
use crate::workspaces::workspace::Workspace;
use crate::{WisError, WisResult};

mod clean;
mod sensitive;

pub(super) use clean::cleaned;
pub use sensitive::{held, hold_global, hold_joined, hold_new, hold_settings, Held, HeldContainer};

pub const MAX_BACKUP_WORKSPACES: usize = 100;
pub const MAX_BACKUP_CONTAINERS: usize = 1_000;
pub const MAX_BACKUP_TABS: usize = 10_000;
pub const MAX_BACKUP_TAB_FOLDERS: usize = 10_000;
pub const MAX_BACKUP_CANVASES: usize = 1_000;
/// Per workspace.
pub const MAX_BACKUP_BOOKMARKS: usize = 100_000;
/// Per workspace.
pub const MAX_BACKUP_BOOKMARK_FOLDERS: usize = 20_000;
/// Per workspace; an export takes the newest this many.
pub const MAX_BACKUP_HISTORY: usize = 10_000;
/// For a new backup; a restore takes any passphrase.
pub const MIN_PASSPHRASE_CHARS: usize = 12;

pub fn check_passphrase(passphrase: &str) -> WisResult<()> {
    if passphrase.trim().chars().count() >= MIN_PASSPHRASE_CHARS {
        return Ok(());
    }
    Err(WisError::InvalidInput {
        message: format!("use a passphrase of at least {MIN_PASSPHRASE_CHARS} characters"),
    })
}

pub fn check_counts(profile: &ProfileBackup) -> WisResult<()> {
    let folders = profile.workspaces.iter().map(|w| w.tab_folders.len()).sum();
    let canvases = profile.canvases.iter().map(|set| set.canvases.len()).sum();
    let limits = [
        (
            profile.workspaces.len(),
            MAX_BACKUP_WORKSPACES,
            "workspaces",
        ),
        (
            profile.containers.len(),
            MAX_BACKUP_CONTAINERS,
            "containers",
        ),
        (profile.tabs.len(), MAX_BACKUP_TABS, "tabs"),
        (folders, MAX_BACKUP_TAB_FOLDERS, "tab folders"),
        (canvases, MAX_BACKUP_CANVASES, "canvases"),
        (
            most(profile.bookmarks.iter().map(|set| set.bookmarks.len())),
            MAX_BACKUP_BOOKMARKS,
            "bookmarks in one workspace",
        ),
        (
            most(profile.bookmarks.iter().map(|set| set.folders.len())),
            MAX_BACKUP_BOOKMARK_FOLDERS,
            "bookmark folders in one workspace",
        ),
        (
            most(profile.history.iter().map(|set| set.entries.len())),
            MAX_BACKUP_HISTORY,
            "history entries in one workspace",
        ),
    ];
    match limits.iter().find(|(count, max, _)| count > max) {
        Some((_, max, what)) => Err(WisError::InvalidInput {
            message: format!("a backup holds at most {} {what}", grouped(*max)),
        }),
        None => Ok(()),
    }
}

/// Counts, ids a genuine backup never repeats, and workspace settings checked
/// as editing them checks them.
pub(super) fn check_profile(profile: &ProfileBackup) -> WisResult<()> {
    check_counts(profile)?;
    let workspaces = &profile.workspaces;
    let once = unique(workspaces.iter().map(|w| w.id))
        && unique(profile.containers.iter().map(|c| c.id))
        && unique(profile.tabs.iter().map(|t| t.id))
        && unique(workspaces.iter().flat_map(|w| &w.tab_folders).map(|f| f.id))
        && workspaces
            .iter()
            .all(|w| unique(&w.tab_order) && unique(&w.pinned_tab_ids))
        && unique(profile.bookmarks.iter().map(|set| set.workspace))
        && unique(profile.history.iter().map(|set| set.workspace))
        && unique(profile.canvases.iter().map(|set| set.workspace))
        && unique(
            profile
                .canvases
                .iter()
                .flat_map(|set| &set.canvases)
                .map(|c| c.id),
        );
    if !once {
        return Err(WisError::InvalidInput {
            message: "the backup is damaged: it names something twice".to_string(),
        });
    }
    workspaces.iter().try_for_each(check_workspace)?;
    profile
        .containers
        .iter()
        .filter_map(|c| c.upstream_proxy.as_ref())
        .try_for_each(|proxy| proxy.validate())
}

/// Merges a cleaned, re-minted profile, refusing one that would leave the
/// state broken.
pub fn merged(state: BrowserState, profile: &ProfileBackup) -> WisResult<Merged> {
    let before = state.invariant_violations().len();
    let merged = merge_profile(state, profile);
    if merged.state.invariant_violations().len() > before {
        return Err(WisError::InvalidInput {
            message: "the backup is damaged: its workspaces do not hold together".to_string(),
        });
    }
    Ok(merged)
}

fn check_workspace(ws: &Workspace) -> WisResult<()> {
    if let Some(background) = &ws.background {
        background.validate()?;
    }
    if let Some(gradient) = &ws.background_drafts.gradient {
        gradient.validate()?;
    }
    if let Some(image) = &ws.background_drafts.image {
        image.validate()?;
    }
    if let Some(scene) = &ws.background_drafts.scene {
        scene.validate()?;
    }
    if ws
        .custom_accent
        .as_deref()
        .is_some_and(|color| !is_valid_hex_color(color))
    {
        return Err(WisError::InvalidInput {
            message: "custom accent must be #rrggbb hex".to_string(),
        });
    }

    let icons = ws.tab_folders.iter().map(|f| &f.icon).chain([&ws.icon]);
    for icon in icons.flatten() {
        parse_icon_ref(icon)?;
    }

    Ok(())
}

fn most(counts: impl Iterator<Item = usize>) -> usize {
    counts.max().unwrap_or(0)
}

fn unique<T: Eq + Hash>(items: impl IntoIterator<Item = T>) -> bool {
    let mut seen = HashSet::new();
    items.into_iter().all(|item| seen.insert(item))
}

fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance::background::{Background, GradientSpec, SceneBackground};
    use crate::library::backup::{
        BackupPayload, BookmarkBackup, CanvasBackup, HistoryBackup, WorkspaceBookmarks,
        WorkspaceCanvases, WorkspaceHistory,
    };
    use crate::privacy::policy::PrivacyMode;
    use crate::state::BrowserState;
    use crate::tabs::folder::TabFolder;
    use crate::tabs::pane::PaneNode;
    use crate::tabs::tab::Tab;
    use crate::workspaces::container::Container;
    use crate::workspaces::proxy::UpstreamProxy;
    use crate::workspaces::workspace::AccentColor;
    use crate::{CanvasId, TabId, WorkspaceId};
    use url::Url;

    fn refused(result: WisResult<()>) -> String {
        match result {
            Err(WisError::InvalidInput { message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn workspace(name: &str) -> Workspace {
        Workspace::new(name.into(), AccentColor::Primary)
    }

    fn canvas(id: CanvasId) -> CanvasBackup {
        CanvasBackup {
            id,
            name: "Plans".into(),
            doc: "{}".into(),
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn an_id_a_backup_names_twice_refuses_it() {
        let ws = workspace("A");
        let tab = Tab::new(ws.id, "https://a.test/".parse().unwrap());
        let base = || ProfileBackup {
            workspaces: vec![ws.clone()],
            tabs: vec![tab.clone()],
            ..Default::default()
        };
        check_profile(&base()).unwrap();

        let with_workspace = |change: &dyn Fn(&mut Workspace)| {
            let mut changed = ws.clone();
            change(&mut changed);
            ProfileBackup {
                workspaces: vec![changed],
                ..base()
            }
        };
        let folder = TabFolder::new("F".into(), AccentColor::Primary, 0);
        let mut other = workspace("B");
        other.tab_folders = vec![folder.clone()];
        let bookmarks = WorkspaceBookmarks {
            workspace: ws.id,
            folders: Vec::new(),
            bookmarks: Vec::new(),
        };
        let history = WorkspaceHistory {
            workspace: ws.id,
            entries: Vec::new(),
        };
        let canvases = |ids: Vec<CanvasId>| WorkspaceCanvases {
            workspace: ws.id,
            canvases: ids.into_iter().map(canvas).collect(),
        };
        let shared = CanvasId::new();
        let cases = [
            ProfileBackup {
                workspaces: vec![
                    ws.clone(),
                    Workspace {
                        name: "B".into(),
                        ..ws.clone()
                    },
                ],
                ..base()
            },
            ProfileBackup {
                tabs: vec![tab.clone(), tab.clone()],
                ..base()
            },
            with_workspace(&|w| w.tab_order = vec![tab.id, tab.id]),
            with_workspace(&|w| w.pinned_tab_ids = vec![tab.id, tab.id]),
            ProfileBackup {
                workspaces: vec![
                    Workspace {
                        tab_folders: vec![folder.clone()],
                        ..ws.clone()
                    },
                    other,
                ],
                ..base()
            },
            ProfileBackup {
                bookmarks: vec![bookmarks.clone(), bookmarks],
                ..base()
            },
            ProfileBackup {
                history: vec![history.clone(), history],
                ..base()
            },
            ProfileBackup {
                canvases: vec![canvases(vec![CanvasId::new()]), canvases(vec![])],
                ..base()
            },
            ProfileBackup {
                canvases: vec![canvases(vec![shared, shared])],
                ..base()
            },
        ];
        for (i, profile) in cases.iter().enumerate() {
            assert!(
                refused(check_profile(profile)).contains("twice"),
                "case {i}"
            );
        }
    }

    #[test]
    fn a_backup_holds_at_most_its_bookmarks_history_folders_and_canvases() {
        let ws = WorkspaceId::new();
        let bookmark = BookmarkBackup {
            folder: None,
            url: "https://a.test/".into(),
            title: "A".into(),
            pinned: false,
        };
        let marks = |n: usize, folders: usize| ProfileBackup {
            bookmarks: vec![WorkspaceBookmarks {
                workspace: ws,
                folders: vec!["F".into(); folders],
                bookmarks: vec![bookmark.clone(); n],
            }],
            ..Default::default()
        };
        let visits = |n: usize| ProfileBackup {
            history: vec![WorkspaceHistory {
                workspace: ws,
                entries: vec![
                    HistoryBackup {
                        url: "https://a.test/".into(),
                        title: "A".into(),
                    };
                    n
                ],
            }],
            ..Default::default()
        };
        let boards = |n: usize| ProfileBackup {
            canvases: vec![WorkspaceCanvases {
                workspace: ws,
                canvases: (0..n).map(|_| canvas(CanvasId::new())).collect(),
            }],
            ..Default::default()
        };
        let folders = |n: usize| {
            let mut one = workspace("A");
            one.tab_folders = (0..n)
                .map(|i| TabFolder::new("F".into(), AccentColor::Primary, i as u32))
                .collect();
            ProfileBackup {
                workspaces: vec![one],
                ..Default::default()
            }
        };

        check_profile(&marks(MAX_BACKUP_BOOKMARKS, MAX_BACKUP_BOOKMARK_FOLDERS)).unwrap();
        check_profile(&visits(MAX_BACKUP_HISTORY)).unwrap();
        check_profile(&boards(MAX_BACKUP_CANVASES)).unwrap();
        check_profile(&folders(MAX_BACKUP_TAB_FOLDERS)).unwrap();
        let over = [
            (
                marks(MAX_BACKUP_BOOKMARKS + 1, 0),
                MAX_BACKUP_BOOKMARKS,
                "bookmarks",
            ),
            (
                marks(0, MAX_BACKUP_BOOKMARK_FOLDERS + 1),
                MAX_BACKUP_BOOKMARK_FOLDERS,
                "bookmark folders",
            ),
            (
                visits(MAX_BACKUP_HISTORY + 1),
                MAX_BACKUP_HISTORY,
                "history",
            ),
            (
                boards(MAX_BACKUP_CANVASES + 1),
                MAX_BACKUP_CANVASES,
                "canvases",
            ),
            (
                folders(MAX_BACKUP_TAB_FOLDERS + 1),
                MAX_BACKUP_TAB_FOLDERS,
                "tab folders",
            ),
        ];
        for (profile, max, what) in over {
            let message = refused(check_counts(&profile));
            assert!(
                message.contains(&format!("{} {what}", grouped(max))),
                "{message}"
            );
        }
    }

    #[test]
    fn workspace_settings_are_checked_as_editing_them_checks_them() {
        let ws = workspace("A");
        let gradient = GradientSpec {
            angle: 181,
            stops: Vec::new(),
            opacity: 100,
        };
        let changed = |change: &dyn Fn(&mut Workspace)| {
            let mut changed = ws.clone();
            change(&mut changed);
            ProfileBackup {
                workspaces: vec![changed],
                ..Default::default()
            }
        };
        let routed = |upstream: UpstreamProxy| ProfileBackup {
            containers: vec![
                Container::own(ws.id, &ws.name, false, PrivacyMode::Balanced)
                    .with_upstream_proxy(Some(upstream)),
            ],
            ..changed(&|_| {})
        };
        check_profile(&routed(UpstreamProxy::Tor)).unwrap();
        check_profile(&changed(&|w| {
            w.custom_accent = Some("#12ab34".into());
            w.icon = Some("emoji:🌊".into());
        }))
        .unwrap();
        check_profile(&changed(&|w| {
            w.background = Some(Background::Scene(SceneBackground {
                scene: "drop-0123456789ab".into(),
                dim: 0,
                options: Default::default(),
            }))
        }))
        .unwrap();

        let refusals = [
            routed(UpstreamProxy::Socks5 {
                host: String::new(),
                port: 1080,
            }),
            changed(&|w| w.background = Some(Background::Gradient(gradient.clone()))),
            changed(&|w| w.background_drafts.gradient = Some(gradient.clone())),
            changed(&|w| {
                w.background_drafts.scene = Some(SceneBackground {
                    scene: "lava".into(),
                    dim: 0,
                    options: Default::default(),
                })
            }),
            changed(&|w| w.custom_accent = Some("red".into())),
            changed(&|w| w.icon = Some("nope".into())),
            changed(&|w| {
                let mut folder = TabFolder::new("F".into(), AccentColor::Primary, 0);
                folder.icon = Some("nope".into());
                w.tab_folders = vec![folder];
            }),
        ];
        for (i, profile) in refusals.iter().enumerate() {
            check_profile(profile).expect_err(&format!("case {i}"));
        }
    }

    #[test]
    fn limits_read_with_thousands_grouped() {
        assert_eq!(grouped(100), "100");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(100_000), "100,000");
        assert_eq!(grouped(1_000_000), "1,000,000");
    }

    #[test]
    fn a_restore_that_would_break_the_saved_state_is_refused() {
        let state = BrowserState::new_with_defaults();
        let home = workspace("Restored");
        let tab = |ws: &Workspace| Tab::new(ws.id, "https://a.test/".parse().unwrap());
        let (one, two) = (tab(&home), tab(&home));
        let sound = Workspace {
            tab_order: vec![one.id, two.id],
            pinned_tab_ids: vec![one.id],
            active_tab_id: Some(two.id),
            ..home.clone()
        };
        let profile = |workspaces: Vec<Workspace>, tabs: Vec<Tab>| {
            BackupPayload {
                profile: Some(ProfileBackup {
                    workspaces,
                    tabs,
                    ..Default::default()
                }),
                ..Default::default()
            }
            .reminted()
            .profile
            .unwrap()
        };
        let changed = |change: &dyn Fn(&mut Workspace)| {
            let mut ws = sound.clone();
            change(&mut ws);
            ws
        };
        let restored = merged(
            state.clone(),
            &profile(vec![sound.clone()], vec![one.clone(), two.clone()]),
        )
        .unwrap();
        assert_eq!(restored.added.len(), 1);
        assert!(restored.state.invariant_violations().is_empty());

        let folder = TabFolder::new("F".into(), AccentColor::Primary, 0);
        let skipped = Workspace {
            name: state.workspaces[0].name.clone(),
            tab_order: vec![one.id],
            ..workspace("Taken")
        };
        let stray = tab(&skipped);
        let broken = [
            profile(
                vec![changed(&|w| w.tab_order = vec![two.id])],
                vec![one.clone(), two.clone()],
            ),
            profile(
                vec![changed(&|w| w.tab_order = vec![one.id])],
                vec![one.clone(), two.clone()],
            ),
            profile(
                vec![changed(&|w| {
                    w.pane_tree = Some(PaneNode::Leaf { tab: TabId::new() })
                })],
                vec![one.clone(), two.clone()],
            ),
            profile(
                vec![
                    changed(&|w| w.tab_folders = Vec::new()),
                    Workspace {
                        tab_folders: vec![folder.clone()],
                        ..workspace("Other")
                    },
                ],
                vec![
                    Tab {
                        folder_id: Some(folder.id),
                        ..one.clone()
                    },
                    two.clone(),
                ],
            ),
            profile(
                vec![
                    Workspace {
                        tab_order: vec![stray.id],
                        ..skipped.clone()
                    },
                    Workspace {
                        tab_order: vec![stray.id],
                        pinned_tab_ids: Vec::new(),
                        active_tab_id: None,
                        ..sound.clone()
                    },
                ],
                vec![Tab {
                    workspace_id: skipped.id,
                    ..stray.clone()
                }],
            ),
        ];
        let neighbour = workspace("Neighbour");
        let borrowed = [
            profile(
                vec![
                    sound.clone(),
                    Workspace {
                        tab_order: vec![one.id],
                        ..neighbour.clone()
                    },
                ],
                vec![one.clone(), two.clone()],
            ),
            profile(
                vec![
                    changed(&|w| {
                        w.tab_order = vec![two.id];
                        w.pinned_tab_ids = Vec::new();
                    }),
                    Workspace {
                        tab_order: vec![one.id],
                        active_tab_id: Some(one.id),
                        ..neighbour.clone()
                    },
                ],
                vec![one.clone(), two.clone()],
            ),
        ];
        for (i, broken) in broken.iter().chain(&borrowed).enumerate() {
            let message = refused(merged(state.clone(), broken).map(|_| ()));
            assert!(message.contains("damaged"), "case {i}: {message}");
        }
    }

    #[test]
    fn a_new_backup_needs_twelve_characters_besides_outer_spaces() {
        check_passphrase("correct horse").unwrap();
        check_passphrase("ééééééééééé🔑").unwrap();
        check_passphrase("\u{feff}elevenchars").unwrap();
        for short in [
            "",
            "   ",
            "elevenchars",
            "  elevenchars  ",
            "\u{85}elevenchars",
        ] {
            assert!(refused(check_passphrase(short)).contains("12"), "{short:?}");
        }
    }

    #[test]
    fn a_backup_holds_at_most_its_workspaces_and_tabs() {
        let workspaces = |n: usize| -> Vec<Workspace> {
            (0..n)
                .map(|_| Workspace::new("Work".into(), AccentColor::Primary))
                .collect()
        };
        let tabs = |n: usize| -> Vec<Tab> {
            let ws = WorkspaceId::new();
            let url: Url = "https://a.test/".parse().unwrap();
            (0..n).map(|_| Tab::new(ws, url.clone())).collect()
        };
        let profile = |w: usize, t: usize| ProfileBackup {
            workspaces: workspaces(w),
            tabs: tabs(t),
            ..Default::default()
        };

        check_profile(&profile(MAX_BACKUP_WORKSPACES, MAX_BACKUP_TABS)).unwrap();
        assert!(refused(check_profile(&profile(MAX_BACKUP_WORKSPACES + 1, 0))).contains("100"));
        assert!(refused(check_profile(&profile(1, MAX_BACKUP_TABS + 1))).contains("10,000"));
    }

    #[test]
    fn a_backup_names_each_container_once_and_holds_at_most_a_thousand() {
        use crate::workspaces::container::Container;

        let containers = |n: usize| -> Vec<Container> {
            (0..n)
                .map(|_| Container::own(WorkspaceId::new(), "Work", false, Default::default()))
                .collect()
        };
        let profile = |containers: Vec<Container>| ProfileBackup {
            containers,
            ..Default::default()
        };

        check_profile(&profile(containers(1_000))).unwrap();
        let crowded = refused(check_profile(&profile(containers(1_001))));
        assert!(crowded.contains("1,000 containers"), "{crowded}");
        let one = containers(1);
        let twice = [one.clone(), one].concat();
        assert!(refused(check_profile(&profile(twice))).contains("twice"));
    }

    #[test]
    fn a_payload_is_counted_when_checked_and_cleaned_when_asked() {
        let ws = Workspace::new("Work".into(), AccentColor::Primary);
        let crowded = BackupPayload {
            profile: Some(ProfileBackup {
                workspaces: (0..=MAX_BACKUP_WORKSPACES)
                    .map(|_| Workspace::new("Work".into(), AccentColor::Primary))
                    .collect(),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(refused(crowded.validate()).contains("workspaces"));

        let script = Tab::new(ws.id, "javascript:alert(1)".parse().unwrap());
        let payload = BackupPayload {
            profile: Some(ProfileBackup {
                workspaces: vec![ws],
                tabs: vec![script],
                ..Default::default()
            }),
            ..Default::default()
        };
        payload.validate().unwrap();
        let cleaned = payload.cleaned().profile.unwrap();
        assert_eq!(cleaned.tabs[0].url.as_str(), "about:blank");
    }

    #[test]
    fn same_named_workspaces_are_kept() {
        let twins = ProfileBackup {
            workspaces: vec![
                Workspace::new("Work".into(), AccentColor::Primary),
                Workspace::new("Work".into(), AccentColor::Primary),
            ],
            ..Default::default()
        };
        check_profile(&twins).unwrap();
        assert_eq!(cleaned(twins).workspaces.len(), 2);
    }
}
