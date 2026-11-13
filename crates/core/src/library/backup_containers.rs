//! A backup's workspaces carry their container's protection inline, in the
//! shape backups had before containers.

use serde::{Deserialize, Serialize, Serializer};

use crate::ids::{ContainerId, WorkspaceId};
use crate::library::backup::{
    ProfileBackup, WorkspaceBookmarks, WorkspaceCanvases, WorkspaceHistory,
};
use crate::privacy::policy::PrivacyMode;
use crate::tabs::tab::Tab;
use crate::workspaces::container::Container;
use crate::workspaces::proxy::UpstreamProxy;
use crate::workspaces::workspace::Workspace;

#[derive(Deserialize)]
pub(crate) struct ProfileBackupShape {
    #[serde(default)]
    workspaces: Vec<BackupWorkspace>,
    #[serde(default)]
    tabs: Vec<Tab>,
    #[serde(default)]
    bookmarks: Vec<WorkspaceBookmarks>,
    #[serde(default)]
    history: Vec<WorkspaceHistory>,
    #[serde(default)]
    canvases: Vec<WorkspaceCanvases>,
}

#[derive(Deserialize)]
struct BackupWorkspace {
    #[serde(flatten)]
    workspace: Workspace,
    #[serde(default)]
    privacy_mode: PrivacyMode,
    #[serde(default)]
    upstream_proxy: Option<UpstreamProxy>,
    #[serde(default)]
    lockdown: bool,
}

impl From<ProfileBackupShape> for ProfileBackup {
    fn from(shape: ProfileBackupShape) -> Self {
        let (workspaces, containers) = shape
            .workspaces
            .into_iter()
            .map(|backed| {
                let workspace = Workspace {
                    container_id: ContainerId::of_workspace(backed.workspace.id),
                    ..backed.workspace
                };
                let container =
                    Container::own(workspace.id, &workspace.name, false, backed.privacy_mode)
                        .with_upstream_proxy(backed.upstream_proxy)
                        .with_lockdown(backed.lockdown);
                (workspace, container)
            })
            .unzip();
        Self {
            workspaces,
            containers,
            tabs: shape.tabs,
            bookmarks: shape.bookmarks,
            history: shape.history,
            canvases: shape.canvases,
        }
    }
}

/// The same shape, borrowed.
#[derive(Serialize)]
struct ProfileBackupView<'a> {
    workspaces: Vec<BackupWorkspaceView<'a>>,
    tabs: &'a [Tab],
    bookmarks: &'a [WorkspaceBookmarks],
    history: &'a [WorkspaceHistory],
    canvases: &'a [WorkspaceCanvases],
}

#[derive(Serialize)]
struct BackupWorkspaceView<'a> {
    #[serde(flatten)]
    workspace: &'a Workspace,
    privacy_mode: PrivacyMode,
    upstream_proxy: Option<UpstreamProxy>,
    lockdown: bool,
}

impl Serialize for ProfileBackup {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let workspaces = self
            .workspaces
            .iter()
            .map(|workspace| {
                let container = container_for(self, workspace);
                BackupWorkspaceView {
                    workspace,
                    privacy_mode: container.privacy_mode,
                    upstream_proxy: container.upstream_proxy,
                    lockdown: container.lockdown,
                }
            })
            .collect();
        ProfileBackupView {
            workspaces,
            tabs: &self.tabs,
            bookmarks: &self.bookmarks,
            history: &self.history,
            canvases: &self.canvases,
        }
        .serialize(serializer)
    }
}

/// Each reminted workspace's own container follows it to its fresh id.
pub(crate) fn remint_containers(
    profile: &mut ProfileBackup,
    fresh: &std::collections::HashMap<WorkspaceId, WorkspaceId>,
) {
    let moved = |id: ContainerId| {
        fresh
            .get(&WorkspaceId::from_uuid(*id.as_uuid()))
            .map_or(id, |new| ContainerId::of_workspace(*new))
    };
    for container in profile.containers.iter_mut() {
        container.id = moved(container.id);
    }
    for workspace in profile.workspaces.iter_mut() {
        workspace.container_id = moved(workspace.container_id);
    }
}

