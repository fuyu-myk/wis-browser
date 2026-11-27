//! Workspace: a named group of tabs with its own accent colour,
//! essentials, and privacy preset.

use crate::appearance::background::{Background, BackgroundDrafts, SceneBackground, SCENES};
use crate::ids::{ContainerId, TabFolderId, TabId, WorkspaceId};
use crate::tabs::folder::TabFolder;
use crate::tabs::pane::{PaneBranch, PaneNode, SplitDir};
use crate::tabs::tab::Tab;
use serde::{Deserialize, Serialize};

/// Accent colours available for a workspace,
/// to colour the workspace pill, active-tab indicator, etc.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentColor {
    #[default]
    Primary,
    Mint,
    Rose,
    Sun,
    Lila,
    Gray,
    Ink,
    Azur,
}

/// One of the four "essentials" pinned shortcuts shown above the tab list.
/// Slot indices are 0..=3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EssentialPin {
    pub slot: u8,
    pub label: String,
    pub url: String,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    pub accent: AccentColor,
    pub icon: Option<String>,
    pub tab_order: Vec<TabId>,
    pub pinned_tab_ids: Vec<TabId>,
    /// Live-tab folders in this workspace. Membership is on the tab
    /// ([`Tab::folder_id`](crate::tabs::tab::Tab::folder_id)).
    /// Serde-defaults to empty so existing state loads unchanged.
    #[serde(default)]
    pub tab_folders: Vec<TabFolder>,
    /// Folder that new tabs are filed into (Cmd+T, bookmarks, etc.); `None`
    /// means loose. Follows the tab being focused and toggles from the folder
    /// header, derived from the active tab on load.
    #[serde(default)]
    pub selected_folder_id: Option<TabFolderId>,
    pub essentials: Vec<EssentialPin>,
    pub active_tab_id: Option<TabId>,
    /// The container its pages run in (see [`crate::workspaces::container`]).
    /// Backups from before containers have none; restoring gives one.
    #[serde(default)]
    pub container_id: ContainerId,
    /// In-window split layout. `None` shows a single tab (`active_tab_id`);
    /// `Some(tree)` tiles the leaf tabs side-by-side with `active_tab_id` as
    /// the focused pane. Serde-defaults to `None` so existing state loads
    /// unchanged. See [`crate::tabs::pane`].
    #[serde(default)]
    pub pane_tree: Option<PaneNode>,
    /// Custom page background (gradient, imported wallpaper or scene). `None` uses
    /// the theme default. Serde-defaults to `None`.
    #[serde(default)]
    pub background: Option<Background>,
    /// User-picked flat `#rrggbb` colour for the workspace dot, overriding
    /// the `accent` preset's swatch. Cleared when a preset is picked.
    #[serde(default)]
    pub custom_accent: Option<String>,
    /// Per-mode background memory (see [`BackgroundDrafts`]). Updated by
    /// [`Workspace::with_background`]; never cleared by switching modes.
    #[serde(default)]
    pub background_drafts: BackgroundDrafts,
}

impl Workspace {
    pub fn new(name: String, accent: AccentColor) -> Self {
        let id = WorkspaceId::new();
        Self {
            id,
            name,
            accent,
            icon: None,
            tab_order: Vec::new(),
            pinned_tab_ids: Vec::new(),
            tab_folders: Vec::new(),
            selected_folder_id: None,
            essentials: Vec::new(),
            active_tab_id: None,
            container_id: ContainerId::of_workspace(id),
            pane_tree: None,
            background: None,
            custom_accent: None,
            background_drafts: BackgroundDrafts::default(),
        }
    }

    pub fn with_name(&self, name: String) -> Self {
        Self {
            name,
            ..self.clone()
        }
    }

    pub fn with_accent(&self, accent: AccentColor) -> Self {
        Self {
            accent,
            custom_accent: None,
            ..self.clone()
        }
    }

    pub fn with_icon(&self, icon: Option<String>) -> Self {
        Self {
            icon,
            ..self.clone()
        }
    }

    pub fn with_custom_accent(&self, color: Option<String>) -> Self {
        Self {
            custom_accent: color,
            ..self.clone()
        }
    }

