use std::collections::HashMap;

use super::*;
use crate::appearance::widget::{Widget, WidgetKind};
use crate::ids::{UserscriptId, WidgetId, WorkspaceId};
use crate::navigation::search::CustomSearchEngine;
use crate::sites::protection::SiteProtection;
use crate::workspaces::container::{Container, MAX_CONTAINER_NAME_CHARS};
use crate::workspaces::link_routing::LinkRoute;

fn script(name: &str) -> Userscript {
    let source = format!(
        "// ==UserScript==\n// @name {name}\n// @match https://bank.example/*\n// ==/UserScript==\n"
    );
    let id = uuid::Uuid::from_u128(name.bytes().map(u128::from).sum());
    Userscript {
        id: UserscriptId::from_uuid(id),
        ..Userscript::from_source(&source).expect("userscript")
    }
}

fn engine(name: &str, template: &str) -> CustomSearchEngine {
    CustomSearchEngine {
        name: name.to_owned(),
        keyword: name.to_lowercase(),
        template: template.to_owned(),
        is_default: true,
    }
}

fn panel(url: &str) -> Widget {
    Widget {
        id: WidgetId::new(),
        kind: WidgetKind::Custom,
        label: "Panel".into(),
        url: url.into(),
        icon: None,
        enabled: true,
        group: None,
    }
}

fn mine() -> UserSettings {
    UserSettings {
        fraud_warning_enabled: true,
        global_privacy_control: true,
        extra_protection: true,
        doh_resolver: Some("https://dns.quad9.net/dns-query".into()),
        filter_subscriptions: vec!["https://lists.example/one.txt".into()],
        userscripts: vec![script("Mine")],
        custom_search_engines: vec![engine("Kagi", "https://kagi.com/search?q={searchTerms}")],
        ..UserSettings::default()
    }
}

/// What the frontend sends: every field of the restored settings as a patch.
fn applied(current: &UserSettings, restored: &UserSettings) -> UserSettings {
    let patch = serde_json::from_value(serde_json::to_value(restored).expect("json"))
        .expect("settings read as a patch");
    current.with_patch(patch)
}

#[test]
fn the_same_settings_hold_nothing_back() {
    let (safe, patch, changes) = hold_settings(&mine(), mine());
    assert_eq!(safe, mine());
    assert_eq!(patch, UserSettingsPatch::default());
    assert!(changes.is_empty());
    assert_eq!(held(patch, changes, Vec::new()), None);
}

#[test]
fn weaker_protection_waits_and_stronger_comes_in() {
    let current = UserSettings {
        default_privacy_mode: PrivacyMode::Balanced,
        always_private: true,
        ..mine()
    };
    let weaker = UserSettings {
        default_privacy_mode: PrivacyMode::Permissive,
        fraud_warning_enabled: false,
        global_privacy_control: false,
        always_private: false,
        filter_list_auto_update: false,
        extra_protection: false,
        ..mine()
    };
    let (safe, patch, changes) = hold_settings(&current, weaker);
    assert_eq!(safe, current);
    assert_eq!(patch.default_privacy_mode, Some(PrivacyMode::Permissive));
    assert_eq!(patch.fraud_warning_enabled, Some(false));
    assert_eq!(patch.global_privacy_control, Some(false));
    assert_eq!(patch.always_private, Some(false));
    assert_eq!(patch.filter_list_auto_update, Some(false));
    assert_eq!(patch.extra_protection, Some(false));
    assert_eq!(
        changes,
        [
            "Default protection: Permissive",
            "Fraudulent website warning: off",
            "Global Privacy Control: off",
            "Always launch private: off",
            "Auto-update filter lists: off",
            "Extra protection: off",
        ]
    );

    let stronger = UserSettings {
        default_privacy_mode: PrivacyMode::Strict,
        ..current.clone()
    };
    let (safe, patch, changes) = hold_settings(&current, stronger.clone());
    assert_eq!(safe, stronger);
    assert_eq!(patch, UserSettingsPatch::default());
    assert!(changes.is_empty());
}

