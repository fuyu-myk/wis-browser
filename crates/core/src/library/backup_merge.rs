//! Splicing a restored profile into the live state. Each backup container
//! joins a saved container of the same name here or is made afresh, and
//! workspaces from the backup's Global join Global. Any change to a
//! container here, or one that weakens a new one, awaits user confirmation.

use std::collections::{HashMap, HashSet};

use crate::ids::{ContainerId, WorkspaceId};
use crate::library::backup::ProfileBackup;
use crate::library::backup_checks::{hold_joined, hold_new, HeldContainer};
use crate::library::backup_containers::container_for;
use crate::privacy::policy::PrivacyMode;
use crate::state::{free_name, BrowserState};
use crate::workspaces::container::{
    clean_container_name, Container, ContainerKind, GLOBAL_CONTAINER_ID,
};
use crate::workspaces::workspace::Workspace;

/// A profile spliced into the state.
#[derive(Debug)]
pub struct Merged {
    pub state: BrowserState,
    pub added: Vec<WorkspaceId>,
    /// How many containers were made.
    pub made: usize,
    /// Container changes awaiting user confirmation.
    pub held: Vec<HeldContainer>,
    /// Whether workspaces from the backup's Global joined a Global here
    /// with another route, protection or Lockdown Mode.
    pub global_differs: bool,
}

/// Splice a (already re-minted) profile's containers, workspaces + tabs into
/// `state`, **skipping any workspace whose name a saved one has**. Every
/// container the backup listed lands; an older backup's only with the
/// workspaces added.
#[must_use]
pub fn merge_profile(mut state: BrowserState, profile: &ProfileBackup) -> Merged {
    let existing: HashSet<String> = state
        .workspaces
        .iter()
        .filter(|w| matches!(state.is_private(w.id), Ok(false)))
        .map(|w| w.name.clone())
        .collect();
    let mut landing = Landing::new(&state);
    if !profile.containers_unlisted {
        for backed in &profile.containers {
            landing.land(&mut state, backed);
        }
    }

    let mut added = Vec::new();
    for ws in profile
        .workspaces
        .iter()
        .filter(|w| !existing.contains(&w.name))
    {
        let container_id = match landing.landed.get(&ws.container_id) {
            Some(id) => *id,
            None => landing.land(&mut state, &container_for(profile, ws)),
        };
        state.workspaces.push(Workspace {
            container_id,
            ..ws.clone()
        });
        for tab in profile.tabs.iter().filter(|t| t.workspace_id == ws.id) {
            state.tabs.push(tab.touched());
        }
        added.push(ws.id);
    }

    let global_differs = joined_other_global(&state, profile, &added);
    Merged {
        made: state.containers.len() - landing.here,
        state,
        added,
        held: landing.held,
        global_differs,
    }
}

/// Whether an `added` workspace came from a backed Global with different
/// settings.
fn joined_other_global(
    state: &BrowserState,
    profile: &ProfileBackup,
    added: &[WorkspaceId],
) -> bool {
    let joined = profile
        .workspaces
        .iter()
        .any(|w| w.container_id == GLOBAL_CONTAINER_ID && added.contains(&w.id));
    let backed = profile
        .containers
        .iter()
        .find(|c| c.id == GLOBAL_CONTAINER_ID);
    joined
        && backed.is_some_and(|backed| {
            state
                .container(GLOBAL_CONTAINER_ID)
                .is_ok_and(|here| hold_joined(here, backed).is_some())
        })
}

/// Where each backup container lands here.
struct Landing {
    /// The containers here before the restore.
    here: usize,
    default_mode: PrivacyMode,
    names: HashSet<String>,
    landed: HashMap<ContainerId, ContainerId>,
    claimed: HashSet<ContainerId>,
    held: Vec<HeldContainer>,
}

impl Landing {
    fn new(state: &BrowserState) -> Self {
        Self {
            here: state.containers.len(),
            default_mode: state.settings.default_privacy_mode,
            names: state
                .containers
                .iter()
                .map(|c| clean_container_name(&c.name).unwrap_or_else(|| c.name.clone()))
                .collect(),
            landed: HashMap::from([(GLOBAL_CONTAINER_ID, GLOBAL_CONTAINER_ID)]),
            claimed: HashSet::new(),
            held: Vec::new(),
        }
    }