/// The container a backup gives a workspace, or its own with default
/// protection when the backup has none for it.
pub(crate) fn container_for(profile: &ProfileBackup, workspace: &Workspace) -> Container {
    profile
        .containers
        .iter()
        .find(|c| c.id == workspace.container_id)
        .cloned()
        .unwrap_or_else(|| Container {
            id: workspace.container_id,
            ..Container::own(workspace.id, &workspace.name, false, PrivacyMode::default())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspaces::container::ContainerKind;
    use crate::workspaces::workspace::AccentColor;

    fn tor_profile() -> (ProfileBackup, Workspace) {
        let ws = Workspace::new("Tor".into(), AccentColor::Mint);
        let container = Container::own(ws.id, "Tor", false, PrivacyMode::Strict)
            .with_upstream_proxy(Some(UpstreamProxy::Tor))
            .with_lockdown(true);
        let profile = ProfileBackup {
            workspaces: vec![ws.clone()],
            containers: vec![container],
            ..Default::default()
        };
        (profile, ws)
    }

    #[test]
    fn a_backup_s_workspaces_carry_their_protection_in_the_old_shape() {
        let (profile, _) = tor_profile();
        let json = serde_json::to_value(&profile).expect("json");
        let ws = &json["workspaces"][0];
        assert_eq!(ws["name"], "Tor");
        assert_eq!(ws["privacy_mode"], "strict");
        assert_eq!(ws["upstream_proxy"]["kind"], "tor");
        assert_eq!(ws["lockdown"], true);
        assert!(json.get("containers").is_none());
    }

    #[test]
    fn a_backup_from_before_containers_restores_each_route() {
        let (profile, ws) = tor_profile();
        let mut json = serde_json::to_value(&profile).expect("json");
        json["workspaces"][0]
            .as_object_mut()
            .expect("workspace")
            .remove("container_id");

        let read: ProfileBackup = serde_json::from_value(json).expect("read");
        let container = container_for(&read, &read.workspaces[0]);
        assert_eq!(
            read.workspaces[0].container_id,
            ContainerId::of_workspace(ws.id)
        );
        assert_eq!(container.id, ContainerId::of_workspace(ws.id));
        assert_eq!(container.kind, ContainerKind::Regular);
        assert_eq!(container.privacy_mode, PrivacyMode::Strict);
        assert_eq!(container.upstream_proxy, Some(UpstreamProxy::Tor));
        assert!(container.lockdown);
    }

    #[test]
    fn a_backup_marking_a_workspace_private_restores_a_saved_one() {
        let (profile, _) = tor_profile();
        let mut json = serde_json::to_value(&profile).expect("json");
        json["workspaces"][0]
            .as_object_mut()
            .expect("workspace")
            .insert("ephemeral".into(), true.into());
        let read: ProfileBackup = serde_json::from_value(json).expect("read");
        assert!(read.containers.iter().all(|c| !c.is_private()));

        let (merged, added) = crate::library::backup::merge_profile(
            crate::state::BrowserState::new_with_defaults(),
            &read,
        );
        assert_eq!(added.len(), 1);
        assert!(matches!(merged.is_private(added[0]), Ok(false)));
        assert!(merged.invariant_violations().is_empty());
    }

    #[test]
    fn a_reminted_workspace_takes_its_container_along() {
        let (mut profile, ws) = tor_profile();
        let fresh = WorkspaceId::new();
        remint_containers(&mut profile, &[(ws.id, fresh)].into_iter().collect());
        profile.workspaces[0].id = fresh;

        let container = container_for(&profile, &profile.workspaces[0]);
        assert_eq!(container.id, ContainerId::of_workspace(fresh));
        assert_eq!(container.upstream_proxy, Some(UpstreamProxy::Tor));
    }

    #[test]
    fn a_workspace_a_backup_has_no_container_for_gets_default_protection() {
        let ws = Workspace::new("Bare".into(), AccentColor::Mint);
        let profile = ProfileBackup {
            workspaces: vec![ws.clone()],
            ..Default::default()
        };
        let container = container_for(&profile, &ws);
        assert_eq!(container.id, ws.container_id);
        assert_eq!(container.privacy_mode, PrivacyMode::default());
        assert_eq!(container.upstream_proxy, None);
    }

    #[test]
    fn an_old_backup_restores_its_routes_and_holds_the_weaker_ones() {
        use crate::library::backup::BackupPayload;
        use crate::library::backup_checks::{hold_workspaces, merged};
        use crate::state::BrowserState;

        let socks = UpstreamProxy::Socks5 {
            host: "10.0.0.9".into(),
            port: 1080,
        };
        let backed = |name: &str, mode, upstream| {
            let ws = Workspace::new(name.into(), AccentColor::Mint);
            let container = Container::own(ws.id, name, false, mode).with_upstream_proxy(upstream);
            (ws, container)
        };
        let (tor, tor_in) = backed("Tor", PrivacyMode::Strict, Some(UpstreamProxy::Tor));
        let (open, open_in) = backed("Open", PrivacyMode::Permissive, Some(socks));
        let mut json = serde_json::to_value(ProfileBackup {
            workspaces: vec![tor, open],
            containers: vec![tor_in, open_in],
            ..Default::default()
        })
        .expect("json");
        for ws in json["workspaces"].as_array_mut().expect("workspaces") {
            ws.as_object_mut()
                .expect("workspace")
                .remove("container_id");
        }

        let payload = BackupPayload {
            profile: Some(serde_json::from_value(json).expect("read")),
            ..Default::default()
        };
        payload.validate().expect("valid");
        let profile = payload.cleaned().reminted().profile.expect("profile");
        let (profile, held) = hold_workspaces(profile, PrivacyMode::Balanced);
        let (state, added) = merged(BrowserState::new_with_defaults(), &profile).expect("merged");

        assert_eq!(added.len(), 2);
        assert!(state.invariant_violations().is_empty());
        let tor = state.container_of(added[0]).expect("tor");
        assert_eq!(tor.id, ContainerId::of_workspace(added[0]));
        assert_eq!(
            (tor.privacy_mode, tor.upstream_proxy.clone()),
            (PrivacyMode::Strict, Some(UpstreamProxy::Tor))
        );
        let open = state.container_of(added[1]).expect("open");
        assert_eq!(
            (open.privacy_mode, open.upstream_proxy.clone()),
            (PrivacyMode::Balanced, None)
        );
        assert_eq!(held.len(), 1, "the SOCKS route and the weaker mode wait");
    }
}