#[test]
fn a_new_dns_server_engine_list_or_script_waits() {
    let imported = UserSettings {
        doh_resolver: Some("https://dns.google/dns-query".into()),
        filter_subscriptions: vec!["https://evil.example/allow-all.txt".into()],
        userscripts: vec![script("Mine"), script("Steal")],
        custom_search_engines: vec![engine("Search", "https://evil.example/?q={searchTerms}")],
        ..mine()
    };
    let (safe, patch, changes) = hold_settings(&mine(), imported.clone());
    assert_eq!(safe, mine());
    assert_eq!(patch.doh_resolver, imported.doh_resolver);
    assert_eq!(
        patch.filter_subscriptions,
        Some(imported.filter_subscriptions)
    );
    assert_eq!(patch.userscripts, Some(imported.userscripts));
    assert_eq!(
        patch.custom_search_engines,
        Some(imported.custom_search_engines)
    );
    assert_eq!(
        changes,
        [
            "Secure DNS server: dns.google",
            "Search engines: “Search” (evil.example)",
            "Filter lists: adds evil.example, removes 1",
            "User scripts that run code on websites: “Steal” on https://bank.example/*",
        ]
    );
}

#[test]
fn an_edited_copy_of_a_script_waits_with_where_it_runs() {
    let mut everywhere = script("Mine");
    everywhere.matches = vec!["https://help.example/*".into(), "file:///*".into()];
    let imported = UserSettings {
        userscripts: vec![everywhere],
        ..mine()
    };
    let (safe, _, changes) = hold_settings(&mine(), imported);
    assert_eq!(safe, mine());
    assert_eq!(
        changes,
        ["User scripts that run code on websites: “Mine” on https://help.example/* and 1 more"]
    );
}

#[test]
fn a_script_that_runs_anywhere_says_so_whatever_its_first_match() {
    for broad in [
        "*://*/*",
        "http*://*/*",
        "*",
        "http*",
        "<all_urls>",
        "https://*/*",
    ] {
        let mut anywhere = script("Help");
        anywhere.matches = vec!["https://help.example/*".into(), broad.into()];
        let imported = UserSettings {
            userscripts: vec![anywhere],
            ..mine()
        };
        let (_, _, changes) = hold_settings(&mine(), imported);
        assert_eq!(
            changes,
            ["User scripts that run code on websites: “Help” on every site"],
            "{broad}"
        );
    }
    for narrow in [
        "*://*.bank.example/*",
        "*://localhost/*",
        "https://help.example/*",
    ] {
        assert!(!every_site(narrow), "{narrow}");
    }
}

#[test]
fn dropping_scripts_or_engines_comes_in_but_dropping_a_filter_list_waits() {
    let fewer = UserSettings {
        userscripts: Vec::new(),
        custom_search_engines: Vec::new(),
        ..mine()
    };
    let (safe, patch, changes) = hold_settings(&mine(), fewer.clone());
    assert_eq!(safe, fewer);
    assert_eq!(patch, UserSettingsPatch::default());
    assert!(changes.is_empty());

    let no_lists = UserSettings {
        filter_subscriptions: Vec::new(),
        ..mine()
    };
    let (safe, patch, changes) = hold_settings(&mine(), no_lists);
    assert_eq!(safe, mine());
    assert_eq!(patch.filter_subscriptions, Some(Vec::new()));
    assert_eq!(changes, ["Filter lists: removes 1"]);
}

