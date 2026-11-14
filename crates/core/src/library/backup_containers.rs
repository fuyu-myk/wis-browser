//! A backup's containers. Each workspace also carries its container's
//! protection inline, with the shape backups had before containers.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize, Serializer};

use crate::ids::{ContainerId, WorkspaceId};
use crate::library::backup::{
    BackupPayload, ProfileBackup, WorkspaceBookmarks, WorkspaceCanvases, WorkspaceHistory,
};
use crate::privacy::policy::PrivacyMode;
use crate::tabs::tab::Tab;
use crate::workspaces::container::{Container, ContainerKind, GLOBAL_CONTAINER_ID};
use crate::workspaces::proxy::UpstreamProxy;
use crate::workspaces::workspace::Workspace;

#[derive(Deserialize)]
pub(crate) struct ProfileBackupShape {
    #[serde(default)]
    workspaces: Vec<BackupWorkspace>,
    /// Absent from backups made before they carried containers.
    #[serde(default)]
    containers: Option<Vec<BackupContainer>>,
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

/// A container as a backup holds it. Its kind follows from its id: Global's
/// is fixed, and a restore makes every other one saved.
#[derive(Deserialize)]
struct BackupContainer {
    id: ContainerId,
    #[serde(default)]
    name: String,
    #[serde(default)]
    privacy_mode: PrivacyMode,
    #[serde(default)]
    upstream_proxy: Option<UpstreamProxy>,
    #[serde(default)]
    lockdown: bool,
}

impl From<BackupContainer> for Container {
    fn from(backed: BackupContainer) -> Self {
        let kind = if backed.id == GLOBAL_CONTAINER_ID {
            ContainerKind::Global
        } else {
            ContainerKind::Regular
        };
        Self {
            id: backed.id,
            name: backed.name,
            kind,
            privacy_mode: backed.privacy_mode,
            upstream_proxy: backed.upstream_proxy,
            lockdown: backed.lockdown,
        }
    }
}

/// Global's route and protection as a backup holds them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlobalBackup {
    #[serde(default)]
    pub privacy_mode: PrivacyMode,
    #[serde(default)]
    pub upstream_proxy: Option<UpstreamProxy>,
    #[serde(default)]
    pub lockdown: bool,
}

impl From<&Container> for GlobalBackup {
    fn from(global: &Container) -> Self {
        Self {
            privacy_mode: global.privacy_mode,
            upstream_proxy: global.upstream_proxy.clone(),
            lockdown: global.lockdown,
        }
    }
}

impl From<GlobalBackup> for Container {
    fn from(backed: GlobalBackup) -> Self {
        Self {
            privacy_mode: backed.privacy_mode,
            upstream_proxy: backed.upstream_proxy,
            lockdown: backed.lockdown,
            ..Container::global()
        }
    }
}

impl From<ProfileBackupShape> for ProfileBackup {
    fn from(shape: ProfileBackupShape) -> Self {
        let containers_unlisted = shape.containers.is_none();
        let mut containers: Vec<Container> = shape
            .containers
            .unwrap_or_default()
            .into_iter()
            .map(Container::from)
            .collect();
        let carried: HashSet<ContainerId> = containers.iter().map(|c| c.id).collect();
        let mut workspaces = Vec::with_capacity(shape.workspaces.len());
        for backed in shape.workspaces {
            if carried.contains(&backed.workspace.container_id) {
                workspaces.push(backed.workspace);
                continue;
            }
            let workspace = Workspace {
                container_id: ContainerId::of_workspace(backed.workspace.id),
                ..backed.workspace
            };
            containers.push(
                Container::own(workspace.id, &workspace.name, false, backed.privacy_mode)
                    .with_upstream_proxy(backed.upstream_proxy)
                    .with_lockdown(backed.lockdown),
            );
            workspaces.push(workspace);
        }
        Self {
            workspaces,
            containers,
            containers_unlisted,
            tabs: shape.tabs,
            bookmarks: shape.bookmarks,
            history: shape.history,
            canvases: shape.canvases,
        }
    }
}