    /// Append a tab to the workspace. If the workspace had no active tab,
    /// the new tab becomes active.
    pub fn with_tab_appended(&self, tab_id: TabId) -> Self {
        let mut next = self.clone();

        if !next.tab_order.contains(&tab_id) {
            next.tab_order.push(tab_id);
        }

        if next.active_tab_id.is_none() {
            next.active_tab_id = Some(tab_id);
        }

        next
    }

    /// Remove a tab. If it was active, the previous tab in `tab_order` becomes
    /// active (or `None` if no tabs remain).
    pub fn with_tab_removed(&self, tab_id: TabId) -> Self {
        let mut next = self.clone();
        let removed_index = next.tab_order.iter().position(|t| *t == tab_id);

        next.tab_order.retain(|t| *t != tab_id);
        next.pinned_tab_ids.retain(|t| *t != tab_id);

        if next.active_tab_id == Some(tab_id) {
            next.active_tab_id = match removed_index {
                Some(idx) if idx > 0 => next.tab_order.get(idx - 1).copied(),
                Some(_) => next.tab_order.first().copied(),
                None => next.tab_order.last().copied(),
            };
        }

        next
    }

    /// Replace the tab ordering wholesale. The caller is responsible for
    /// ensuring the new order contains exactly the same tab IDs as before
    /// (validated at the [`crate::state::BrowserState`] level).
    pub fn with_tab_order(&self, order: Vec<TabId>) -> Self {
        Self {
            tab_order: order,
            ..self.clone()
        }
    }

    pub fn with_active_tab(&self, tab_id: TabId) -> Self {
        Self {
            active_tab_id: Some(tab_id),
            ..self.clone()
        }
    }

    pub fn with_pinned(&self, tab_id: TabId, pinned: bool) -> Self {
        let mut next = self.clone();
        if pinned {
            if !next.pinned_tab_ids.contains(&tab_id) {
                next.pinned_tab_ids.push(tab_id);
            }
        } else {
            next.pinned_tab_ids.retain(|t| *t != tab_id);
        }

        next
    }

    // -- tab folders --------------------------------------------------------

    /// Whether a folder with `id` exists in this workspace.
    pub fn has_folder(&self, id: TabFolderId) -> bool {
        self.tab_folders.iter().any(|f| f.id == id)
    }

    /// Next free folder position (one past the current maximum).
    pub fn next_folder_position(&self) -> u32 {
        self.tab_folders
            .iter()
            .map(|f| f.position)
            .max()
            .map_or(0, |m| m + 1)
    }

    pub fn with_tab_folder_appended(&self, folder: TabFolder) -> Self {
        let mut next = self.clone();
        next.tab_folders.push(folder);
        next
    }

    fn map_folder(&self, id: TabFolderId, f: impl Fn(&TabFolder) -> TabFolder) -> Self {
        Self {
            tab_folders: self
                .tab_folders
                .iter()
                .map(|fold| if fold.id == id { f(fold) } else { fold.clone() })
                .collect(),
            ..self.clone()
        }
    }

    pub fn with_folder_renamed(&self, id: TabFolderId, name: String) -> Self {
        self.map_folder(id, |f| f.with_name(name.clone()))
    }

    pub fn with_folder_recolored(&self, id: TabFolderId, accent: AccentColor) -> Self {
        self.map_folder(id, |f| f.with_accent(accent))
    }

    pub fn with_folder_icon(&self, id: TabFolderId, icon: Option<String>) -> Self {
        self.map_folder(id, |f| f.with_icon(icon.clone()))
    }

    pub fn with_folder_collapsed(&self, id: TabFolderId, collapsed: bool) -> Self {
        self.map_folder(id, |f| f.with_collapsed(collapsed))
    }

    pub fn with_folder_removed(&self, id: TabFolderId) -> Self {
        Self {
            tab_folders: self
                .tab_folders
                .iter()
                .filter(|f| f.id != id)
                .cloned()
                .collect(),
            selected_folder_id: self.selected_folder_id.filter(|s| *s != id),
            ..self.clone()
        }
    }

    pub fn with_selected_folder(&self, id: Option<TabFolderId>) -> Self {
        Self {
            selected_folder_id: id,
            ..self.clone()
        }
    }