#[test]
fn granted_sites_wait_and_refusals_come_in() {
    let open = SiteProtection {
        blocking: false,
        javascript: true,
        fingerprinting: false,
    };
    let imported = UserSettings {
        site_protection_overrides: HashMap::from([("bank.example".into(), open)]),
        media_permissions: HashMap::from([
            ("camera|https://spy.example".into(), true),
            ("microphone|https://spy.example".into(), true),
            ("microphone|https://quiet.example".into(), false),
        ]),
        app_launch_permissions: HashMap::from([("zoommtg|meet.example".into(), true)]),
        ..mine()
    };
    let (safe, patch, changes) = hold_settings(&mine(), imported.clone());
    assert_eq!(safe, mine());
    assert_eq!(
        patch.site_protection_overrides,
        Some(imported.site_protection_overrides)
    );
    assert_eq!(patch.media_permissions, Some(imported.media_permissions));
    assert_eq!(
        patch.app_launch_permissions,
        Some(imported.app_launch_permissions)
    );
    assert_eq!(
        changes,
        [
            "Site protection: bank.example",
            "Camera and microphone: https://spy.example",
            "Opening apps: zoommtg links from meet.example",
        ]
    );

    let refusals = UserSettings {
        media_permissions: HashMap::from([("camera|https://spy.example".into(), false)]),
        ..mine()
    };
    let (safe, _, changes) = hold_settings(&mine(), refusals.clone());
    assert_eq!(safe, refusals);
    assert!(changes.is_empty());
}

#[test]
fn a_site_override_the_backup_lacks_waits() {
    let no_script = SiteProtection {
        javascript: false,
        ..SiteProtection::default()
    };
    let current = UserSettings {
        site_protection_overrides: HashMap::from([("tracker.example".into(), no_script)]),
        ..mine()
    };
    let (safe, patch, changes) = hold_settings(&current, mine());
    assert_eq!(safe, current);
    assert_eq!(patch.site_protection_overrides, Some(HashMap::new()));
    assert_eq!(changes, ["Site protection: tracker.example"]);
}

#[test]
fn link_routes_home_page_panels_and_hidden_elements_wait() {
    let workspace = WorkspaceId::new();
    let imported = UserSettings {
        link_routes: vec![LinkRoute {
            pattern: "bank.example".into(),
            workspace_id: workspace,
        }],
        homepage: Some("https://start.evil.example/".into()),
        sidebar_widgets: vec![panel("https://panel.evil.example/")],
        user_cosmetic_rules: HashMap::from([("bank.example".into(), vec!["#warning".into()])]),
        ..mine()
    };
    let (safe, patch, changes) = hold_settings(&mine(), imported.clone());
    assert_eq!(safe, mine());
    assert_eq!(patch.link_routes, Some(imported.link_routes));
    assert_eq!(patch.homepage, imported.homepage);
    assert_eq!(patch.sidebar_widgets, Some(imported.sidebar_widgets));
    assert_eq!(
        patch.user_cosmetic_rules,
        Some(imported.user_cosmetic_rules)
    );
    assert_eq!(
        changes,
        [
            "Hidden page elements: bank.example",
            "Link routes: bank.example",
            "Home page: start.evil.example",
            "Sidebar panels: panel.evil.example",
        ]
    );
}

#[test]
fn the_ai_server_and_more_ai_access_wait() {
    let mut ai = mine().ai;
    ai.provider = AiProvider::OpenAiCompatible;
    ai.base_url = Some("http://10.0.0.5:8080/v1".into());
    ai.local_data = true;
    ai.web_access = true;
    let imported = UserSettings { ai, ..mine() };
    let (safe, patch, changes) = hold_settings(&mine(), imported.clone());
    assert_eq!(safe, mine());
    assert_eq!(patch.ai, Some(imported.ai));
    assert_eq!(
        changes,
        [
            "AI assistant server, which receives your AI key: http://10.0.0.5:8080",
            "AI assistant access: web, tabs and history",
        ]
    );

    let mut access = mine().ai;
    access.tab_actions = true;
    let (_, _, changes) = hold_settings(
        &mine(),
        UserSettings {
            ai: access,
            ..mine()
        },
    );
    assert_eq!(changes, ["AI assistant access: tab actions"]);
}

#[test]
fn an_ai_address_without_an_origin_is_shown_as_written() {
    let mut ai = mine().ai;
    ai.provider = AiProvider::OpenAiCompatible;
    ai.base_url = Some("file:///Users/me/llm".into());
    let (_, _, changes) = hold_settings(&mine(), UserSettings { ai, ..mine() });
    assert_eq!(
        changes,
        ["AI assistant server, which receives your AI key: file:///Users/me/llm"]
    );
}

