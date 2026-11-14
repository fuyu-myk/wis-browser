use super::*;
use crate::ids::ContainerId;
use crate::privacy::policy::PrivacyMode;
use crate::workspaces::container::{
    clean_container_name, Container, ContainerKind, MAX_CONTAINER_NAME_CHARS,
};
use crate::workspaces::proxy::UpstreamProxy;

/// `name` (already cleaned) or, when `taken`, `name 2`, `name 3` and so on.
pub(crate) fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| match n {
            1 => name.to_owned(),
            n => numbered(name, n),
        })
        .find(|candidate| !taken(candidate))
        .expect("some numbered name is free")
}

/// `name n`, cut so it stays within [`MAX_CONTAINER_NAME_CHARS`].
fn numbered(name: &str, n: u32) -> String {
    let suffix = format!(" {n}");
    let room = MAX_CONTAINER_NAME_CHARS.saturating_sub(suffix.chars().count());
    let base: String = name.chars().take(room).collect();
    format!("{}{suffix}", base.trim_end())
}

impl BrowserState {
    pub fn container(&self, id: ContainerId) -> WisResult<&Container> {
        self.containers
            .iter()
            .find(|c| c.id == id)
            .ok_or(WisError::ContainerNotFound { id })
    }

    /// The container a workspace's pages run in.
    pub fn container_of(&self, workspace: WorkspaceId) -> WisResult<&Container> {
        self.container(self.workspace(workspace)?.container_id)
    }

    /// Whether the workspace runs in a private container. Errors when the
    /// workspace or its container is missing.
    pub fn is_private(&self, workspace: WorkspaceId) -> WisResult<bool> {
        Ok(self.container_of(workspace)?.is_private())
    }

    /// Adds a saved container in the default privacy mode, linked to nothing,
    /// named `name` (cleaned, "New container" when empty) or, when that is
    /// taken, `name 2`, `name 3` and so on.
    pub fn with_new_container(&self, name: &str) -> (Self, Container) {
        let name = clean_container_name(name).unwrap_or_else(|| "New container".to_owned());
        let container = Container {
            id: ContainerId::new(),
            name: self.free_container_name(&name),
            kind: ContainerKind::Regular,
            privacy_mode: self.settings.default_privacy_mode,
            upstream_proxy: None,
            lockdown: false,
        };
        let mut containers = self.containers.clone();
        containers.push(container.clone());
        (
            Self {
                containers,
                ..self.clone()
            },
            container,
        )
    }

    /// `name` (already cleaned) or, when a container has it, `name 2`,
    /// `name 3` and so on.
    pub(crate) fn free_container_name(&self, name: &str) -> String {
        free_name(name, |candidate| {
            self.containers.iter().any(|c| c.name == candidate)
        })
    }

    /// Gives a regular workspace a new container named after it. Its previous
    /// container stays, with its site data.
    pub fn with_new_container_for(&self, workspace: WorkspaceId) -> WisResult<(Self, Container)> {
        let (next, container) = self.with_new_container(&self.workspace(workspace)?.name);
        Ok((
            next.with_workspace_container(workspace, container.id)?,
            container,
        ))
    }

    pub fn workspaces_in(&self, container: ContainerId) -> impl Iterator<Item = &Workspace> {
        self.workspaces
            .iter()
            .filter(move |w| w.container_id == container)
    }

