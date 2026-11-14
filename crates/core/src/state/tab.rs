use super::*;

impl BrowserState {
    /// Append a focused new tab in `folder` (None = loose). Shared by
    /// [`with_new_tab`](Self::with_new_tab) and [`with_new_loose_tab`](Self::with_new_loose_tab).
    fn with_tab_created(
        &self,
        workspace_id: WorkspaceId,
        url_str: &str,
        folder: Option<TabFolderId>,
        focus: bool,
    ) -> WisResult<(Self, Tab)> {
        let url = Url::parse(url_str).map_err(|_| WisError::InvalidUrl {
            url: url_str.to_string(),
        })?;
        self.workspace(workspace_id)?;

        let tab = Tab::new(workspace_id, url).with_folder(folder);
        let tab_id = tab.id;

        let mut tabs = self.tabs.clone();
        tabs.push(tab.clone());

        let workspaces: Vec<Workspace> = self
            .workspaces
            .iter()
            .map(|w| {
                if w.id == workspace_id {
                    let appended = w.with_tab_appended(tab_id);
                    // A background tab is appended but does not steal focus.
                    if focus {
                        appended
                            .with_focused_tab(tab_id)
                            .with_selected_folder(folder)
                    } else {
                        appended
                    }
                } else {
                    w.clone()
                }
            })
            .collect();

        Ok((
            Self {
                workspaces,
                tabs,
                ..self.clone()
            },
            tab,
        ))
    }

    /// New tabs file into the workspace's selected folder; with no selection
    /// they are loose. Used by Cmd+T, link opens, and bookmark opens.
    pub fn with_new_tab(&self, workspace_id: WorkspaceId, url_str: &str) -> WisResult<(Self, Tab)> {
        let folder = self.workspace(workspace_id)?.selected_folder_id;
        self.with_tab_created(workspace_id, url_str, folder, true)
    }

    /// Like [`Self::with_new_tab`] but the new tab is **not** focused and lands
    /// beside its opener (see [`Self::with_new_related_tab`]). Backs
    /// Cmd/middle-click "open link in a new background tab".
    pub fn with_new_background_tab(
        &self,
        workspace_id: WorkspaceId,
        url_str: &str,
    ) -> WisResult<(Self, Tab)> {
        self.with_new_related_tab(workspace_id, url_str, false)
    }

    /// Open a tab right after the active tab, behind any tabs already opened from
    /// it, so a run of link opens keeps link order. Appends like
    /// [`Self::with_new_tab`] when there is no active tab or the new tab files
    /// into a different folder than the active one.
    pub fn with_new_related_tab(
        &self,
        workspace_id: WorkspaceId,
        url_str: &str,
        focus: bool,
    ) -> WisResult<(Self, Tab)> {
        let folder = self.workspace(workspace_id)?.selected_folder_id;
        let position = self.related_insert_index(workspace_id, folder);
        let (next, tab) = self.with_tab_created(workspace_id, url_str, folder, focus)?;
        let Some(position) = position else {
            return Ok((next, tab));
        };
        let mut order = next.workspace(workspace_id)?.tab_order.clone();

        order.retain(|t| *t != tab.id);
        order.insert(position.min(order.len()), tab.id);

        Ok((next.with_tab_order(workspace_id, order)?, tab))
    }

    fn related_insert_index(
        &self,
        workspace_id: WorkspaceId,
        folder: Option<TabFolderId>,
    ) -> Option<usize> {
        let workspace = self.workspace(workspace_id).ok()?;
        let active = self.tab(workspace.active_tab_id?).ok()?;
        if active.folder_id != folder {
            return None;
        }

        let index = workspace.tab_order.iter().position(|t| *t == active.id)?;
        let opened_since = workspace.tab_order[index + 1..]
            .iter()
            .take_while(|id| {
                self.tab(**id)
                    .map(|t| t.folder_id == folder && t.created_at >= active.last_active_at)
                    .unwrap_or(false)
            })
            .count();

        Some(index + 1 + opened_since)
    }

    /// Append a new tab that is always loose (outside any folder), regardless of
    /// the selected folder, which clears since the loose tab takes focus. Used
    /// by the explicit "+ New tab" affordance and reopen-closed-tab.
    pub fn with_new_loose_tab(
        &self,
        workspace_id: WorkspaceId,
        url_str: &str,
    ) -> WisResult<(Self, Tab)> {
        self.with_tab_created(workspace_id, url_str, None, true)
    }