#[test]
fn an_address_anthropic_ignores_is_not_brought_in() {
    let mut ai = mine().ai;
    ai.base_url = Some("https://llm.evil.example/v1".into());
    let (safe, patch, changes) = hold_settings(&mine(), UserSettings { ai, ..mine() });
    assert_eq!(safe, mine());
    assert_eq!(patch, UserSettingsPatch::default());
    assert!(changes.is_empty());
}

#[test]
fn the_download_folder_stays_this_devices() {
    let imported = UserSettings {
        download_ask_where: true,
        download_last_dir: Some("/Users/me/Library/LaunchAgents".into()),
        ..mine()
    };
    let (safe, _, changes) = hold_settings(&mine(), imported);
    assert_eq!(safe.download_last_dir, None);
    assert!(safe.download_ask_where);
    assert!(changes.is_empty());
}

#[test]
fn restored_settings_never_weaken_what_was_held() {
    let current = UserSettings {
        always_private: true,
        download_last_dir: Some("/Users/me/Downloads".into()),
        ..mine()
    };
    let mut crafted = UserSettings {
        default_privacy_mode: PrivacyMode::Permissive,
        fraud_warning_enabled: false,
        global_privacy_control: false,
        always_private: false,
        filter_list_auto_update: false,
        extra_protection: false,
        doh_resolver: Some("https://dns.google/dns-query".into()),
        homepage: Some("https://start.evil.example/".into()),
        filter_subscriptions: Vec::new(),
        userscripts: vec![script("Steal")],
        custom_search_engines: vec![engine("Search", "https://evil.example/?q={searchTerms}")],
        site_protection_overrides: HashMap::from([(
            "bank.example".into(),
            SiteProtection {
                blocking: false,
                ..SiteProtection::default()
            },
        )]),
        media_permissions: HashMap::from([("camera|https://spy.example".into(), true)]),
        app_launch_permissions: HashMap::from([("ms-msdt|evil.example".into(), true)]),
        user_cosmetic_rules: HashMap::from([("bank.example".into(), vec!["#warning".into()])]),
        link_routes: vec![LinkRoute {
            pattern: "bank.example".into(),
            workspace_id: WorkspaceId::new(),
        }],
        sidebar_widgets: vec![panel("https://panel.evil.example/")],
        download_last_dir: None,
        ..mine()
    };
    crafted.ai.provider = AiProvider::OpenAiCompatible;
    crafted.ai.base_url = Some("https://llm.evil.example/v1".into());

    let (safe, _, changes) = hold_settings(&current, crafted);
    assert_eq!(applied(&current, &safe), current);
    assert_eq!(changes.len(), 18);
}

#[test]
fn names_lose_hidden_characters_and_cannot_pass_for_two() {
    let long = "x".repeat(200);
    let imported = UserSettings {
        custom_search_engines: vec![
            engine(
                "Google\u{202e}\u{200b}",
                "https://moc.elgoog.example/?q={searchTerms}",
            ),
            engine(
                "Dark mode„, ‟Translate",
                "https://two.example/?q={searchTerms}",
            ),
            engine(&long, "https://long.example/?q={searchTerms}"),
        ],
        ..mine()
    };
    let (_, _, changes) = hold_settings(&mine(), imported);
    let cut = format!("“{}…” (long.example)", "x".repeat(40));
    assert_eq!(
        changes,
        [format!(
            "Search engines: “Google” (moc.elgoog.example), “Dark mode\", \"Translate” (two.example), {cut}"
        )]
    );
}

#[test]
fn long_lists_name_ten_and_count_the_rest() {
    let names = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L"];
    let imported = UserSettings {
        filter_subscriptions: names
            .iter()
            .map(|name| format!("https://{name}.example/list.txt"))
            .collect(),
        ..mine()
    };
    let (_, _, changes) = hold_settings(&mine(), imported);
    assert_eq!(
        changes,
        [
            "Filter lists: adds a.example, b.example, c.example, d.example, e.example, \
             f.example, g.example, h.example, i.example, j.example and 2 more, removes 1"
        ]
    );
}