    /// Links the workspace to another saved container. Its previous container
    /// stays, with its site data.
    pub fn with_workspace_container(
        &self,
        workspace: WorkspaceId,
        container: ContainerId,
    ) -> WisResult<Self> {
        let linked = self.container_of(workspace)?;
        let target = self.container(container)?;
        if linked.is_private() {
            return Err(WisError::InvalidInput {
                message: "a private workspace keeps its own container".to_owned(),
            });
        }
        if target.is_private() {
            return Err(WisError::InvalidInput {
                message: "a private container belongs to its private workspace".to_owned(),
            });
        }

        let workspaces = self
            .workspaces
            .iter()
            .map(|w| {
                if w.id == workspace {
                    Workspace {
                        container_id: container,
                        ..w.clone()
                    }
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

    pub fn with_container_privacy_mode(
        &self,
        container: ContainerId,
        mode: PrivacyMode,
    ) -> WisResult<Self> {
        self.map_container(container, |c| c.with_privacy_mode(mode))
    }

    pub fn with_container_upstream_proxy(
        &self,
        container: ContainerId,
        upstream: Option<UpstreamProxy>,
    ) -> WisResult<Self> {
        self.map_container(container, |c| c.with_upstream_proxy(upstream.clone()))
    }

    pub fn with_container_lockdown(
        &self,
        container: ContainerId,
        lockdown: bool,
    ) -> WisResult<Self> {
        self.map_container(container, |c| c.with_lockdown(lockdown))
    }

    /// Renames a container to a cleaned name no other container has. Global
    /// keeps its name.
    pub fn with_renamed_container(&self, container: ContainerId, name: &str) -> WisResult<Self> {
        if self.container(container)?.kind == ContainerKind::Global {
            return Err(WisError::InvalidInput {
                message: "Global keeps its name".to_owned(),
            });
        }
        let Some(name) = clean_container_name(name) else {
            return Err(WisError::InvalidInput {
                message: "a container needs a name".to_owned(),
            });
        };
        if self
            .containers
            .iter()
            .any(|c| c.id != container && c.name == name)
        {
            return Err(WisError::InvalidInput {
                message: "another container is called that".to_owned(),
            });
        }
        self.map_container(container, |c| c.with_name(&name))
    }

    /// Deletes a saved container: its workspaces move to Global and extensions
    /// forget it. Returns the workspaces moved. Global stays, and a private
    /// container ends with its window.
    pub fn with_container_removed(&self, id: ContainerId) -> WisResult<(Self, Vec<WorkspaceId>)> {
        match self.container(id)?.kind {
            ContainerKind::Global => {
                return Err(WisError::InvalidInput {
                    message: "Global is never deleted".to_owned(),
                })
            }
            ContainerKind::Private => {
                return Err(WisError::InvalidInput {
                    message: "a private container ends with its window".to_owned(),
                })
            }
            ContainerKind::Regular => {}
        }
        let moved: Vec<WorkspaceId> = self.workspaces_in(id).map(|w| w.id).collect();
        let workspaces = self
            .workspaces
            .iter()
            .map(|w| {
                if w.container_id == id {
                    Workspace {
                        container_id: GLOBAL_CONTAINER_ID,
                        ..w.clone()
                    }
                } else {
                    w.clone()
                }
            })
            .collect();
        let containers = self
            .containers
            .iter()
            .filter(|c| c.id != id)
            .cloned()
            .collect();
        let extensions = self
            .settings
            .extensions
            .iter()
            .map(|ext| crate::extensions::installed::InstalledExtension {
                disabled_in: ext
                    .disabled_in
                    .iter()
                    .copied()
                    .filter(|c| *c != id)
                    .collect(),
                ..ext.clone()
            })
            .collect();

        let next = Self {
            workspaces,
            containers,
            ..self.clone()
        }
        .with_extensions(extensions);
        Ok((next, moved))
    }

    /// Each workspace's container exists; a private container holds exactly
    /// one workspace; container ids are unique; Global is there, once, as Global.
    pub(super) fn container_violations(&self) -> Vec<String> {
        let mut errors = Vec::new();
        for ws in &self.workspaces {
            if !self.containers.iter().any(|c| c.id == ws.container_id) {
                errors.push(format!(
                    "workspace {} links to missing container {}",
                    ws.id, ws.container_id
                ));
            }
        }
        for c in self.containers.iter().filter(|c| c.is_private()) {
            let linked = self.workspaces_in(c.id).count();
            if linked != 1 {
                errors.push(format!(
                    "private container {} holds {linked} workspaces",
                    c.id
                ));
            }
        }

        let mut seen = HashSet::new();
        for c in &self.containers {
            if !seen.insert(c.id) {
                errors.push(format!("container {} is listed twice", c.id));
            }
            if (c.id == GLOBAL_CONTAINER_ID) != (c.kind == ContainerKind::Global) {
                errors.push(format!("container {} is {:?}", c.id, c.kind));
            }
        }

        if !seen.contains(&GLOBAL_CONTAINER_ID) {
            errors.push("no Global container".to_owned());
        }

        errors
    }

    fn map_container(
        &self,
        id: ContainerId,
        change: impl Fn(&Container) -> Container,
    ) -> WisResult<Self> {
        self.container(id)?;
        let containers = self
            .containers
            .iter()
            .map(|c| if c.id == id { change(c) } else { c.clone() })
            .collect();

        Ok(Self {
            containers,
            ..self.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::user_settings::UserSettingsPatch;
    use crate::workspaces::container::MAX_CONTAINER_NAME_CHARS;

    fn kinds(state: &BrowserState) -> Vec<ContainerKind> {
        state.containers.iter().map(|c| c.kind).collect()
    }

    #[test]
    fn a_fresh_profile_has_global_and_its_first_workspace_shares_it() {
        let state = BrowserState::new_with_defaults();
        assert_eq!(kinds(&state), [ContainerKind::Global]);
        let first = state.workspaces[0].id;
        assert_eq!(
            state.container_of(first).expect("linked").id,
            GLOBAL_CONTAINER_ID
        );
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn a_new_workspace_shares_global_and_a_private_one_gets_its_own() {
        let state = BrowserState::new_with_defaults();
        let (state, work) = state.with_new_workspace("Work".into(), AccentColor::Mint);
        assert_eq!(work.container_id, GLOBAL_CONTAINER_ID);
        assert_eq!(kinds(&state), [ContainerKind::Global]);

        let (state, private) =
            state.with_new_private_workspace("Private".into(), AccentColor::Mint);
        assert!(state.container_of(private.id).expect("own").is_private());
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn a_workspace_gets_a_new_container_named_after_it_in_the_default_mode() {
        let state = BrowserState::new_with_defaults().with_settings(UserSettingsPatch {
            default_privacy_mode: Some(PrivacyMode::Strict),
            ..Default::default()
        });
        let (state, work) = state.with_new_workspace("Work".into(), AccentColor::Mint);
        let (state, own) = state.with_new_container_for(work.id).expect("made");
        assert_eq!(own.name, "Work");
        assert_eq!(own.kind, ContainerKind::Regular);
        assert_eq!(own.privacy_mode, PrivacyMode::Strict);
        assert_eq!((own.upstream_proxy.clone(), own.lockdown), (None, false));
        assert_eq!(state.container_of(work.id).expect("linked"), &own);
        assert!(state.container(GLOBAL_CONTAINER_ID).is_ok());
        assert!(state.invariant_violations().is_empty());

        let (_, again) = state.with_new_container_for(work.id).expect("again");
        assert_ne!(again.id, own.id, "each is new");
    }

    #[test]
    fn a_private_or_unknown_workspace_gets_no_new_container() {
        let (state, private) = BrowserState::new_with_defaults()
            .with_new_private_workspace("Private".into(), AccentColor::Mint);
        assert!(matches!(
            state.with_new_container_for(private.id),
            Err(WisError::InvalidInput { .. })
        ));
        assert!(matches!(
            state.with_new_container_for(WorkspaceId::new()),
            Err(WisError::WorkspaceNotFound { .. })
        ));
    }

    #[test]
    fn a_workspace_opened_from_another_shares_its_container() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let (state, own) = state.with_new_container_for(work.id).expect("own");
        let (state, opened) =
            state.with_new_workspace_from("Link".into(), AccentColor::Sun, work.id);
        assert_eq!(opened.container_id, own.id);

        let home = state.workspaces[0].id;
        let (state, from_global) =
            state.with_new_workspace_from("Link".into(), AccentColor::Sun, home);
        assert_eq!(from_global.container_id, GLOBAL_CONTAINER_ID);

        let (state, private) = state.with_new_private_workspace("Private".into(), AccentColor::Ink);
        let (state, from_private) =
            state.with_new_workspace_from("Link".into(), AccentColor::Sun, private.id);
        assert!(
            matches!(state.is_private(from_private.id), Ok(true)),
            "a private page opens privately"
        );
        assert_ne!(from_private.container_id, private.container_id);
        let (state, from_gone) =
            state.with_new_workspace_from("Link".into(), AccentColor::Sun, WorkspaceId::new());
        assert_eq!(from_gone.container_id, GLOBAL_CONTAINER_ID);
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn a_new_container_s_name_is_never_taken() {
        let state = BrowserState::new_with_defaults();
        let (state, first) = state.with_new_container("Work");
        let (state, second) = state.with_new_container("Work");
        let (state, third) = state.with_new_container("Work");
        assert_eq!(
            [first.name, second.name, third.name],
            ["Work", "Work 2", "Work 3"]
        );
        let (state, global) = state.with_new_container("Global");
        assert_eq!(global.name, "Global 2");

        let (state, work) = state.with_new_workspace("Work".into(), AccentColor::Mint);
        let (_, own) = state.with_new_container_for(work.id).expect("own");
        assert_eq!(own.name, "Work 4");
    }

    #[test]
    fn renaming_a_workspace_leaves_a_container_it_did_not_start_with() {
        let state = BrowserState::new_with_defaults();
        let id = state.workspaces[0].id;
        let (state, own) = state.with_new_container_for(id).expect("own");
        let state = state
            .with_renamed_workspace(id, "Home".into())
            .expect("renamed");
        assert_eq!(state.container(own.id).expect("own").name, "Personal");
    }

    #[test]
    fn a_container_changes_for_every_workspace_in_it() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let home = state.workspaces[0].id;
        let state = state
            .with_container_privacy_mode(GLOBAL_CONTAINER_ID, PrivacyMode::Strict)
            .and_then(|s| {
                s.with_container_upstream_proxy(GLOBAL_CONTAINER_ID, Some(UpstreamProxy::Tor))
            })
            .and_then(|s| s.with_container_lockdown(GLOBAL_CONTAINER_ID, true))
            .expect("changed");
        for id in [home, work.id] {
            let container = state.container_of(id).expect("global");
            assert_eq!(container.privacy_mode, PrivacyMode::Strict);
            assert_eq!(container.upstream_proxy, Some(UpstreamProxy::Tor));
            assert!(container.lockdown);
        }
        assert!(matches!(
            state.with_container_lockdown(ContainerId::new(), true),
            Err(WisError::ContainerNotFound { .. })
        ));
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn a_container_is_renamed_to_a_trimmed_name_and_global_keeps_its_own() {
        let (state, banking) = BrowserState::new_with_defaults().with_new_container("Banking");
        let state = state
            .with_renamed_container(banking.id, "  Money  ")
            .expect("renamed");
        assert_eq!(state.container(banking.id).expect("there").name, "Money");

        let long = "x".repeat(MAX_CONTAINER_NAME_CHARS + 5);
        let state = state
            .with_renamed_container(banking.id, &long)
            .expect("cut");
        assert_eq!(
            state
                .container(banking.id)
                .expect("there")
                .name
                .chars()
                .count(),
            MAX_CONTAINER_NAME_CHARS
        );

        assert!(matches!(
            state.with_renamed_container(banking.id, "   "),
            Err(WisError::InvalidInput { .. })
        ));
        assert!(matches!(
            state.with_renamed_container(GLOBAL_CONTAINER_ID, "Everything"),
            Err(WisError::InvalidInput { .. })
        ));
        assert!(matches!(
            state.with_renamed_container(ContainerId::new(), "Gone"),
            Err(WisError::ContainerNotFound { .. })
        ));
    }

    #[test]
    fn a_rename_counts_characters_and_trims_after_the_cut() {
        let (state, banking) = BrowserState::new_with_defaults().with_new_container("Banking");
        let accents = "é".repeat(MAX_CONTAINER_NAME_CHARS + 10);
        let state = state
            .with_renamed_container(banking.id, &accents)
            .expect("cut");
        assert_eq!(
            state.container(banking.id).expect("there").name,
            "é".repeat(MAX_CONTAINER_NAME_CHARS)
        );

        let spaced = format!("{}  y", "x".repeat(MAX_CONTAINER_NAME_CHARS - 1));
        let state = state
            .with_renamed_container(banking.id, &spaced)
            .expect("cut");
        assert_eq!(
            state.container(banking.id).expect("there").name,
            "x".repeat(MAX_CONTAINER_NAME_CHARS - 1)
        );
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn a_rename_never_takes_another_container_s_name_or_touches_the_rest() {
        let state = BrowserState::new_with_defaults();
        let (state, banking) = state.with_new_container("Banking");
        let (state, work) = state.with_new_container("Work");
        assert!(matches!(
            state.with_renamed_container(banking.id, "Work"),
            Err(WisError::InvalidInput { .. })
        ));
        assert!(matches!(
            state.with_renamed_container(banking.id, "Global"),
            Err(WisError::InvalidInput { .. })
        ));

        let renamed = state
            .with_renamed_container(banking.id, "Banking")
            .expect("its own name is not taken");
        assert_eq!(renamed, state);
        let renamed = state
            .with_renamed_container(banking.id, "Money")
            .expect("renamed");
        assert_eq!(
            renamed.container(work.id).ok(),
            state.container(work.id).ok()
        );
        assert_eq!(renamed.workspaces, state.workspaces);
    }

    #[test]
    fn a_workspace_s_own_container_takes_its_name_by_the_same_rule() {
        let (state, private) = BrowserState::new_with_defaults()
            .with_new_private_workspace("Private".into(), AccentColor::Ink);
        let state = state
            .with_renamed_container(private.container_id, "Errands")
            .expect("renamed in Settings");
        let long = format!("  {}  ", "x".repeat(MAX_CONTAINER_NAME_CHARS + 5));
        let state = state
            .with_renamed_workspace(private.id, long)
            .expect("renamed");
        assert_eq!(
            state.container(private.container_id).expect("own").name,
            "x".repeat(MAX_CONTAINER_NAME_CHARS)
        );
        let kept = state
            .with_renamed_workspace(private.id, "   ".into())
            .expect("renamed");
        assert_eq!(
            kept.container(private.container_id).expect("own").name,
            "x".repeat(MAX_CONTAINER_NAME_CHARS),
            "an empty name leaves the container's"
        );
        let clash = state
            .with_renamed_workspace(private.id, "Global".into())
            .expect("renamed");
        assert_eq!(
            clash.container(private.container_id).expect("own").name,
            "x".repeat(MAX_CONTAINER_NAME_CHARS),
            "so does another container's name"
        );

        let (state, work) =
            state.with_new_workspace(format!("  {}", "w".repeat(200)), AccentColor::Mint);
        let (_, own) = state.with_new_container_for(work.id).expect("own");
        assert_eq!(own.name, "w".repeat(MAX_CONTAINER_NAME_CHARS));
    }

    #[test]
    fn a_private_container_takes_mode_route_and_lockdown() {
        let (state, private) = BrowserState::new_with_defaults()
            .with_new_private_workspace("Private".into(), AccentColor::Ink);
        let state = state
            .with_container_privacy_mode(private.container_id, PrivacyMode::Strict)
            .and_then(|s| {
                s.with_container_upstream_proxy(private.container_id, Some(UpstreamProxy::Tor))
            })
            .and_then(|s| s.with_container_lockdown(private.container_id, true))
            .expect("changed");
        let own = state.container(private.container_id).expect("own");
        assert_eq!(
            (own.privacy_mode, own.upstream_proxy.clone(), own.lockdown),
            (PrivacyMode::Strict, Some(UpstreamProxy::Tor), true)
        );
        assert!(own.is_private());
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn deleting_a_container_moves_its_workspaces_to_global_and_extensions_forget_it() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let (state, banking) = state.with_new_container_for(work.id).expect("own");
        let (state, kept) = state.with_new_container("Kept");
        let state = state.with_extensions(vec![crate::extensions::installed::InstalledExtension {
            id: "0123456789abcdef0123456789abcdef".into(),
            disabled_in: vec![banking.id, kept.id],
            ..Default::default()
        }]);

        let (state, moved) = state.with_container_removed(banking.id).expect("removed");
        assert_eq!(moved, [work.id]);
        assert_eq!(
            state.container_of(work.id).expect("linked").id,
            GLOBAL_CONTAINER_ID
        );
        assert!(matches!(
            state.container(banking.id),
            Err(WisError::ContainerNotFound { .. })
        ));
        assert_eq!(state.settings.extensions[0].disabled_in, [kept.id]);
        assert!(state.invariant_violations().is_empty());

        let (_, none) = state.with_container_removed(kept.id).expect("unused");
        assert!(none.is_empty());
    }

    #[test]
    fn deleting_a_shared_container_keeps_its_workspaces_tabs_and_the_active_one() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let home = state.workspaces[0].id;
        let (state, shared) = state.with_new_container_for(home).expect("own");
        let state = state
            .with_workspace_container(work.id, shared.id)
            .and_then(|s| s.with_active_workspace(work.id))
            .expect("shared, active");
        let (state, _) = state.with_new_tab(home, "https://a.example/").expect("tab");
        let (state, _) = state
            .with_new_tab(work.id, "https://b.example/")
            .expect("tab");

        let (after, moved) = state.with_container_removed(shared.id).expect("removed");
        assert_eq!(moved, [home, work.id]);
        assert_eq!(after.tabs, state.tabs);
        assert_eq!(after.active_workspace_id, work.id);
        assert!(after.invariant_violations().is_empty());
    }

    #[test]
    fn a_numbered_name_stays_within_the_limit() {
        let long = "x".repeat(MAX_CONTAINER_NAME_CHARS);
        let (state, first) = BrowserState::new_with_defaults().with_new_container(&long);
        let (_, second) = state.with_new_container(&long);
        assert_eq!(first.name, long);
        assert_eq!(second.name.chars().count(), MAX_CONTAINER_NAME_CHARS);
        assert!(second.name.ends_with(" 2"));
    }

    #[test]
    fn global_and_private_containers_are_never_deleted() {
        let (state, private) = BrowserState::new_with_defaults()
            .with_new_private_workspace("Private".into(), AccentColor::Ink);
        assert!(matches!(
            state.with_container_removed(GLOBAL_CONTAINER_ID),
            Err(WisError::InvalidInput { .. })
        ));
        assert!(matches!(
            state.with_container_removed(private.container_id),
            Err(WisError::InvalidInput { .. })
        ));
        assert!(matches!(
            state.with_container_removed(ContainerId::new()),
            Err(WisError::ContainerNotFound { .. })
        ));
    }

    #[test]
    fn a_new_container_stands_alone_until_linked() {
        let state = BrowserState::new_with_defaults();
        let (state, banking) = state.with_new_container("Banking");
        assert_eq!(state.container(banking.id).expect("added").name, "Banking");
        assert_eq!(state.workspaces_in(banking.id).count(), 0);
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn a_workspace_is_private_when_its_container_is() {
        let (state, private) = BrowserState::new_with_defaults()
            .with_new_private_workspace("Private".into(), AccentColor::Mint);
        assert!(matches!(state.is_private(private.id), Ok(true)));
        assert!(matches!(
            state.is_private(state.workspaces[0].id),
            Ok(false)
        ));
        assert!(matches!(
            state.is_private(WorkspaceId::new()),
            Err(WisError::WorkspaceNotFound { .. })
        ));

        let mut lost = state.clone();
        lost.containers.retain(|c| c.id != private.container_id);
        assert!(matches!(
            lost.is_private(private.id),
            Err(WisError::ContainerNotFound { .. })
        ));
    }

    #[test]
    fn a_workspace_s_protection_is_its_container_s() {
        let state = BrowserState::new_with_defaults();
        let id = state.workspaces[0].id;
        let (state, own) = state.with_new_container_for(id).expect("own");
        let state = state
            .with_container_privacy_mode(own.id, PrivacyMode::Permissive)
            .and_then(|s| s.with_container_upstream_proxy(own.id, Some(UpstreamProxy::Tor)))
            .and_then(|s| s.with_container_lockdown(own.id, true))
            .expect("changes");
        let own = state.container_of(id).expect("own");
        assert_eq!(own.privacy_mode, PrivacyMode::Permissive);
        assert_eq!(own.upstream_proxy, Some(UpstreamProxy::Tor));
        assert!(own.lockdown);
        let global = state.container(GLOBAL_CONTAINER_ID).expect("global");
        assert_eq!(
            global.upstream_proxy, None,
            "only its own container changed"
        );
    }

    #[test]
    fn removing_a_workspace_drops_its_unshared_container_but_never_global() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let (state, own) = state.with_new_container_for(work.id).expect("own");
        let state = state.with_workspace_removed(work.id).expect("removed");
        assert_eq!(kinds(&state), [ContainerKind::Global]);
        assert!(matches!(
            state.container(own.id),
            Err(WisError::ContainerNotFound { .. })
        ));

        let (state, home) = state.with_new_workspace("Home".into(), AccentColor::Mint);
        let state = state.with_workspace_removed(home.id).expect("removed");
        assert_eq!(kinds(&state), [ContainerKind::Global]);
    }

    #[test]
    fn a_workspace_needs_its_container_and_a_profile_one_global() {
        let mut state = BrowserState::new_with_defaults();
        state.workspaces[0].container_id = ContainerId::new();
        assert_eq!(state.invariant_violations().len(), 1, "orphaned workspace");

        let mut state = BrowserState::new_with_defaults();
        state.containers.retain(|c| c.id != GLOBAL_CONTAINER_ID);
        assert!(state
            .invariant_violations()
            .contains(&"no Global container".to_owned()));
    }

    #[test]
    fn renaming_a_workspace_renames_the_container_it_had_before_containers() {
        let mut state = BrowserState::new_with_defaults();
        let id = state.workspaces[0].id;
        let own = Container::own(id, "Personal", false, PrivacyMode::Balanced);
        state.containers.push(own.clone());
        let linked = state.with_workspace_container(id, own.id).expect("linked");
        let renamed = linked
            .with_renamed_workspace(id, "Home".into())
            .expect("renamed");
        assert_eq!(renamed.container_of(id).expect("own").name, "Home");
        assert_eq!(
            renamed.container(GLOBAL_CONTAINER_ID).expect("global").name,
            "Global"
        );

        let left = linked
            .with_workspace_container(id, GLOBAL_CONTAINER_ID)
            .and_then(|s| s.with_renamed_workspace(id, "Home".into()))
            .expect("left, renamed");
        assert_eq!(
            left.container(own.id).expect("kept").name,
            "Personal",
            "not once the workspace has left it"
        );
    }

    #[test]
    fn a_private_container_holds_exactly_one_workspace() {
        let (state, private) = BrowserState::new_with_defaults()
            .with_new_private_workspace("Private".into(), AccentColor::Mint);
        let regular = state.workspaces[0].id;

        let mut left = state.clone();
        left.workspaces.iter_mut().for_each(|w| {
            if w.id == private.id {
                w.container_id = GLOBAL_CONTAINER_ID;
            }
        });
        assert_eq!(
            left.invariant_violations(),
            [format!(
                "private container {} holds 0 workspaces",
                private.container_id
            )]
        );

        let mut shared = state.clone();
        shared.workspaces.iter_mut().for_each(|w| {
            if w.id == regular {
                w.container_id = private.container_id;
            }
        });
        assert_eq!(
            shared.invariant_violations(),
            [format!(
                "private container {} holds 2 workspaces",
                private.container_id
            )]
        );
    }

    #[test]
    fn workspaces_linked_to_one_container_share_it() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let home = state.workspaces[0].id;
        let (state, own) = state.with_new_container_for(work.id).expect("own");
        let state = state
            .with_workspace_container(work.id, GLOBAL_CONTAINER_ID)
            .expect("linked");
        assert!(state.invariant_violations().is_empty());
        let linked: Vec<WorkspaceId> = state
            .workspaces_in(GLOBAL_CONTAINER_ID)
            .map(|w| w.id)
            .collect();
        assert_eq!(linked, [home, work.id]);

        let state = state
            .with_container_privacy_mode(GLOBAL_CONTAINER_ID, PrivacyMode::Strict)
            .expect("mode");
        assert_eq!(
            state.container_of(work.id).expect("work").privacy_mode,
            PrivacyMode::Strict
        );
        assert!(
            state.container(own.id).is_ok(),
            "its previous container stays, with its site data"
        );
    }

    #[test]
    fn a_private_workspace_or_container_is_never_shared() {
        let (state, private) = BrowserState::new_with_defaults()
            .with_new_private_workspace("Private".into(), AccentColor::Mint);
        let regular = state.workspaces[0].id;

        assert!(matches!(
            state.with_workspace_container(private.id, GLOBAL_CONTAINER_ID),
            Err(WisError::InvalidInput { .. })
        ));
        assert!(matches!(
            state.with_workspace_container(regular, private.container_id),
            Err(WisError::InvalidInput { .. })
        ));
        assert!(matches!(
            state.with_workspace_container(regular, ContainerId::new()),
            Err(WisError::ContainerNotFound { .. })
        ));
        assert!(matches!(
            state.with_workspace_container(WorkspaceId::new(), GLOBAL_CONTAINER_ID),
            Err(WisError::WorkspaceNotFound { .. })
        ));
    }

    #[test]
    fn container_ids_are_unique_and_only_global_is_global() {
        let (mut twice, banking) = BrowserState::new_with_defaults().with_new_container("Banking");
        twice.containers.push(banking);
        assert_eq!(twice.invariant_violations().len(), 1);

        let mut posing = BrowserState::new_with_defaults();
        posing.containers[0].kind = ContainerKind::Regular;
        assert_eq!(posing.invariant_violations().len(), 1);
    }
}