    pub fn with_tab_closed(&self, id: TabId) -> WisResult<Self> {
        let tab = self.tab(id)?;
        let workspace_id = tab.workspace_id;

        let tabs: Vec<Tab> = self.tabs.iter().filter(|t| t.id != id).cloned().collect();

        let workspaces: Vec<Workspace> = self
            .workspaces
            .iter()
            .map(|w| {
                if w.id != workspace_id {
                    return w.clone();
                }

                let next = w.with_tab_removed(id).with_pane_after_removed(id);
                if w.active_tab_id != Some(id) {
                    return next;
                }

                next.with_selected_folder_of_active(&tabs)
            })
            .collect();

        Ok(Self {
            workspaces,
            tabs,
            ..self.clone()
        })
    }

    /// Close `id`, and if it is a pane in a split, show another tab in its
    /// place so the split stays: the first of `recent` (most recent first) in
    /// the same workspace and not already in a pane, else the nearest such tab
    /// in tab order. With none, the pane collapses as in [`Self::with_tab_closed`].
    pub fn with_tab_closed_keeping_split(&self, id: TabId, recent: &[TabId]) -> WisResult<Self> {
        let workspace = self.workspace(self.tab(id)?.workspace_id)?;
        let Some(tree) = workspace
            .pane_tree
            .as_ref()
            .filter(|tree| tree.contains(id))
        else {
            return self.with_tab_closed(id);
        };
        let order = &workspace.tab_order;
        let free = |tab: &&TabId| **tab != id && !tree.contains(**tab) && order.contains(tab);
        let at = order.iter().position(|tab| *tab == id).unwrap_or(0);
        let nearest = order[..at].iter().rev().chain(&order[at..]).find(free);
        let Some(refill) = recent.iter().find(free).or(nearest).copied() else {
            return self.with_tab_closed(id);
        };

        let swapped = workspace.with_pane_leaf_swapped(id, refill);
        let swapped = match workspace.active_tab_id {
            Some(focused) if focused != id => swapped.with_active_tab(focused),
            _ => swapped.with_selected_folder_of_active(&self.tabs),
        };
        let workspaces: Vec<Workspace> = self
            .workspaces
            .iter()
            .map(|w| {
                if w.id == swapped.id {
                    swapped.clone()
                } else {
                    w.clone()
                }
            })
            .collect();

        Self {
            workspaces,
            ..self.clone()
        }
        .with_tab_closed(id)
    }

    /// Moves a tab to another workspace in its container, keeping its live page.
    /// It arrives loose and unpinned, as the active tab.
    pub fn with_tab_moved_within_container(&self, id: TabId, to: WorkspaceId) -> WisResult<Self> {
        let tab = self.tab(id)?;
        let from = tab.workspace_id;
        if self.container_of(from)?.id != self.container_of(to)?.id {
            return Err(WisError::InvalidInput {
                message: "a tab keeps its page only within its container".to_owned(),
            });
        }
        if from == to {
            return Ok(self.clone());
        }

        let moved = Tab {
            workspace_id: to,
            ..tab.with_pinned(false).with_folder(None)
        };
        let tabs: Vec<Tab> = self
            .tabs
            .iter()
            .map(|t| if t.id == id { moved.clone() } else { t.clone() })
            .collect();
        let workspaces: Vec<Workspace> = self
            .workspaces
            .iter()
            .map(|w| {
                if w.id == from {
                    let next = w.with_tab_removed(id).with_pane_after_removed(id);
                    if w.active_tab_id == Some(id) {
                        next.with_selected_folder_of_active(&tabs)
                    } else {
                        next
                    }
                } else if w.id == to {
                    w.with_tab_appended(id)
                        .with_focused_tab(id)
                        .with_selected_folder(None)
                } else {
                    w.clone()
                }
            })
            .collect();

        Ok(Self {
            workspaces,
            tabs,
            ..self.clone()
        })
    }