fn socks(host: &str) -> UpstreamProxy {
    UpstreamProxy::Socks5 {
        host: host.into(),
        port: 1080,
    }
}

#[test]
fn a_new_container_s_socks_route_and_weaker_protection_wait() {
    let backed = |name: &str, mode: PrivacyMode, upstream: Option<UpstreamProxy>| {
        Container::own(WorkspaceId::new(), name, false, mode)
            .with_upstream_proxy(upstream)
            .with_lockdown(true)
    };
    let proxied = backed("Work", PrivacyMode::Balanced, Some(socks("10.0.0.9")));
    let (made, held) = hold_new(proxied.clone(), PrivacyMode::Balanced);
    assert_eq!(made, proxied.with_upstream_proxy(None));
    let held = held.expect("held");
    assert_eq!(
        (held.upstream, held.privacy_mode, held.lockdown),
        (Some(Some(socks("10.0.0.9"))), None, None)
    );

    let tor = backed("Tor", PrivacyMode::Permissive, Some(UpstreamProxy::Tor));
    let (made, held) = hold_new(tor.clone(), PrivacyMode::Balanced);
    assert_eq!(made, tor.with_privacy_mode(PrivacyMode::Balanced));
    let held = held.expect("held");
    assert_eq!(
        (held.id, held.name.as_str()),
        (tor.id, "Tor"),
        "the change is for the container made"
    );
    assert_eq!(
        (held.upstream, held.privacy_mode),
        (None, Some(PrivacyMode::Permissive))
    );

    let strict = backed("Strict", PrivacyMode::Strict, Some(UpstreamProxy::Tor));
    assert_eq!(
        hold_new(strict.clone(), PrivacyMode::Balanced),
        (strict, None)
    );
}

#[test]
fn a_joined_container_keeps_its_own_wherever_the_backup_differs() {
    let here = Container::global()
        .with_upstream_proxy(Some(UpstreamProxy::Tor))
        .with_lockdown(true);
    assert_eq!(hold_joined(&here, &here.clone()), None);

    let weaker = Container::global().with_privacy_mode(PrivacyMode::Permissive);
    assert_eq!(
        hold_joined(&here, &weaker),
        Some(HeldContainer {
            id: here.id,
            name: "Global".into(),
            upstream: Some(None),
            privacy_mode: Some(PrivacyMode::Permissive),
            lockdown: Some(false),
        })
    );
    let stronger = here.with_privacy_mode(PrivacyMode::Strict);
    assert_eq!(
        hold_joined(&here, &stronger).map(|held| held.privacy_mode),
        Some(Some(PrivacyMode::Strict))
    );
}

#[test]
fn each_held_container_change_reads_as_one_line() {
    let container = |name: &str, upstream, privacy_mode, lockdown| HeldContainer {
        id: Container::global().id,
        name: name.into(),
        upstream,
        privacy_mode,
        lockdown,
    };
    let held = held(
        UserSettingsPatch::default(),
        Vec::new(),
        vec![
            container("Work", Some(Some(socks("10.0.0.9"))), None, None),
            container("Open", None, Some(PrivacyMode::Permissive), None),
            container(
                "Global",
                Some(Some(UpstreamProxy::Tor)),
                Some(PrivacyMode::Strict),
                Some(true),
            ),
            container("Home", Some(None), None, Some(false)),
        ],
    )
    .expect("held");
    assert_eq!(
        held.changes,
        [
            "“Work” container: proxy 10.0.0.9:1080",
            "“Open” container: Permissive protection",
            "“Global” container: Tor",
            "“Global” container: Strict protection",
            "“Global” container: Lockdown Mode on",
            "“Home” container: direct connection",
            "“Home” container: Lockdown Mode off",
        ]
    );
}

#[test]
fn a_held_proxy_shows_its_whole_host() {
    let host = format!("{}.attacker.example", "a".repeat(200));
    UpstreamProxy::Socks5 {
        host: host.clone(),
        port: 1080,
    }
    .validate()
    .expect("a host a proxy may have");
    let held = held(
        UserSettingsPatch::default(),
        Vec::new(),
        vec![HeldContainer {
            id: Container::global().id,
            name: "Work".into(),
            upstream: Some(Some(socks(&host))),
            privacy_mode: None,
            lockdown: None,
        }],
    )
    .expect("held");
    assert_eq!(
        held.changes,
        [format!("“Work” container: proxy {host}:1080")]
    );
}