    /// Global for Global, else the saved namesake `backed` joins or the
    /// container made for it.
    fn land(&mut self, state: &mut BrowserState, backed: &Container) -> ContainerId {
        if let Some(id) = self.landed.get(&backed.id) {
            return *id;
        }
        let id = match namesake(&state.containers[..self.here], backed, &self.claimed) {
            Some(joining) => {
                self.claimed.insert(joining.id);
                self.held.extend(hold_joined(joining, backed));
                joining.id
            }
            None => {
                let name = free_name(&backed.name, |candidate| self.names.contains(candidate));
                self.names.insert(name.clone());
                let fresh = Container {
                    id: backed.id,
                    name,
                    kind: ContainerKind::Regular,
                    privacy_mode: backed.privacy_mode,
                    upstream_proxy: backed.upstream_proxy.clone(),
                    lockdown: backed.lockdown,
                };
                let (made, holding) = hold_new(fresh, self.default_mode);
                self.held.extend(holding);
                state.containers.push(made);
                backed.id
            }
        };
        self.landed.insert(backed.id, id);
        id
    }
}

/// A saved container in `here` of `backed`'s name that no other backed
/// container took.
fn namesake<'a>(
    here: &'a [Container],
    backed: &Container,
    claimed: &HashSet<ContainerId>,
) -> Option<&'a Container> {
    here.iter().find(|c| {
        c.kind == ContainerKind::Regular
            && clean_container_name(&c.name).as_deref() == Some(backed.name.as_str())
            && !claimed.contains(&c.id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::privacy::policy::PrivacyMode;
    use crate::workspaces::proxy::UpstreamProxy;
    use crate::workspaces::workspace::AccentColor;

    fn container(name: &str) -> Container {
        Container {
            id: ContainerId::new(),
            name: name.into(),
            kind: ContainerKind::Regular,
            privacy_mode: PrivacyMode::Balanced,
            upstream_proxy: None,
            lockdown: false,
        }
    }

    fn linked(name: &str, container: &Container) -> Workspace {
        Workspace {
            container_id: container.id,
            ..Workspace::new(name.into(), AccentColor::Mint)
        }
    }

    fn backup(workspaces: Vec<Workspace>, containers: Vec<Container>) -> ProfileBackup {
        ProfileBackup {
            workspaces,
            containers,
            ..Default::default()
        }
    }

    fn older(workspaces: Vec<Workspace>, containers: Vec<Container>) -> ProfileBackup {
        ProfileBackup {
            containers_unlisted: true,
            ..backup(workspaces, containers)
        }
    }

    fn socks() -> UpstreamProxy {
        UpstreamProxy::Socks5 {
            host: "10.0.0.9".into(),
            port: 1080,
        }
    }

    fn container_of(merged: &Merged, i: usize) -> &Container {
        merged.state.container_of(merged.added[i]).expect("linked")
    }

    #[test]
    fn workspaces_from_the_backup_s_global_join_global_without_asking() {
        let live = BrowserState::new_with_defaults();
        let global = Container::global()
            .with_privacy_mode(PrivacyMode::Strict)
            .with_upstream_proxy(Some(UpstreamProxy::Tor))
            .with_lockdown(true);
        let merged = merge_profile(
            live.clone(),
            &backup(
                vec![linked("News", &global), linked("Mail", &global)],
                vec![global],
            ),
        );

        assert_eq!(merged.added.len(), 2);
        assert_eq!(container_of(&merged, 0).id, GLOBAL_CONTAINER_ID);
        assert_eq!(container_of(&merged, 1).id, GLOBAL_CONTAINER_ID);
        assert_eq!(merged.state.containers, live.containers);
        assert!(merged.held.is_empty(), "Global travels with the settings");
        assert!(merged.state.invariant_violations().is_empty());
    }

    #[test]
    fn workspaces_joining_a_global_unlike_the_backup_s_say_so() {
        let live = BrowserState::new_with_defaults();
        let taken = live.workspaces[0].name.clone();
        let same = Container::global();
        let other = Container::global().with_privacy_mode(PrivacyMode::Strict);
        let work = container("Work");
        let differs = |workspaces, containers| {
            merge_profile(live.clone(), &backup(workspaces, containers)).global_differs
        };

        assert!(differs(vec![linked("News", &other)], vec![other.clone()]));
        assert!(!differs(vec![linked("News", &same)], vec![same]));
        assert!(
            !differs(vec![linked(&taken, &other)], vec![other.clone()]),
            "no workspace joined it"
        );
        assert!(
            !differs(vec![linked("Mail", &work)], vec![other, work]),
            "none was in Global"
        );
        let locked = Container::global().with_lockdown(true);
        assert!(differs(vec![linked("Docs", &locked)], vec![locked]));
    }

    #[test]
    fn an_open_private_workspace_s_name_skips_no_saved_one() {
        let (live, _) = BrowserState::new_with_defaults()
            .with_new_private_workspace("Secret".into(), AccentColor::Mint);
        let taken = live.workspaces[0].name.clone();
        let global = Container::global();
        let merged = merge_profile(
            live,
            &backup(
                vec![linked("Secret", &global), linked(&taken, &global)],
                vec![global],
            ),
        );

        assert_eq!(merged.added.len(), 1, "only a saved workspace's name skips");
        let added = merged.state.workspace(merged.added[0]).expect("added");
        assert_eq!(added.name, "Secret");
        assert_eq!(added.container_id, GLOBAL_CONTAINER_ID);
        assert!(merged.state.invariant_violations().is_empty());
    }

    #[test]
    fn a_saved_container_named_with_hidden_characters_is_still_the_namesake() {
        let mut live = BrowserState::new_with_defaults();
        let hidden = Container {
            name: "Wo\u{200b}rk\u{202e}".into(),
            ..container("Work")
        };
        live.containers.push(hidden.clone());
        let (backed, another) = (container("Work"), container("Work"));
        let merged = merge_profile(
            live,
            &backup(
                vec![linked("News", &backed), linked("Mail", &another)],
                vec![backed, another],
            ),
        );
        assert_eq!(merged.made, 1);
        assert_eq!(container_of(&merged, 0).id, hidden.id);
        assert_eq!(container_of(&merged, 1).name, "Work 2", "never a lookalike");
    }

    #[test]
    fn a_backup_s_way_back_to_less_protection_waits_too() {
        let (live, work) = BrowserState::new_with_defaults().with_new_container("Work");
        let live = live
            .with_container_upstream_proxy(work.id, Some(UpstreamProxy::Tor))
            .expect("tor")
            .with_container_lockdown(work.id, true)
            .expect("lockdown");
        let backed = container("Work");
        let merged = merge_profile(live, &backup(vec![linked("News", &backed)], vec![backed]));
        assert_eq!(
            merged.held,
            [HeldContainer {
                id: work.id,
                name: "Work".into(),
                upstream: Some(None),
                privacy_mode: None,
                lockdown: Some(false),
            }]
        );
    }

    #[test]
    fn a_namesake_like_this_one_holds_nothing() {
        let (live, work) = BrowserState::new_with_defaults().with_new_container("Work");
        let backed = Container {
            id: ContainerId::new(),
            ..work
        };
        let merged = merge_profile(live, &backup(vec![linked("News", &backed)], vec![backed]));
        assert_eq!(merged.added.len(), 1);
        assert_eq!(merged.made, 0);
        assert!(merged.held.is_empty());
    }

    #[test]
    fn a_saved_container_no_workspace_uses_comes_back() {
        let live = BrowserState::new_with_defaults();
        let onion = container("Onion").with_upstream_proxy(Some(UpstreamProxy::Tor));
        let shop = container("Shop").with_upstream_proxy(Some(socks()));
        let merged = merge_profile(
            live.clone(),
            &backup(Vec::new(), vec![onion.clone(), shop.clone()]),
        );

        assert!(merged.added.is_empty());
        assert_eq!(merged.made, 2);
        assert_eq!(merged.state.containers.len(), live.containers.len() + 2);
        let here = |id| merged.state.container(id).expect("made");
        assert_eq!(here(onion.id), &onion);
        assert_eq!(here(shop.id).upstream_proxy, None);
        assert_eq!(merged.held.len(), 1);
        assert_eq!(merged.held[0].upstream, Some(Some(socks())));
        assert!(merged.state.invariant_violations().is_empty());
    }

    #[test]
    fn a_namesake_is_joined_even_when_its_workspaces_are_skipped() {
        let (live, work) = BrowserState::new_with_defaults().with_new_container("Work");
        let taken = live.workspaces[0].name.clone();
        let backed = container("Work").with_privacy_mode(PrivacyMode::Strict);
        let merged = merge_profile(
            live.clone(),
            &backup(vec![linked(&taken, &backed)], vec![backed]),
        );

        assert!(merged.added.is_empty());
        assert_eq!(merged.made, 0);
        assert_eq!(merged.state.containers, live.containers);
        assert_eq!(merged.held.len(), 1);
        assert_eq!(merged.held[0].id, work.id);
        assert_eq!(merged.held[0].privacy_mode, Some(PrivacyMode::Strict));
    }

    #[test]
    fn a_saved_container_of_the_same_name_is_joined_once() {
        let (live, work) = BrowserState::new_with_defaults().with_new_container("Work");
        let backed = container("Work").with_privacy_mode(PrivacyMode::Strict);
        let merged = merge_profile(
            live.clone(),
            &backup(
                vec![linked("Mail", &backed), linked("Docs", &backed)],
                vec![backed],
            ),
        );

        assert_eq!(container_of(&merged, 0).id, work.id);
        assert_eq!(container_of(&merged, 1).id, work.id);
        assert_eq!(merged.state.containers.len(), live.containers.len());
        assert_eq!(merged.held.len(), 1);
        assert_eq!(merged.held[0].id, work.id);
        assert_eq!(merged.held[0].privacy_mode, Some(PrivacyMode::Strict));
    }

    #[test]
    fn a_private_or_global_namesake_is_never_joined() {
        let live = BrowserState::new_with_defaults();
        let (live, _) = live.with_new_private_workspace("Secret".into(), AccentColor::Mint);
        let secret_here = live
            .containers
            .iter()
            .find(|c| c.is_private())
            .expect("private")
            .name
            .clone();
        let secret = container(&secret_here);
        let global = container("Global");
        let merged = merge_profile(
            live,
            &backup(
                vec![linked("Hidden", &secret), linked("Everyday", &global)],
                vec![secret, global],
            ),
        );

        assert_eq!(merged.added.len(), 2);
        assert_eq!(container_of(&merged, 0).name, format!("{secret_here} 2"));
        assert_eq!(container_of(&merged, 0).kind, ContainerKind::Regular);
        assert_eq!(container_of(&merged, 1).name, "Global 2");
        assert_ne!(container_of(&merged, 1).id, GLOBAL_CONTAINER_ID);
        assert!(merged.held.is_empty());
        assert!(merged.state.invariant_violations().is_empty());
    }

    #[test]
    fn a_new_container_holds_its_socks_route_and_weaker_protection() {
        let live = BrowserState::new_with_defaults();
        let default_mode = live.settings.default_privacy_mode;
        let proxied = container("Proxied")
            .with_privacy_mode(PrivacyMode::Permissive)
            .with_upstream_proxy(Some(socks()))
            .with_lockdown(true);
        let tor = container("Tor")
            .with_privacy_mode(PrivacyMode::Strict)
            .with_upstream_proxy(Some(UpstreamProxy::Tor));
        let merged = merge_profile(
            live,
            &backup(
                vec![linked("Shop", &proxied), linked("Onion", &tor)],
                vec![proxied.clone(), tor.clone()],
            ),
        );

        let made = container_of(&merged, 0);
        assert_eq!(made.id, proxied.id);
        assert_eq!(made.upstream_proxy, None);
        assert_eq!(made.privacy_mode, default_mode);
        assert!(made.lockdown);
        assert_eq!(container_of(&merged, 1), &tor);
        assert_eq!(
            merged.held,
            [HeldContainer {
                id: proxied.id,
                name: "Proxied".into(),
                upstream: Some(Some(socks())),
                privacy_mode: Some(PrivacyMode::Permissive),
                lockdown: None,
            }]
        );
    }

    #[test]
    fn workspaces_of_one_backed_container_share_the_one_made() {
        let live = BrowserState::new_with_defaults();
        let backed = container("Research");
        let merged = merge_profile(
            live.clone(),
            &backup(
                vec![linked("Papers", &backed), linked("Notes", &backed)],
                vec![backed.clone()],
            ),
        );
        assert_eq!(container_of(&merged, 0).id, backed.id);
        assert_eq!(container_of(&merged, 1).id, backed.id);
        assert_eq!(merged.state.containers.len(), live.containers.len() + 1);
    }

    #[test]
    fn two_backed_containers_of_one_name_stay_apart() {
        let live = BrowserState::new_with_defaults();
        let (first, second) = (container("Work"), container("Work"));
        let merged = merge_profile(
            live,
            &backup(
                vec![linked("Mail", &first), linked("Docs", &second)],
                vec![first, second],
            ),
        );
        assert_eq!(container_of(&merged, 0).name, "Work");
        assert_eq!(container_of(&merged, 1).name, "Work 2");
    }

    #[test]
    fn a_container_here_stands_for_one_backed_container_only() {
        let (live, work) = BrowserState::new_with_defaults().with_new_container("Work");
        let direct = container("Work");
        let tor = container("Work").with_upstream_proxy(Some(UpstreamProxy::Tor));
        let merged = merge_profile(
            live,
            &backup(
                vec![linked("Mail", &direct), linked("Onion", &tor)],
                vec![direct, tor.clone()],
            ),
        );

        assert_eq!(container_of(&merged, 0).id, work.id);
        let onion = container_of(&merged, 1);
        assert_eq!(onion.id, tor.id);
        assert_eq!(onion.name, "Work 2");
        assert_eq!(onion.upstream_proxy, Some(UpstreamProxy::Tor));
        assert!(merged.held.is_empty());
    }

    #[test]
    fn the_backup_s_list_order_decides_which_namesake_joins() {
        let (live, work) = BrowserState::new_with_defaults().with_new_container("Work");
        let tor = container("Work").with_upstream_proxy(Some(UpstreamProxy::Tor));
        let direct = container("Work");
        let merged = merge_profile(
            live,
            &backup(
                vec![linked("Mail", &direct), linked("Onion", &tor)],
                vec![tor, direct.clone()],
            ),
        );

        assert_eq!(container_of(&merged, 1).id, work.id);
        assert_eq!(merged.held.len(), 1);
        assert_eq!(merged.held[0].upstream, Some(Some(UpstreamProxy::Tor)));
        assert_eq!(container_of(&merged, 0).id, direct.id);
        assert_eq!(container_of(&merged, 0).name, "Work 2");
    }

    #[test]
    fn only_global_is_joined_by_its_id() {
        let (live, work) = BrowserState::new_with_defaults().with_new_container("Work");
        let borrowed = Container {
            name: "Elsewhere".into(),
            ..work
        };
        let damaged = |profile: ProfileBackup| {
            matches!(crate::library::backup_checks::merged(live.clone(), &profile),
                Err(crate::WisError::InvalidInput { message }) if message.contains("damaged"))
        };
        assert!(damaged(backup(
            vec![linked("Mail", &borrowed)],
            vec![borrowed.clone()]
        )));
        assert!(damaged(backup(Vec::new(), vec![borrowed])));
    }

    #[test]
    fn an_older_backup_makes_containers_only_for_the_workspaces_it_adds() {
        let live = BrowserState::new_with_defaults();
        let taken = live.workspaces[0].name.clone();
        let unused = container("Unused").with_upstream_proxy(Some(socks()));
        let notes = container("Notes");
        let merged = merge_profile(
            live.clone(),
            &older(
                vec![linked(&taken, &unused), linked("Notes", &notes)],
                vec![unused.clone(), notes.clone()],
            ),
        );
        assert_eq!(merged.added.len(), 1);
        assert_eq!(merged.made, 1);
        assert_eq!(container_of(&merged, 0).id, notes.id);
        assert!(merged.state.container(unused.id).is_err());
        assert!(merged.held.is_empty());
    }
}