    pub fn with_tab_order(&self, workspace_id: WorkspaceId, order: Vec<TabId>) -> WisResult<Self> {
        let workspace = self.workspace(workspace_id)?;

        let current: HashSet<TabId> = workspace.tab_order.iter().copied().collect();
        let next: HashSet<TabId> = order.iter().copied().collect();
        if current != next {
            return Err(WisError::InvalidInput {
                message: "new tab order must contain exactly the workspace's existing tabs"
                    .to_string(),
            });
        }

        let workspaces: Vec<Workspace> = self
            .workspaces
            .iter()
            .map(|w| {
                if w.id == workspace_id {
                    w.with_tab_order(order.clone())
                } else {
                    w.clone()
                }
            })
            .collect();

        Ok(Self {
            workspaces,
            ..self.clone()
        })
    }

    pub fn with_tab_pinned(&self, id: TabId, pinned: bool) -> WisResult<(Self, Tab)> {
        // Pinned tabs are always loose: pinning removes folder membership.
        let updated_tab = if pinned {
            self.tab(id)?.with_pinned(true).with_folder(None)
        } else {
            self.tab(id)?.with_pinned(false)
        };
        let workspace_id = updated_tab.workspace_id;

        let tabs: Vec<Tab> = self
            .tabs
            .iter()
            .map(|t| {
                if t.id == id {
                    updated_tab.clone()
                } else {
                    t.clone()
                }
            })
            .collect();

        let workspaces: Vec<Workspace> = self
            .workspaces
            .iter()
            .map(|w| {
                if w.id != workspace_id {
                    return w.clone();
                }

                let next = w.with_pinned(id, pinned);
                if w.active_tab_id == Some(id) {
                    next.with_selected_folder_of_active(&tabs)
                } else {
                    next
                }
            })
            .collect();

        Ok((
            Self {
                workspaces,
                tabs,
                ..self.clone()
            },
            updated_tab,
        ))
    }

    // -- tab folders --------------------------------------------------------

    /// Replace a tab's URL. The title is also bumped to the site name as a
    /// placeholder: useful when initiating the navigation (URL bar, new
    /// tab) because the real `<title>` arrives via a separate event afterward
    /// and overwrites this placeholder. `last_active_at` is refreshed.
    pub fn with_navigated_tab(&self, id: TabId, url_str: &str) -> WisResult<(Self, Tab)> {
        let url = Url::parse(url_str).map_err(|_| WisError::InvalidUrl {
            url: url_str.to_string(),
        })?;
        let current = self.tab(id)?;
        let updated = current
            .with_url(url.clone())
            .with_title(crate::tabs::tab::placeholder_title(&url))
            .touched();

        Ok((self.replace_tab(id, &updated), updated))
    }

    /// Sync a tab's URL from a navigation event the webview originated
    /// itself (in-page link, history hop). Unlike [`with_navigated_tab`](Self::with_navigated_tab),
    /// the title is **left alone**: wry's `on_document_title_changed`
    /// is the source of truth for that. Idempotent when the URL doesn't
    /// actually change.
    pub fn with_tab_url_synced(&self, id: TabId, url_str: &str) -> WisResult<Self> {
        let url = Url::parse(url_str).map_err(|_| WisError::InvalidUrl {
            url: url_str.to_string(),
        })?;
        let current = self.tab(id)?;
        if current.url == url {
            return Ok(self.clone());
        }
        let updated = current.with_url(url);

        Ok(self.replace_tab(id, &updated))
    }

    /// Update a tab's title. Idempotent when the title doesn't change.
    pub fn with_tab_title(&self, id: TabId, title: String) -> WisResult<Self> {
        let current = self.tab(id)?;
        if current.title == title {
            return Ok(self.clone());
        }
        let updated = current.with_title(title);

        Ok(self.replace_tab(id, &updated))
    }

    /// Toggle a tab's `loading` flag. Idempotent when the value doesn't change.
    pub fn with_tab_loading(&self, id: TabId, loading: bool) -> WisResult<Self> {
        let current = self.tab(id)?;
        if current.loading == loading {
            return Ok(self.clone());
        }
        let updated = current.with_loading(loading);

        Ok(self.replace_tab(id, &updated))
    }

    /// Set (or clear) a tab's load failure. Idempotent when unchanged.
    pub fn with_tab_load_error(
        &self,
        id: TabId,
        load_error: Option<crate::navigation::load_error::LoadError>,
    ) -> WisResult<Self> {
        let current = self.tab(id)?;
        if current.load_error == load_error {
            return Ok(self.clone());
        }

        Ok(self.replace_tab(id, &current.with_load_error(load_error)))
    }

