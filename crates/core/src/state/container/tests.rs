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

    let (state, private) = state.with_new_private_workspace("Private".into(), AccentColor::Mint);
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
    let (state, opened) = state.with_new_workspace_from("Link".into(), AccentColor::Sun, work.id);
    assert_eq!(opened.container_id, own.id);

    let home = state.workspaces[0].id;
    let (state, from_global) = state.with_new_workspace_from("Link".into(), AccentColor::Sun, home);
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
fn removing_a_workspace_keeps_its_saved_container_and_drops_a_private_one() {
    let (state, work) =
        BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
    let (state, own) = state.with_new_container_for(work.id).expect("own");
    let state = state.with_workspace_removed(work.id).expect("removed");
    assert_eq!(state.container(own.id).expect("kept").name, "Work");
    assert!(state.invariant_violations().is_empty());

    let (state, secret) = state.with_new_private_workspace("Secret".into(), AccentColor::Ink);
    let private = state.container_of(secret.id).expect("private").id;
    let state = state.with_workspace_removed(secret.id).expect("removed");
    assert!(matches!(
        state.container(private),
        Err(WisError::ContainerNotFound { .. })
    ));
    assert_eq!(
        kinds(&state),
        [ContainerKind::Global, ContainerKind::Regular]
    );
}

#[test]
fn removing_a_workspace_in_global_keeps_global() {
    let (state, home) =
        BrowserState::new_with_defaults().with_new_workspace("Home".into(), AccentColor::Mint);
    let state = state.with_workspace_removed(home.id).expect("removed");
    assert_eq!(kinds(&state), [ContainerKind::Global]);
}

#[test]
fn a_workspace_s_own_container_is_the_saved_one_nothing_else_uses() {
    let (state, work) =
        BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
    assert_eq!(state.container_only_for(work.id), None, "Global");

    let (state, own) = state.with_new_container_for(work.id).expect("own");
    assert_eq!(state.container_only_for(work.id), Some(own.id));

    let first = state.workspaces[0].id;
    let shared = state
        .with_workspace_container(first, own.id)
        .expect("shared");
    assert_eq!(shared.container_only_for(work.id), None);

    let (state, secret) = state.with_new_private_workspace("Secret".into(), AccentColor::Ink);
    assert_eq!(state.container_only_for(secret.id), None, "private");
    assert_eq!(state.container_only_for(WorkspaceId::new()), None);
}

#[test]
fn only_a_saved_container_no_workspace_uses_is_unused() {
    let (state, work) =
        BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
    let (state, own) = state.with_new_container_for(work.id).expect("own");
    assert!(!state.is_unused_saved(own.id), "Work uses it");

    let state = state.with_workspace_removed(work.id).expect("removed");
    assert!(state.is_unused_saved(own.id));
    let state = state
        .with_workspace_container(state.workspaces[0].id, own.id)
        .expect("linked");
    assert!(!state.is_unused_saved(own.id));

    let fresh = BrowserState::new_with_defaults();
    let first = fresh.workspaces[0].id;
    let (lonely, _) = fresh.with_new_container_for(first).expect("own");
    assert!(lonely.workspaces_in(GLOBAL_CONTAINER_ID).next().is_none());
    assert!(!lonely.is_unused_saved(GLOBAL_CONTAINER_ID), "never Global");
    assert!(
        !state.is_unused_saved(ContainerId::new()),
        "not a container here"
    );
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

#[test]
fn without_lockdown_no_container_has_it_and_the_rest_stays() {
    let (state, work) = BrowserState::new_with_defaults().with_new_container("Work");
    let locked = state
        .with_container_lockdown(work.id, true)
        .and_then(|s| s.with_container_lockdown(GLOBAL_CONTAINER_ID, true))
        .and_then(|s| s.with_container_privacy_mode(work.id, PrivacyMode::Strict))
        .expect("locked");

    let unlocked = locked.without_lockdown();
    assert!(unlocked.containers.iter().all(|c| !c.lockdown));
    let strict = unlocked.container(work.id).expect("kept").privacy_mode;
    assert_eq!(strict, PrivacyMode::Strict);
    assert_eq!(unlocked.workspaces, locked.workspaces);
}
