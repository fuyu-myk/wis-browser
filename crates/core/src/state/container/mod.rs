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

    /// The saved container only `workspace` uses, which deleting it can take along.
    pub fn container_only_for(&self, workspace: WorkspaceId) -> Option<ContainerId> {
        let container = self.container_of(workspace).ok()?;
        (container.kind == ContainerKind::Regular
            && self.workspaces_in(container.id).all(|w| w.id == workspace))
        .then_some(container.id)
    }

    /// Whether `id` is a saved container no workspace links to.
    pub fn is_unused_saved(&self, id: ContainerId) -> bool {
        self.container(id)
            .is_ok_and(|c| c.kind == ContainerKind::Regular)
            && self.workspaces_in(id).next().is_none()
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

    /// Every container with Lockdown Mode off, for a platform without it.
    #[must_use]
    pub fn without_lockdown(&self) -> Self {
        Self {
            containers: self
                .containers
                .iter()
                .map(|c| c.with_lockdown(false))
                .collect(),
            ..self.clone()
        }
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
mod tests;