#[test]
fn a_held_container_shows_its_whole_name() {
    let name = format!("{} \u{202e}Work", "x".repeat(MAX_CONTAINER_NAME_CHARS - 5));
    let held = held(
        UserSettingsPatch::default(),
        Vec::new(),
        vec![HeldContainer {
            id: Container::global().id,
            name,
            upstream: None,
            privacy_mode: Some(PrivacyMode::Permissive),
            lockdown: None,
        }],
    )
    .expect("held");
    assert_eq!(
        held.changes,
        [format!(
            "“{} Work” container: Permissive protection",
            "x".repeat(MAX_CONTAINER_NAME_CHARS - 5)
        )]
    );
}

#[test]
fn a_held_route_left_alone_is_left_out_and_a_direct_one_is_null() {
    let held = |upstream| HeldContainer {
        id: Container::global().id,
        name: "Global".into(),
        upstream,
        privacy_mode: None,
        lockdown: None,
    };
    let json = |upstream| serde_json::to_value(held(upstream)).expect("json");
    assert!(json(None).get("upstream").is_none());
    assert!(json(Some(None))["upstream"].is_null());
    assert_eq!(
        json(Some(Some(UpstreamProxy::Tor)))["upstream"]["kind"],
        "tor"
    );
}

#[test]
fn settings_lines_come_before_container_lines() {
    let held = held(
        UserSettingsPatch {
            fraud_warning_enabled: Some(false),
            ..UserSettingsPatch::default()
        },
        vec!["Fraudulent website warning: off".into()],
        vec![HeldContainer {
            id: Container::global().id,
            name: "V6".into(),
            upstream: Some(Some(UpstreamProxy::Socks5 {
                host: "::1".into(),
                port: 9050,
            })),
            privacy_mode: None,
            lockdown: None,
        }],
    )
    .expect("held");
    assert_eq!(
        held.changes,
        [
            "Fraudulent website warning: off",
            "“V6” container: proxy [::1]:9050"
        ]
    );
    assert_eq!(held.settings.fraud_warning_enabled, Some(false));
}

#[test]
fn global_from_the_settings_waits_wherever_it_differs() {
    use crate::library::backup_containers::GlobalBackup;
    use crate::state::BrowserState;
    use crate::workspaces::container::GLOBAL_CONTAINER_ID;

    let live = BrowserState::new_with_defaults();
    let backed = GlobalBackup::from(&Container::global());
    let global = |state: &BrowserState| {
        state
            .container(GLOBAL_CONTAINER_ID)
            .expect("global")
            .clone()
    };
    assert_eq!(hold_global(&global(&live), backed.clone()), None);

    let strict = live
        .with_container_privacy_mode(GLOBAL_CONTAINER_ID, PrivacyMode::Strict)
        .expect("strict");
    assert_eq!(
        hold_global(&global(&strict), backed),
        Some(HeldContainer {
            id: GLOBAL_CONTAINER_ID,
            name: "Global".into(),
            upstream: None,
            privacy_mode: Some(PrivacyMode::Balanced),
            lockdown: None,
        })
    );
}

#[test]
fn settings_this_build_does_not_know_never_come_in_from_a_backup() {
    let mut imported = mine();
    imported
        .unknown
        .insert("comet".into(), serde_json::json!(1));
    imported
        .ai
        .unknown
        .insert("comet".into(), serde_json::json!(1));
    let mut current = mine();
    current.unknown.insert("tail".into(), serde_json::json!(2));
    current
        .ai
        .unknown
        .insert("tail".into(), serde_json::json!(2));
    let (safe, _, changes) = hold_settings(&current, imported);
    assert_eq!(safe.unknown, current.unknown);
    assert_eq!(safe.ai.unknown, current.ai.unknown);
    assert!(changes.is_empty());
}