    /// Point the selection at the active tab's folder (`None` when the active
    /// tab is loose, pinned, or absent).
    pub fn with_selected_folder_of_active(&self, tabs: &[Tab]) -> Self {
        let folder = self
            .active_tab_id
            .and_then(|id| tabs.iter().find(|t| t.id == id))
            .and_then(|t| t.folder_id);
        self.with_selected_folder(folder)
    }

    /// Reassign folder positions to match `order` (folders not listed keep their
    /// relative order after the listed ones).
    pub fn with_tab_folders_reordered(&self, order: &[TabFolderId]) -> Self {
        let tab_folders = self
            .tab_folders
            .iter()
            .map(|f| match order.iter().position(|id| *id == f.id) {
                Some(idx) => f.with_position(idx as u32),
                None => f.with_position(order.len() as u32 + f.position),
            })
            .collect();

        Self {
            tab_folders,
            ..self.clone()
        }
    }

    /// This workspace without the scene `id`: showing it, the workspace goes back to no background, and a scene
    /// setup that remembers it keeps its dim and picks on the first built-in scene.
    pub fn without_scene(&self, id: &str) -> Self {
        let shows = matches!(&self.background, Some(Background::Scene(s)) if s.scene == id);
        let scene = self
            .background_drafts
            .scene
            .as_ref()
            .map(|s| SceneBackground {
                scene: if s.scene == id {
                    SCENES[0].to_string()
                } else {
                    s.scene.clone()
                },
                ..s.clone()
            });
        Self {
            background: if shows { None } else { self.background.clone() },
            background_drafts: BackgroundDrafts {
                scene,
                ..self.background_drafts.clone()
            },
            ..self.clone()
        }
    }

    /// This workspace with each scene it shows or remembers under the id `renamed` gives it, if any.
    pub fn with_scenes_renamed(
        &self,
        renamed: &std::collections::BTreeMap<String, String>,
    ) -> Self {
        let rename = |s: &SceneBackground| SceneBackground {
            scene: renamed
                .get(&s.scene)
                .cloned()
                .unwrap_or_else(|| s.scene.clone()),
            ..s.clone()
        };
        Self {
            background: match &self.background {
                Some(Background::Scene(s)) => Some(Background::Scene(rename(s))),
                other => other.clone(),
            },
            background_drafts: BackgroundDrafts {
                scene: self.background_drafts.scene.as_ref().map(rename),
                ..self.background_drafts.clone()
            },
            ..self.clone()
        }
    }

    pub fn with_background(&self, background: Option<Background>) -> Self {
        let mut background_drafts = self.background_drafts.clone();
        match &background {
            Some(Background::Gradient(g)) => background_drafts.gradient = Some(g.clone()),
            Some(Background::Image(img)) => background_drafts.image = Some(img.clone()),
            Some(Background::Scene(scene)) => background_drafts.scene = Some(scene.clone()),
            None => {}
        }

        Self {
            background,
            background_drafts,
            ..self.clone()
        }
    }

    // -- panes --------------------------------------------------------------

    /// Tabs currently displayed: the pane leaves when split, otherwise just the
    /// active tab (or nothing when the workspace is empty).
    pub fn displayed_tab_ids(&self) -> Vec<TabId> {
        match &self.pane_tree {
            Some(tree) => tree.leaves(),
            None => self.active_tab_id.into_iter().collect(),
        }
    }

    /// Replace the whole pane layout.
    pub fn with_pane_tree(&self, pane_tree: Option<PaneNode>) -> Self {
        Self {
            pane_tree,
            ..self.clone()
        }
    }

    /// Focus `tab` as the active pane. When split and `tab` isn't already a
    /// displayed leaf, it takes over the currently-focused pane (the page in
    /// the focused viewport is swapped for `tab`). When not split this is a
    /// plain active-tab change.
    pub fn with_focused_tab(&self, tab: TabId) -> Self {
        match &self.pane_tree {
            Some(tree) if !tree.contains(tab) => {
                let focused = self.active_tab_id.unwrap_or_else(|| tree.first_leaf());
                Self {
                    pane_tree: Some(tree.with_leaf_replaced(focused, tab)),
                    active_tab_id: Some(tab),
                    ..self.clone()
                }
            }
            _ => Self {
                active_tab_id: Some(tab),
                ..self.clone()
            },
        }
    }