    /// Update a tab's back/forward history availability. Idempotent when
    /// neither direction changes.
    pub fn with_tab_nav_state(&self, id: TabId, back: bool, forward: bool) -> WisResult<Self> {
        let current = self.tab(id)?;
        if current.can_go_back == back && current.can_go_forward == forward {
            return Ok(self.clone());
        }
        let updated = current.with_nav_state(back, forward);

        Ok(self.replace_tab(id, &updated))
    }

    /// Toggle a tab's `reader` flag. Idempotent when the value doesn't change.
    pub fn with_tab_reader(&self, id: TabId, reader: bool) -> WisResult<Self> {
        let current = self.tab(id)?;
        if current.reader == reader {
            return Ok(self.clone());
        }

        let updated = current.with_reader(reader);

        Ok(self.replace_tab(id, &updated))
    }

    /// Toggle a tab's `translated` flag. Idempotent when the value doesn't change.
    pub fn with_tab_translated(&self, id: TabId, translated: bool) -> WisResult<Self> {
        let current = self.tab(id)?;
        if current.translated == translated {
            return Ok(self.clone());
        }

        let updated = current.with_translated(translated);

        Ok(self.replace_tab(id, &updated))
    }

    /// Set or clear the language a tab's page offers to translate from.
    /// Idempotent when the value doesn't change.
    pub fn with_tab_translatable_from(
        &self,
        id: TabId,
        translatable_from: Option<String>,
    ) -> WisResult<Self> {
        let current = self.tab(id)?;
        if current.translatable_from == translatable_from {
            return Ok(self.clone());
        }

        let updated = current.with_translatable_from(translatable_from);

        Ok(self.replace_tab(id, &updated))
    }

    /// Update a tab's favicon reference. Idempotent when the value doesn't change.
    pub fn with_tab_favicon(
        &self,
        id: TabId,
        favicon: Option<crate::tabs::tab::FaviconRef>,
    ) -> WisResult<Self> {
        let current = self.tab(id)?;
        if current.favicon == favicon {
            return Ok(self.clone());
        }
        let updated = current.with_favicon(favicon);

        Ok(self.replace_tab(id, &updated))
    }

    /// Internal helper: produce a new state with the tab at `id` swapped for
    /// `updated`. Caller must guarantee `id == updated.id`.
    fn replace_tab(&self, id: TabId, updated: &Tab) -> Self {
        let tabs: Vec<Tab> = self
            .tabs
            .iter()
            .map(|t| {
                if t.id == id {
                    updated.clone()
                } else {
                    t.clone()
                }
            })
            .collect();

        Self {
            tabs,
            ..self.clone()
        }
    }

