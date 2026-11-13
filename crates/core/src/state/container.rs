use super::*;
use crate::ids::ContainerId;
use crate::privacy::policy::PrivacyMode;
use crate::workspaces::container::{Container, ContainerKind};
use crate::workspaces::proxy::UpstreamProxy;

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

    pub fn with_workspace_privacy_mode(
        &self,
        workspace: WorkspaceId,
        mode: PrivacyMode,
    ) -> WisResult<Self> {
        self.map_container_of(workspace, |c| c.with_privacy_mode(mode))
    }

    pub fn with_workspace_upstream_proxy(
        &self,
        workspace: WorkspaceId,
        upstream: Option<UpstreamProxy>,
    ) -> WisResult<Self> {
        self.map_container_of(workspace, |c| c.with_upstream_proxy(upstream.clone()))
    }

    pub fn with_workspace_lockdown(
        &self,
        workspace: WorkspaceId,
        lockdown: bool,
    ) -> WisResult<Self> {
        self.map_container_of(workspace, |c| c.with_lockdown(lockdown))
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

    fn map_container_of(
        &self,
        workspace: WorkspaceId,
        change: impl Fn(&Container) -> Container,
    ) -> WisResult<Self> {
        let id = self.container_of(workspace)?.id;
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

    fn kinds(state: &BrowserState) -> Vec<ContainerKind> {
        state.containers.iter().map(|c| c.kind).collect()
    }

    #[test]
    fn a_fresh_profile_has_global_and_the_first_workspace_s_own_container() {
        let state = BrowserState::new_with_defaults();
        assert_eq!(
            kinds(&state),
            [ContainerKind::Global, ContainerKind::Regular]
        );
        let first = state.workspaces[0].id;
        let own = state.container_of(first).expect("own container");
        assert_eq!(own.id.as_uuid(), first.as_uuid());
        assert!(state.container(GLOBAL_CONTAINER_ID).is_ok());
        assert!(state.invariant_violations().is_empty());
    }

    #[test]
    fn a_new_workspace_gets_its_own_container_in_the_default_mode() {
        let state = BrowserState::new_with_defaults().with_settings(UserSettingsPatch {
            default_privacy_mode: Some(PrivacyMode::Strict),
            ..Default::default()
        });
        let (state, work) = state.with_new_workspace("Work".into(), AccentColor::Mint);
        let own = state.container_of(work.id).expect("own container");
        assert_eq!(own.name, "Work");
        assert_eq!(own.kind, ContainerKind::Regular);
        assert_eq!(own.privacy_mode, PrivacyMode::Strict);

        let (state, private) =
            state.with_new_private_workspace("Private".into(), AccentColor::Mint);
        assert!(state.container_of(private.id).expect("own").is_private());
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
        let state = state
            .with_workspace_privacy_mode(id, PrivacyMode::Permissive)
            .and_then(|s| s.with_workspace_upstream_proxy(id, Some(UpstreamProxy::Tor)))
            .and_then(|s| s.with_workspace_lockdown(id, true))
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

        let missing = WorkspaceId::new();
        assert!(matches!(
            state.with_workspace_lockdown(missing, true),
            Err(WisError::WorkspaceNotFound { .. })
        ));
    }

    #[test]
    fn removing_a_workspace_drops_its_own_container_but_never_global() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let state = state.with_workspace_removed(work.id).expect("removed");
        assert_eq!(
            kinds(&state),
            [ContainerKind::Global, ContainerKind::Regular]
        );
        assert!(matches!(
            state.container(ContainerId::of_workspace(work.id)),
            Err(WisError::ContainerNotFound { .. })
        ));
    }

    #[test]
    fn a_workspace_needs_its_container_and_a_profile_one_global() {
        let mut state = BrowserState::new_with_defaults();
        state.containers.retain(|c| c.id == GLOBAL_CONTAINER_ID);
        assert_eq!(state.invariant_violations().len(), 1, "orphaned workspace");

        let mut state = BrowserState::new_with_defaults();
        state.containers.retain(|c| c.id != GLOBAL_CONTAINER_ID);
        assert_eq!(state.invariant_violations().len(), 1, "no Global container");
    }

    #[test]
    fn renaming_a_workspace_renames_its_own_container() {
        let state = BrowserState::new_with_defaults();
        let id = state.workspaces[0].id;
        let state = state
            .with_renamed_workspace(id, "Home".into())
            .expect("renamed");
        assert_eq!(state.container_of(id).expect("own").name, "Home");
        assert_eq!(
            state.container(GLOBAL_CONTAINER_ID).expect("global").name,
            "Global"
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
        let state = state
            .with_workspace_container(home, GLOBAL_CONTAINER_ID)
            .and_then(|s| s.with_workspace_container(work.id, GLOBAL_CONTAINER_ID))
            .expect("linked");
        assert!(state.invariant_violations().is_empty());
        let linked: Vec<WorkspaceId> = state
            .workspaces_in(GLOBAL_CONTAINER_ID)
            .map(|w| w.id)
            .collect();
        assert_eq!(linked, [home, work.id]);

        let state = state
            .with_workspace_privacy_mode(home, PrivacyMode::Strict)
            .expect("mode");
        assert_eq!(
            state.container_of(work.id).expect("work").privacy_mode,
            PrivacyMode::Strict
        );
        assert!(
            state.container(ContainerId::of_workspace(work.id)).is_ok(),
            "its own container stays, with its site data"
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
        let mut twice = BrowserState::new_with_defaults();
        twice.containers.push(twice.containers[1].clone());
        assert_eq!(twice.invariant_violations().len(), 1);

        let mut posing = BrowserState::new_with_defaults();
        posing.containers[0].kind = ContainerKind::Regular;
        assert_eq!(posing.invariant_violations().len(), 1);
    }
}
