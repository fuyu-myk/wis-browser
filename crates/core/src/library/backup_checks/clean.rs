//! Cleaning a restored profile: addresses a restore may open, and names cut
//! to a name without controls.

use std::collections::HashSet;

use url::Url;

use crate::canvas::board::{canvas_in_url, canvas_url, SCHEME as CANVAS_SCHEME};
use crate::ids::{CanvasId, WorkspaceId};
use crate::library::backup::ProfileBackup;
use crate::library::netscape::{accept_web_url, clamp, MAX_URL_BYTES};
use crate::tabs::tab::placeholder_title;
use crate::workspaces::container::clean_container_name;

const LAST_ESSENTIAL_SLOT: u8 = 3;
const CANVAS_ROOT: &str = "wis-canvas://localhost/";

/// Tabs keep what the address bar accepts and canvas pages, else open blank,
/// and forget what only a running tab knows; bookmarks and essentials keep the
/// same addresses, history only web pages. Titles and names are cut to a name
/// without controls.
#[must_use]
pub(in crate::library) fn cleaned(mut profile: ProfileBackup) -> ProfileBackup {
    let brought: HashSet<(WorkspaceId, CanvasId)> = profile
        .canvases
        .iter()
        .flat_map(|set| set.canvases.iter().map(|c| (set.workspace, c.id)))
        .collect();
    for tab in &mut profile.tabs {
        if !restorable(&tab.url) {
            tab.url = Url::parse("about:blank").expect("about:blank is a valid URL");
            tab.title = placeholder_title(&tab.url);
            tab.favicon = None;
        } else if tab.url.scheme() == CANVAS_SCHEME {
            tab.url = canvas_in_url(&tab.url)
                .filter(|id| brought.contains(&(tab.workspace_id, *id)))
                .map_or_else(
                    || Url::parse(CANVAS_ROOT).expect("the canvas root is a valid URL"),
                    canvas_url,
                );
        }
        tab.title = clamp(&tab.title);
        tab.load_error = None;
        tab.translated = false;
        tab.translatable_from = None;
        tab.can_go_back = false;
        tab.can_go_forward = false;
    }
    for ws in &mut profile.workspaces {
        ws.name = named(&ws.name, "New workspace");
        for folder in &mut ws.tab_folders {
            folder.name = named(&folder.name, "New folder");
        }
        let mut slots = HashSet::new();
        ws.essentials = std::mem::take(&mut ws.essentials)
            .into_iter()
            .filter_map(|mut pin| {
                pin.url = restorable_text(&pin.url)?;
                pin.label = clamp(&pin.label);
                pin.icon = None;
                (pin.slot <= LAST_ESSENTIAL_SLOT && slots.insert(pin.slot)).then_some(pin)
            })
            .collect();
    }
    for container in &mut profile.containers {
        let linked = profile
            .workspaces
            .iter()
            .find(|w| w.container_id == container.id)
            .map(|w| w.name.as_str());
        container.name = clean_container_name(&clamp(&container.name))
            .or_else(|| linked.and_then(clean_container_name))
            .unwrap_or_else(|| "New container".to_owned());
    }
    for set in &mut profile.bookmarks {
        set.folders = set.folders.iter().map(|name| clamp(name)).collect();
        set.bookmarks = std::mem::take(&mut set.bookmarks)
            .into_iter()
            .filter_map(|mut bookmark| {
                bookmark.url = restorable_text(&bookmark.url)?;
                bookmark.title = clamp(&bookmark.title);
                Some(bookmark)
            })
            .collect();
    }
    for set in &mut profile.history {
        set.entries = std::mem::take(&mut set.entries)
            .into_iter()
            .filter_map(|mut entry| {
                entry.url = accept_web_url(&entry.url)?;
                entry.title = clamp(&entry.title);
                Some(entry)
            })
            .collect();
    }

    profile
}

/// The address as parsed, when it is short enough as written and restorable.
fn restorable_text(raw: &str) -> Option<String> {
    if raw.len() > MAX_URL_BYTES {
        return None;
    }
    Url::parse(raw).ok().filter(restorable).map(String::from)
}

fn named(raw: &str, default: &str) -> String {
    let name = clamp(raw);
    if name.is_empty() {
        default.to_string()
    } else {
        name
    }
}

fn restorable(url: &Url) -> bool {
    let scheme = match url.scheme() {
        "http" | "https" | "about" => true,
        "file" => url.host_str().is_none() && !names_a_share(url.path()),
        CANVAS_SCHEME => url.host_str() == Some("localhost"),
        _ => false,
    };
    scheme && url.as_str().len() <= MAX_URL_BYTES
}