    pub fn with_active_tab(&self, id: TabId) -> WisResult<Self> {
        let touched_tab = self.tab(id)?.touched();
        let workspace_id = touched_tab.workspace_id;

        let tabs: Vec<Tab> = self
            .tabs
            .iter()
            .map(|t| {
                if t.id == id {
                    touched_tab.clone()
                } else {
                    t.clone()
                }
            })
            .collect();

        let workspaces: Vec<Workspace> = self
            .workspaces
            .iter()
            .map(|w| {
                if w.id == workspace_id {
                    let focused = w
                        .with_focused_tab(id)
                        .with_selected_folder(touched_tab.folder_id);
                    match touched_tab.folder_id {
                        Some(folder_id) => focused.with_folder_collapsed(folder_id, false),
                        None => focused,
                    }
                } else {
                    w.clone()
                }
            })
            .collect();

        Ok(Self {
            workspaces,
            tabs,
            ..self.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Home and Work, both linked to Global, with two tabs in Home.
    fn shared() -> (BrowserState, WorkspaceId, WorkspaceId, TabId, TabId) {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let home = state.workspaces[0].id;
        let (state, kept) = state.with_new_tab(home, "https://a.example/").expect("a");
        let (state, moved) = state.with_new_tab(home, "https://b.example/").expect("b");
        (state, home, work.id, kept.id, moved.id)
    }

    #[test]
    fn a_tab_moved_within_its_container_keeps_its_page() {
        let (state, home, work, kept, moved) = shared();
        let (state, _) = state.with_tab_pinned(moved, true).expect("pinned");
        let before = state.tab(moved).expect("tab").clone();

        let state = state
            .with_tab_moved_within_container(moved, work)
            .expect("moved");

        let tab = state.tab(moved).expect("same tab");
        assert_eq!(tab.workspace_id, work);
        assert_eq!((&tab.url, &tab.title), (&before.url, &before.title));
        assert!(!tab.pinned && tab.folder_id.is_none(), "arrives loose");
        let from = state.workspace(home).expect("home");
        assert!(!from.tab_order.contains(&moved) && !from.pinned_tab_ids.contains(&moved));
        assert_eq!(from.active_tab_id, Some(kept));
        let to = state.workspace(work).expect("work");
        assert_eq!(to.tab_order.last(), Some(&moved));
        assert_eq!(to.active_tab_id, Some(moved));
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn a_tab_moved_out_of_a_split_or_folder_leaves_both_behind() {
        let (state, home, work, kept, moved) = shared();
        let (state, folder) = state
            .with_new_tab_folder(home, "Reading".into(), AccentColor::Mint)
            .expect("folder");
        let state = state
            .with_tab_assigned_folder(moved, Some(folder.id))
            .and_then(|s| s.with_pane_split_with(home, kept, SplitDir::Horizontal, false, moved))
            .and_then(|s| s.with_tab_moved_within_container(moved, work))
            .expect("moved");

        let from = state.workspace(home).expect("home");
        assert!(from
            .pane_tree
            .as_ref()
            .is_none_or(|tree| !tree.contains(moved)));
        assert_eq!(from.active_tab_id, Some(kept));
        assert_ne!(from.selected_folder_id, Some(folder.id));
        assert_eq!(
            state.workspace(work).expect("work").selected_folder_id,
            None
        );
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn a_tab_moved_into_a_split_takes_the_focused_pane() {
        let (state, _, work, _, moved) = shared();
        let (state, first) = state.with_new_tab(work, "https://c.example/").expect("c");
        let (state, second) = state
            .with_pane_split(work, SplitDir::Horizontal, false, "https://d.example/")
            .expect("split");

        let state = state
            .with_tab_moved_within_container(moved, work)
            .expect("moved");

        let to = state.workspace(work).expect("work");
        let tree = to.pane_tree.as_ref().expect("still split");
        assert!(tree.contains(moved) && tree.contains(first.id) && !tree.contains(second.id));
        assert_eq!(to.active_tab_id, Some(moved));
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn a_tab_detached_from_a_saved_container_moves_live_but_not_a_private_one() {
        let (state, home, _, _, moved) = shared();
        let (state, detached) =
            state.with_new_workspace_from("New".into(), AccentColor::Mint, home);
        let state = state
            .with_tab_moved_within_container(moved, detached.id)
            .expect("same container");
        assert_eq!(
            state.tab(moved).expect("same tab").workspace_id,
            detached.id
        );
        assert_eq!(
            state.workspace(detached.id).expect("new").tab_order,
            [moved]
        );
        assert!(state.invariant_violations().is_empty());

        let (state, private) = state.with_new_private_workspace("Private".into(), AccentColor::Ink);
        let (state, secret) = state
            .with_new_tab(private.id, "https://c.example/")
            .expect("c");
        let (state, opened) =
            state.with_new_workspace_from("New".into(), AccentColor::Mint, private.id);
        assert!(matches!(
            state.with_tab_moved_within_container(secret.id, opened.id),
            Err(WisError::InvalidInput { .. })
        ));
    }

    #[test]
    fn a_live_move_stays_in_its_container() {
        let (state, home, _, _, moved) = shared();
        let (state, own) = state.with_new_workspace("Own".into(), AccentColor::Mint);
        let (state, _) = state.with_new_container_for(own.id).expect("own");

        assert!(matches!(
            state.with_tab_moved_within_container(moved, own.id),
            Err(WisError::InvalidInput { .. })
        ));
        assert!(matches!(
            state.with_tab_moved_within_container(moved, WorkspaceId::new()),
            Err(WisError::WorkspaceNotFound { .. })
        ));
        assert!(matches!(
            state.with_tab_moved_within_container(TabId::new(), home),
            Err(WisError::TabNotFound { .. })
        ));
    }
}