impl BackupPayload {
    /// The backup with Lockdown Mode off throughout, for a platform without it.
    #[must_use]
    pub fn without_lockdown(mut self) -> Self {
        if let Some(global) = self.global.as_mut() {
            global.lockdown = false;
        }
        for container in self
            .profile
            .iter_mut()
            .flat_map(|p| p.containers.iter_mut())
        {
            container.lockdown = false;
        }
        self
    }
}

/// The same shape, borrowed.
#[derive(Serialize)]
struct ProfileBackupView<'a> {
    workspaces: Vec<BackupWorkspaceView<'a>>,
    containers: &'a [Container],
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
            containers: &self.containers,
            tabs: &self.tabs,
            bookmarks: &self.bookmarks,
            history: &self.history,
            canvases: &self.canvases,
        }
        .serialize(serializer)
    }
}

/// Every container but Global takes a fresh id, a reminted workspace's own
/// container following it to its fresh id.
pub(crate) fn remint_containers(
    profile: &mut ProfileBackup,
    fresh: &HashMap<WorkspaceId, WorkspaceId>,
) {
    let own = |id: ContainerId| {
        fresh
            .get(&WorkspaceId::from_uuid(*id.as_uuid()))
            .map(|new| ContainerId::of_workspace(*new))
    };
    let reminted: HashMap<ContainerId, ContainerId> = profile
        .containers
        .iter()
        .filter(|c| c.id != GLOBAL_CONTAINER_ID)
        .map(|c| (c.id, own(c.id).unwrap_or_else(ContainerId::new)))
        .collect();
    let moved = |id: ContainerId| reminted.get(&id).copied().or_else(|| own(id)).unwrap_or(id);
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

    /// Two workspaces sharing "Work", one in Global.
    fn shared_profile() -> ProfileBackup {
        let work = Container {
            id: ContainerId::new(),
            name: "Work".into(),
            kind: ContainerKind::Regular,
            privacy_mode: PrivacyMode::Strict,
            upstream_proxy: Some(UpstreamProxy::Tor),
            lockdown: true,
        };
        let global = Container::global().with_privacy_mode(PrivacyMode::Permissive);
        let linked = |name: &str, container: ContainerId| Workspace {
            container_id: container,
            ..Workspace::new(name.into(), AccentColor::Mint)
        };
        ProfileBackup {
            workspaces: vec![
                linked("Mail", work.id),
                linked("Docs", work.id),
                linked("News", global.id),
            ],
            containers: vec![work, global],
            ..Default::default()
        }
    }

    fn without_containers(profile: &ProfileBackup) -> serde_json::Value {
        let mut json = serde_json::to_value(profile).expect("json");
        json.as_object_mut().expect("profile").remove("containers");
        json
    }

    #[test]
    fn a_backup_carries_its_containers_and_each_workspace_s_protection_inline() {
        let profile = shared_profile();
        let json = serde_json::to_value(&profile).expect("json");

        let containers = json["containers"].as_array().expect("containers");
        assert_eq!(containers.len(), 2);
        assert_eq!(containers[0]["name"], "Work");
        assert_eq!(containers[0]["upstream_proxy"]["kind"], "tor");
        let id = |id: ContainerId| serde_json::to_value(id).expect("id");
        assert_eq!(containers[1]["id"], id(GLOBAL_CONTAINER_ID));

        let mail = &json["workspaces"][0];
        assert_eq!(mail["container_id"], id(profile.containers[0].id));
        assert_eq!(mail["privacy_mode"], "strict");
        assert_eq!(mail["upstream_proxy"]["kind"], "tor");
        assert_eq!(mail["lockdown"], true);
        assert_eq!(json["workspaces"][2]["privacy_mode"], "permissive");
    }

    #[test]
    fn workspaces_sharing_a_backed_container_read_back_sharing_it() {
        let profile = shared_profile();
        let json = serde_json::to_value(&profile).expect("json");
        let read: ProfileBackup = serde_json::from_value(json).expect("read");

        assert_eq!(read.containers, profile.containers);
        let linked: Vec<ContainerId> = read.workspaces.iter().map(|w| w.container_id).collect();
        assert_eq!(
            linked,
            [
                profile.containers[0].id,
                profile.containers[0].id,
                GLOBAL_CONTAINER_ID
            ]
        );
    }

    #[test]
    fn a_backed_container_s_kind_follows_its_id() {
        let mut json = serde_json::to_value(shared_profile()).expect("json");
        json["containers"][0]["kind"] = "private".into();
        json["containers"][1]["kind"] = "regular".into();
        let read: ProfileBackup = serde_json::from_value(json).expect("read");
        assert_eq!(read.containers[0].kind, ContainerKind::Regular);
        assert_eq!(read.containers[1].kind, ContainerKind::Global);

        let mut json = serde_json::to_value(shared_profile()).expect("json");
        json["containers"][0]["kind"] = "global".into();
        let read: ProfileBackup = serde_json::from_value(json).expect("read");
        assert_eq!(read.containers[0].kind, ContainerKind::Regular);
    }

    #[test]
    fn a_backup_says_whether_it_listed_its_containers() {
        let read = |json| serde_json::from_value::<ProfileBackup>(json).expect("read");
        let listed = serde_json::to_value(ProfileBackup::default()).expect("json");
        assert!(!read(listed).containers_unlisted);
        assert!(read(without_containers(&shared_profile())).containers_unlisted);
    }

    #[test]
    fn global_travels_as_its_route_and_protection() {
        let global = Container::global()
            .with_privacy_mode(PrivacyMode::Strict)
            .with_upstream_proxy(Some(UpstreamProxy::Tor))
            .with_lockdown(true);
        let json = serde_json::to_value(GlobalBackup::from(&global)).expect("json");
        assert_eq!(
            json,
            serde_json::json!({
                "privacy_mode": "strict",
                "upstream_proxy": { "kind": "tor" },
                "lockdown": true,
            })
        );

        let read =
            |json| Container::from(serde_json::from_value::<GlobalBackup>(json).expect("read"));
        assert_eq!(read(json), global);
        assert_eq!(read(serde_json::json!({})), Container::global());
    }

    #[test]
    fn global_travels_beside_the_settings_and_older_backups_read_without_it() {
        use crate::settings::user_settings::UserSettings;
        use crate::WisError;

        let tor = Container::global().with_upstream_proxy(Some(UpstreamProxy::Tor));
        let payload = BackupPayload {
            settings: Some(UserSettings::default()),
            global: Some(GlobalBackup::from(&tor)),
            ..Default::default()
        };
        let read: BackupPayload =
            serde_json::from_slice(&serde_json::to_vec(&payload).expect("json")).expect("read");
        assert_eq!(read.global, payload.global);

        let older: BackupPayload = serde_json::from_str(r#"{"settings":null}"#).expect("older");
        assert_eq!(older.global, None);

        let unreachable = Container::global().with_upstream_proxy(Some(UpstreamProxy::Socks5 {
            host: "10.0.0.9".into(),
            port: 0,
        }));
        let refused = BackupPayload {
            global: Some(GlobalBackup::from(&unreachable)),
            ..Default::default()
        };
        assert!(matches!(
            refused.validate(),
            Err(WisError::InvalidInput { message }) if message.contains("port")
        ));
    }

    #[test]
    fn a_backup_without_lockdown_turns_it_on_nowhere_and_keeps_the_rest() {
        let locked = Container::global()
            .with_privacy_mode(PrivacyMode::Strict)
            .with_lockdown(true);
        let shared = shared_profile();
        let payload = BackupPayload {
            global: Some(GlobalBackup::from(&locked)),
            profile: Some(shared.clone()),
            ..Default::default()
        }
        .without_lockdown();

        let unlocked = locked.with_lockdown(false);
        assert_eq!(payload.global, Some(GlobalBackup::from(&unlocked)));
        let profile = payload.profile.expect("profile");
        let expected: Vec<Container> = shared
            .containers
            .iter()
            .map(|c| c.with_lockdown(false))
            .collect();
        assert_eq!(profile.containers, expected);
    }

    #[test]
    fn a_workspace_whose_container_the_backup_lacks_keeps_its_inline_protection() {
        let profile = shared_profile();
        let mut json = serde_json::to_value(&profile).expect("json");
        json["containers"]
            .as_array_mut()
            .expect("containers")
            .remove(0);
        let read: ProfileBackup = serde_json::from_value(json).expect("read");

        let mail = &read.workspaces[0];
        assert_eq!(mail.container_id, ContainerId::of_workspace(mail.id));
        let own = container_for(&read, mail);
        assert_eq!(own.name, "Mail");
        assert_eq!(own.upstream_proxy, Some(UpstreamProxy::Tor));
        assert_eq!(read.workspaces[2].container_id, GLOBAL_CONTAINER_ID);
    }

    #[test]
    fn a_backup_from_before_containers_restores_each_route() {
        let (profile, ws) = tor_profile();
        let mut json = without_containers(&profile);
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
    fn a_backup_listing_no_containers_gives_each_workspace_its_own() {
        let json = without_containers(&shared_profile());
        let read: ProfileBackup = serde_json::from_value(json).expect("read");
        assert_eq!(read.containers.len(), 3);
        for ws in &read.workspaces {
            assert_eq!(ws.container_id, ContainerId::of_workspace(ws.id));
        }
        assert_eq!(
            container_for(&read, &read.workspaces[2]).privacy_mode,
            PrivacyMode::Permissive
        );
    }

    #[test]
    fn a_backup_marking_a_workspace_private_restores_a_saved_one() {
        let (profile, _) = tor_profile();
        let mut json = without_containers(&profile);
        json["workspaces"][0]
            .as_object_mut()
            .expect("workspace")
            .insert("ephemeral".into(), true.into());
        let read: ProfileBackup = serde_json::from_value(json).expect("read");
        assert!(read.containers.iter().all(|c| !c.is_private()));

        let merged = crate::library::backup_merge::merge_profile(
            crate::state::BrowserState::new_with_defaults(),
            &read,
        );
        assert_eq!(merged.added.len(), 1);
        assert!(matches!(
            merged.state.is_private(merged.added[0]),
            Ok(false)
        ));
        assert!(merged.state.invariant_violations().is_empty());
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
    fn a_shared_container_takes_one_fresh_id_and_global_keeps_its_own() {
        let mut profile = shared_profile();
        let work = profile.containers[0].id;
        let fresh = profile
            .workspaces
            .iter()
            .map(|w| (w.id, WorkspaceId::new()))
            .collect();
        remint_containers(&mut profile, &fresh);

        let moved = profile.containers[0].id;
        assert_ne!(moved, work);
        assert_eq!(profile.workspaces[0].container_id, moved);
        assert_eq!(profile.workspaces[1].container_id, moved);
        assert_eq!(profile.containers[1].id, GLOBAL_CONTAINER_ID);
        assert_eq!(profile.workspaces[2].container_id, GLOBAL_CONTAINER_ID);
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
        use crate::library::backup_checks::merged;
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
        let mut json = without_containers(&ProfileBackup {
            workspaces: vec![tor, open],
            containers: vec![tor_in, open_in],
            ..Default::default()
        });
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
        let merged = merged(BrowserState::new_with_defaults(), &profile).expect("merged");
        let (state, added) = (&merged.state, &merged.added);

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
        assert_eq!(
            merged.held.len(),
            1,
            "the SOCKS route and the weaker mode wait"
        );
    }
}
