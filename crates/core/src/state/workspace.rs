use super::*;

impl BrowserState {
    /// Append a workspace in the Global container.
    pub fn with_new_workspace(&self, name: String, accent: AccentColor) -> (Self, Workspace) {
        let workspace = Workspace {
            container_id: GLOBAL_CONTAINER_ID,
            ..Workspace::new(name, accent)
        };
        self.with_appended_workspace(workspace, None)
    }

    /// Append a workspace opened from `from`, in `from`'s container: a private
    /// workspace of its own when `from` is private, Global when `from` is gone.
    pub fn with_new_workspace_from(
        &self,
        name: String,
        accent: AccentColor,
        from: WorkspaceId,
    ) -> (Self, Workspace) {
        let from = self.container_of(from).ok();
        if from.is_some_and(Container::is_private) {
            return self.with_new_private_workspace(name, accent);
        }
        let container = from.map_or(GLOBAL_CONTAINER_ID, |c| c.id);
        let workspace = Workspace {
            container_id: container,
            ..Workspace::new(name, accent)
        };
        self.with_appended_workspace(workspace, None)
    }

    /// Append a private workspace, in a private container of its own: its
    /// tabs use an in-memory data store, and neither is ever saved.
    pub fn with_new_private_workspace(
        &self,
        name: String,
        accent: AccentColor,
    ) -> (Self, Workspace) {
        let workspace = Workspace::new(name, accent);
        let own = Container::own(
            workspace.id,
            &workspace.name,
            true,
            self.settings.default_privacy_mode,
        );
        self.with_appended_workspace(workspace, Some(own))
    }

    fn with_appended_workspace(
        &self,
        workspace: Workspace,
        own: Option<Container>,
    ) -> (Self, Workspace) {
        let mut workspaces = self.workspaces.clone();
        workspaces.push(workspace.clone());
        let mut containers = self.containers.clone();
        containers.extend(own);

        (
            Self {
                workspaces,
                containers,
                ..self.clone()
            },
            workspace,
        )
    }

    /// Renames a workspace, and its own container (a private one, or the one
    /// it had before containers) while it still uses it, by the container name
    /// rule.
    pub fn with_renamed_workspace(&self, id: WorkspaceId, name: String) -> WisResult<Self> {
        let own = crate::ids::ContainerId::of_workspace(id);
        let own_name = (self.workspace(id)?.container_id == own)
            .then(|| crate::workspaces::container::clean_container_name(&name))
            .flatten()
            .filter(|n| !self.containers.iter().any(|c| c.id != own && &c.name == n));

        let workspaces = self
            .workspaces
            .iter()
            .map(|w| {
                if w.id == id {
                    w.with_name(name.clone())
                } else {
                    w.clone()
                }
            })
            .collect();
        let containers = self
            .containers
            .iter()
            .map(|c| match &own_name {
                Some(own_name) if c.id == own => c.with_name(own_name),
                _ => c.clone(),
            })
            .collect();

        Ok(Self {
            workspaces,
            containers,
            ..self.clone()
        })
    }

    pub fn with_recoloured_workspace(
        &self,
        id: WorkspaceId,
        accent: crate::workspaces::workspace::AccentColor,
    ) -> WisResult<Self> {
        if !self.workspaces.iter().any(|w| w.id == id) {
            return Err(WisError::WorkspaceNotFound { id });
        }

        let workspaces = self
            .workspaces
            .iter()
            .map(|w| {
                if w.id == id {
                    w.with_accent(accent)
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

    pub fn with_workspace_removed(&self, id: WorkspaceId) -> WisResult<Self> {
        if self.workspaces.len() == 1 {
            return Err(WisError::CannotDeleteLastWorkspace);
        }

        let workspace = self.workspace(id)?;
        let tab_ids_to_remove: HashSet<TabId> = workspace.tab_order.iter().copied().collect();

        let tabs = self
            .tabs
            .iter()
            .filter(|t| !tab_ids_to_remove.contains(&t.id))
            .cloned()
            .collect();

        let workspaces: Vec<Workspace> = self
            .workspaces
            .iter()
            .filter(|w| w.id != id)
            .cloned()
            .collect();

        let active_workspace_id = if self.active_workspace_id == id {
            workspaces[0].id
        } else {
            self.active_workspace_id
        };

        let mut settings = self.settings.clone();
        settings
            .link_routes
            .retain(|route| route.workspace_id != id);
        let containers = self
            .containers
            .iter()
            .filter(|c| c.id != workspace.container_id || !c.is_private())
            .cloned()
            .collect();

        Ok(Self {
            workspaces,
            containers,
            tabs,
            active_workspace_id,
            settings,
        })
    }

    pub fn with_active_workspace(&self, id: WorkspaceId) -> WisResult<Self> {
        if !self.workspaces.iter().any(|w| w.id == id) {
            return Err(WisError::WorkspaceNotFound { id });
        }

        Ok(Self {
            active_workspace_id: id,
            ..self.clone()
        })
    }

    /// Without the drop-in scene `id` in any workspace: those showing it go back to no background.
    pub fn without_scene(&self, id: &str) -> Self {
        Self {
            workspaces: self
                .workspaces
                .iter()
                .map(|w| w.without_scene(id))
                .collect(),
            ..self.clone()
        }
    }

    /// Set or clear a workspace's custom background. Validated at the
    /// boundary: an invalid background never enters state.
    pub fn with_workspace_background(
        &self,
        id: WorkspaceId,
        background: Option<crate::appearance::background::Background>,
    ) -> WisResult<Self> {
        self.workspace(id)?;
        if let Some(bg) = &background {
            bg.validate()?;
        }
        let workspaces = self.map_workspace(id, |w| w.with_background(background.clone()));

        Ok(Self {
            workspaces,
            ..self.clone()
        })
    }

    /// Set or clear a workspace's custom flat dot colour (validated hex).
    pub fn with_workspace_custom_accent(
        &self,
        id: WorkspaceId,
        color: Option<String>,
    ) -> WisResult<Self> {
        self.workspace(id)?;
        if let Some(c) = &color {
            if !crate::appearance::background::is_valid_hex_color(c) {
                return Err(WisError::InvalidInput {
                    message: "custom accent must be #rrggbb hex".to_string(),
                });
            }
        }
        let workspaces = self.map_workspace(id, |w| w.with_custom_accent(color.clone()));

        Ok(Self {
            workspaces,
            ..self.clone()
        })
    }

    /// Activate a custom theme by id, or `None` for the built-in presets.
    /// The id must reference an existing custom theme.
    pub fn with_active_theme(&self, id: Option<crate::ids::ThemeId>) -> WisResult<Self> {
        if let Some(theme_id) = id {
            let exists = self.settings.custom_themes.iter().any(|t| t.id == theme_id);
            if !exists {
                return Err(WisError::InvalidInput {
                    message: format!("unknown theme: {theme_id}"),
                });
            }
        }
        let settings = crate::settings::user_settings::UserSettings {
            active_theme: id,
            ..self.settings.clone()
        };

        Ok(Self {
            settings,
            ..self.clone()
        })
    }
    /// Set or clear a workspace's icon (validated encoded reference).
    pub fn with_workspace_icon(&self, id: WorkspaceId, icon: Option<String>) -> WisResult<Self> {
        self.workspace(id)?;
        Self::validate_icon(&icon)?;
        let workspaces = self.map_workspace(id, |w| w.with_icon(icon.clone()));

        Ok(Self {
            workspaces,
            ..self.clone()
        })
    }
}