fn names_a_share(path: &str) -> bool {
    let rest = path.strip_prefix('/').unwrap_or(path).to_ascii_lowercase();
    ["/", "\\", "%2f", "%5c"]
        .iter()
        .any(|lead| rest.starts_with(lead))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::backup::{
        BookmarkBackup, CanvasBackup, HistoryBackup, WorkspaceBookmarks, WorkspaceCanvases,
        WorkspaceHistory,
    };
    use crate::library::netscape::NAME_CAP;
    use crate::navigation::load_error::{LoadError, LoadErrorKind};
    use crate::tabs::folder::TabFolder;
    use crate::tabs::tab::{FaviconRef, Tab};
    use crate::workspaces::workspace::{AccentColor, EssentialPin, Workspace};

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
    fn essentials_keep_one_pin_a_slot_with_an_address_a_tab_could_hold() {
        let pin = |slot: u8, url: &str| EssentialPin {
            slot,
            label: "Pin".into(),
            url: url.into(),
            icon: None,
        };
        let mut ws = workspace("A");
        ws.essentials = vec![
            pin(1, "javascript:alert(1)"),
            pin(0, " https://a.test/x "),
            pin(0, "https://second.test/"),
            pin(4, "https://b.test/"),
            pin(1, "https://c.test/"),
        ];
        let profile = ProfileBackup {
            workspaces: vec![ws],
            ..Default::default()
        };

        let pins: Vec<(u8, String)> = cleaned(profile).workspaces[0]
            .essentials
            .iter()
            .map(|pin| (pin.slot, pin.url.clone()))
            .collect();
        assert_eq!(
            pins,
            [
                (0, "https://a.test/x".to_string()),
                (1, "https://c.test/".to_string())
            ]
        );
    }

    #[test]
    fn addresses_are_kept_as_parsed_and_checked_as_written() {
        let ws = WorkspaceId::new();
        let bookmark = |url: String| BookmarkBackup {
            folder: None,
            url,
            title: "A".into(),
            pinned: false,
        };
        let padded = format!("https://a.test/{}", "\n".repeat(MAX_URL_BYTES));
        let profile = ProfileBackup {
            bookmarks: vec![WorkspaceBookmarks {
                workspace: ws,
                folders: Vec::new(),
                bookmarks: vec![bookmark(" https://a.test/x ".into()), bookmark(padded)],
            }],
            ..Default::default()
        };

        let kept: Vec<String> = cleaned(profile).bookmarks[0]
            .bookmarks
            .iter()
            .map(|b| b.url.clone())
            .collect();
        assert_eq!(kept, ["https://a.test/x"]);
    }

    #[test]
    fn titles_and_folder_names_are_cut_to_a_name_without_controls() {
        let ws = workspace("A");
        let long = "t".repeat(NAME_CAP + 10);
        let tab = Tab {
            title: long.clone(),
            ..Tab::new(ws.id, "https://a.test/".parse().unwrap())
        };
        let profile = ProfileBackup {
            tabs: vec![tab],
            bookmarks: vec![WorkspaceBookmarks {
                workspace: ws.id,
                folders: vec!["Read\u{7}ing".into()],
                bookmarks: vec![BookmarkBackup {
                    folder: Some(0),
                    url: "https://a.test/".into(),
                    title: "Sa\u{0}ved".into(),
                    pinned: false,
                }],
            }],
            history: vec![WorkspaceHistory {
                workspace: ws.id,
                entries: vec![HistoryBackup {
                    url: "https://a.test/".into(),
                    title: long,
                }],
            }],
            workspaces: vec![ws],
            ..Default::default()
        };

        let cleaned = cleaned(profile);
        assert_eq!(cleaned.tabs[0].title.chars().count(), NAME_CAP);
        assert_eq!(cleaned.bookmarks[0].folders, ["Reading"]);
        assert_eq!(cleaned.bookmarks[0].bookmarks[0].title, "Saved");
        assert_eq!(
            cleaned.history[0].entries[0].title.chars().count(),
            NAME_CAP
        );
    }

    #[test]
    fn a_canvas_tab_keeps_only_a_canvas_its_workspace_brings_else_opens_canvases() {
        let (home, away) = (workspace("A"), workspace("B"));
        let brought = CanvasId::new();
        let tab = |ws: &Workspace, url: &str| Tab::new(ws.id, url.parse().unwrap());
        let named = |id: CanvasId| canvas_url(id).to_string();
        let profile = ProfileBackup {
            tabs: vec![
                tab(&home, &named(brought)),
                tab(&home, &named(CanvasId::new())),
                tab(&away, &named(brought)),
                tab(
                    &home,
                    "wis-canvas://localhost/image/0123456789abcdef0123456789abcdef",
                ),
                tab(&home, "wis-canvas://localhost/frame"),
            ],
            canvases: vec![WorkspaceCanvases {
                workspace: home.id,
                canvases: vec![canvas(brought)],
            }],
            workspaces: vec![home, away],
            ..Default::default()
        };

        let urls: Vec<String> = cleaned(profile)
            .tabs
            .iter()
            .map(|t| t.url.to_string())
            .collect();
        let root = "wis-canvas://localhost/".to_string();
        assert_eq!(
            urls,
            [
                named(brought),
                root.clone(),
                root.clone(),
                root.clone(),
                root
            ]
        );
    }

    #[test]
    fn restored_tabs_forget_what_only_a_running_tab_knows() {
        let ws = WorkspaceId::new();
        let ran = |url: &str| Tab {
            favicon: Some(FaviconRef { hash: "abc".into() }),
            translated: true,
            translatable_from: Some("fr".into()),
            can_go_back: true,
            can_go_forward: true,
            load_error: Some(LoadError {
                kind: LoadErrorKind::DnsFailure,
                code: -1,
                url: "data:text/html,<form>".into(),
                tls: None,
            }),
            ..Tab::new(ws, url.parse().unwrap())
        };
        let profile = ProfileBackup {
            tabs: vec![ran("https://a.test/"), ran("javascript:alert(1)")],
            ..Default::default()
        };

        let tabs = cleaned(profile).tabs;
        for tab in &tabs {
            assert_eq!(tab.load_error, None);
            assert!(!tab.translated && !tab.can_go_back && !tab.can_go_forward);
            assert_eq!(tab.translatable_from, None);
        }
        assert!(tabs[0].favicon.is_some(), "a kept page keeps its icon");
        assert_eq!(tabs[1].favicon, None);
    }

    #[test]
    fn a_name_cut_to_nothing_takes_the_default_and_pins_lose_their_icons() {
        let mut ws = workspace("\u{7}  ");
        ws.tab_folders = vec![TabFolder::new("\u{0}".into(), AccentColor::Primary, 0)];
        ws.essentials = vec![EssentialPin {
            slot: 0,
            label: "Pin".into(),
            url: "https://a.test/".into(),
            icon: Some("anything".into()),
        }];
        let profile = ProfileBackup {
            workspaces: vec![ws],
            ..Default::default()
        };

        let ws = &cleaned(profile).workspaces[0];
        assert_eq!(ws.name, "New workspace");
        assert_eq!(ws.tab_folders[0].name, "New folder");
        assert_eq!(ws.essentials[0].icon, None);
    }

    #[test]
    fn workspace_folder_and_pin_names_are_cut_like_titles() {
        let long = "n".repeat(NAME_CAP + 10);
        let mut ws = workspace(&long);
        ws.tab_folders = vec![TabFolder::new(long.clone(), AccentColor::Primary, 0)];
        ws.essentials = vec![EssentialPin {
            slot: 0,
            label: format!("Pin\u{7}{long}"),
            url: "https://a.test/".into(),
            icon: None,
        }];
        let profile = ProfileBackup {
            workspaces: vec![ws],
            ..Default::default()
        };

        let ws = &cleaned(profile).workspaces[0];
        assert_eq!(ws.name.chars().count(), NAME_CAP);
        assert_eq!(ws.tab_folders[0].name.chars().count(), NAME_CAP);
        assert!(ws.essentials[0].label.starts_with("Pinn"));
        assert_eq!(ws.essentials[0].label.chars().count(), NAME_CAP);
    }

    #[test]
    fn tabs_keep_what_the_address_bar_takes_and_canvases_else_open_blank() {
        let ws = WorkspaceId::new();
        let tab = |url: &str| Tab::new(ws, url.parse().unwrap());
        let kept = [
            "https://a.test/x",
            "http://b.test/",
            "about:settings",
            "file:///Users/me/notes.html",
            "file://localhost/Users/me/notes.html",
            "file:///C:/Users/me/notes.html",
            // Parsed as local paths.
            "file:////evil.example/share/x.html",
            "file:///\\\\evil.example\\share",
            "wis-canvas://localhost/",
        ];
        let blanked = [
            "javascript:alert(1)",
            "data:text/html,<h1>Sign in</h1>",
            "blob:https://a.test/0b9d6f0e",
            "zoommtg://zoom.us/join",
            "file://evil.example/share/x.html",
            "file:///%5C%5Cevil.example%5Cshare",
            "file:///%2f%2fevil.example/share",
            "wis-canvas://elsewhere/",
        ];
        let long = format!("https://a.test/{}", "x".repeat(9 * 1024));
        let profile = ProfileBackup {
            tabs: kept
                .iter()
                .chain(&blanked)
                .chain([&long.as_str()])
                .map(|url| tab(url))
                .collect(),
            ..Default::default()
        };
        let ids: Vec<_> = profile.tabs.iter().map(|t| t.id).collect();

        let tabs = cleaned(profile).tabs;
        assert_eq!(
            tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            ids,
            "every tab stays"
        );
        for (tab, url) in tabs.iter().zip(kept) {
            assert_eq!(tab.url.as_str(), Url::parse(url).unwrap().as_str());
        }
        for tab in &tabs[kept.len()..] {
            assert_eq!(tab.url.as_str(), "about:blank");
            assert_eq!(tab.title, crate::tabs::tab::placeholder_title(&tab.url));
        }
    }

    #[test]
    fn bookmarks_keep_the_same_addresses_and_history_only_web_pages() {
        let ws = WorkspaceId::new();
        let bookmark = |url: &str| BookmarkBackup {
            folder: Some(0),
            url: url.into(),
            title: "Saved".into(),
            pinned: false,
        };
        let visit = |url: &str| HistoryBackup {
            url: url.into(),
            title: "Seen".into(),
        };
        let addresses = [
            "https://a.test/",
            "about:history",
            "file:///tmp/a.html",
            "javascript:alert(1)",
            "data:text/html,x",
            "not a url",
        ];
        let profile = ProfileBackup {
            bookmarks: vec![WorkspaceBookmarks {
                workspace: ws,
                folders: vec!["Reading".into()],
                bookmarks: addresses.iter().map(|url| bookmark(url)).collect(),
            }],
            history: vec![WorkspaceHistory {
                workspace: ws,
                entries: addresses.iter().map(|url| visit(url)).collect(),
            }],
            ..Default::default()
        };

        let cleaned = cleaned(profile);
        let bookmarks: Vec<&str> = cleaned.bookmarks[0]
            .bookmarks
            .iter()
            .map(|b| b.url.as_str())
            .collect();
        assert_eq!(
            bookmarks,
            ["https://a.test/", "about:history", "file:///tmp/a.html"]
        );
        assert_eq!(cleaned.bookmarks[0].folders, ["Reading"]);
        let visits: Vec<&str> = cleaned.history[0]
            .entries
            .iter()
            .map(|e| e.url.as_str())
            .collect();
        assert_eq!(visits, ["https://a.test/"]);
    }

    #[test]
    fn a_container_name_is_cleaned_and_cut_to_a_container_s_length() {
        use crate::privacy::policy::PrivacyMode;
        use crate::workspaces::container::{Container, MAX_CONTAINER_NAME_CHARS};

        let raw = format!("  evil\u{7}{}", "x".repeat(5000));
        let ws = workspace(&raw);
        let container = Container::own(ws.id, &raw, false, PrivacyMode::Balanced);
        let profile = cleaned(ProfileBackup {
            workspaces: vec![ws],
            containers: vec![container],
            ..Default::default()
        });
        let name = &profile.containers[0].name;
        assert!(profile.workspaces[0].name.starts_with(name.as_str()));
        assert!(name.chars().count() <= MAX_CONTAINER_NAME_CHARS && !name.contains('\u{7}'));
    }

    #[test]
    fn a_shared_container_keeps_its_own_name_and_a_blank_one_takes_a_workspace_s() {
        use crate::privacy::policy::PrivacyMode;
        use crate::workspaces::container::Container;

        let (mail, docs) = (workspace("Mail"), workspace("Docs"));
        let shared = |name: &str| Container {
            name: name.into(),
            ..Container::own(mail.id, "", false, PrivacyMode::Balanced)
        };
        let named = |name: &str| {
            cleaned(ProfileBackup {
                workspaces: vec![mail.clone(), docs.clone()],
                containers: vec![shared(name)],
                ..Default::default()
            })
            .containers[0]
                .name
                .clone()
        };
        assert_eq!(named(" Work\u{7} "), "Work");
        assert_eq!(named(" \u{7} "), "Mail");
    }
}