    /// Split the focused pane along `dir`, placing `new_tab` in the new pane and
    /// focusing it. `place_new_first` puts `new_tab` in the left/top slot.
    /// Starts a fresh tree from the active tab when not yet split. `new_tab`
    /// must already be present in `tab_order` (the caller adds it).
    pub fn with_active_pane_split(
        &self,
        dir: SplitDir,
        new_tab: TabId,
        place_new_first: bool,
    ) -> Self {
        let Some(focused) = self.active_tab_id else {
            return self.clone();
        };
        let base = self
            .pane_tree
            .clone()
            .unwrap_or_else(|| PaneNode::leaf(focused));

        Self {
            pane_tree: Some(base.with_split(focused, dir, new_tab, place_new_first)),
            active_tab_id: Some(new_tab),
            ..self.clone()
        }
    }

    /// Swap the tab shown by the `target` pane leaf for `replacement`, focusing
    /// it. If `replacement` is already shown elsewhere it's removed from there
    /// first (so it appears once). No-op if `target == replacement`.
    pub fn with_pane_leaf_swapped(&self, target: TabId, replacement: TabId) -> Self {
        if target == replacement {
            return self.clone();
        }
        let Some(tree) = &self.pane_tree else {
            return Self {
                active_tab_id: Some(replacement),
                ..self.clone()
            };
        };
        let base = if tree.contains(replacement) {
            tree.with_closed_leaf(replacement)
                .unwrap_or_else(|| PaneNode::leaf(target))
        } else {
            tree.clone()
        };

        Self {
            pane_tree: Some(base.with_leaf_replaced(target, replacement)),
            active_tab_id: Some(replacement),
            ..self.clone()
        }
    }

    /// Split the `target` pane along `dir`, placing the already-open `moved` tab
    /// in the new pane (and focusing it). If `moved` is currently shown in
    /// another pane it is first removed from there so it appears exactly once.
    /// `place_new_first` puts `moved` in the left/top slot. No-op if
    /// `target == moved`.
    pub fn with_pane_split_with(
        &self,
        target: TabId,
        dir: SplitDir,
        place_new_first: bool,
        moved: TabId,
    ) -> Self {
        if target == moved {
            return self.clone();
        }

        let anchor = self.active_tab_id.unwrap_or(target);
        let mut base = self
            .pane_tree
            .clone()
            .unwrap_or_else(|| PaneNode::leaf(anchor));
        if base.contains(moved) {
            base = base
                .with_closed_leaf(moved)
                .unwrap_or_else(|| PaneNode::leaf(target));
        }
        if !base.contains(target) {
            base = PaneNode::leaf(target);
        }

        Self {
            pane_tree: Some(base.with_split(target, dir, moved, place_new_first)),
            active_tab_id: Some(moved),
            ..self.clone()
        }
    }

    /// Reconcile the pane layout after `removed` has left `tab_order`. Collapses
    /// the split when only one leaf remains and keeps `active_tab_id` pointing at
    /// a surviving leaf.
    pub fn with_pane_after_removed(&self, removed: TabId) -> Self {
        let Some(tree) = &self.pane_tree else {
            return self.clone();
        };
        if !tree.contains(removed) {
            return self.clone();
        }

        match tree.with_closed_leaf(removed) {
            None => Self {
                pane_tree: None,
                ..self.clone()
            },
            Some(t) if t.is_leaf() => Self {
                pane_tree: None,
                active_tab_id: Some(t.first_leaf()),
                ..self.clone()
            },
            Some(t) => {
                let active = match self.active_tab_id {
                    Some(a) if t.contains(a) => Some(a),
                    _ => Some(t.first_leaf()),
                };
                Self {
                    pane_tree: Some(t),
                    active_tab_id: active,
                    ..self.clone()
                }
            }
        }
    }

    /// Set the ratio (permille) of the split reached by `path`.
    pub fn with_pane_ratio(&self, path: &[PaneBranch], ratio: u16) -> Self {
        match &self.pane_tree {
            Some(tree) => Self {
                pane_tree: Some(tree.with_ratio_at(path, ratio)),
                ..self.clone()
            },
            None => self.clone(),
        }
    }
}
