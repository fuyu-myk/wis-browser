//! Settings a restore applies only once the user agrees, as they weaken
//! protection, run code in pages or send browsing elsewhere.

use std::collections::HashMap;
use std::mem::replace;

use serde::Serialize;
use url::Url;

use crate::ai::chat::AiProvider;
use crate::extensions::userscript::Userscript;
use crate::ids::ContainerId;
use crate::library::backup_containers::GlobalBackup;
use crate::library::download::is_format_char;
use crate::navigation::search::SEARCH_TERMS_TOKEN;
use crate::privacy::policy::PrivacyMode;
use crate::settings::user_settings::{AiSettings, UserSettings, UserSettingsPatch};
use crate::workspaces::container::Container;
use crate::workspaces::proxy::{UpstreamProxy, MAX_PROXY_HOST_BYTES};

#[cfg(test)]
mod tests;

const NAMES_SHOWN: usize = 10;
const NAME_CHARS: usize = 40;
const ADDRESS_CHARS: usize = 80;
const ITEM_CHARS: usize = 160;

/// What a restore holds back, with one line per change for the user.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Held {
    pub settings: UserSettingsPatch,
    pub containers: Vec<HeldContainer>,
    pub changes: Vec<String>,
}

/// A container's route, protection or Lockdown Mode as the backup had them,
/// each `None` when nothing waits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HeldContainer {
    /// The container here.
    pub id: ContainerId,
    pub name: String,
    /// Left out when nothing waits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<Option<UpstreamProxy>>,
    pub privacy_mode: Option<PrivacyMode>,
    pub lockdown: Option<bool>,
}

#[derive(Default)]
struct Holding {
    patch: UserSettingsPatch,
    changes: Vec<String>,
}

/// The backup's settings with each held field set back to `current`.
pub fn hold_settings(
    current: &UserSettings,
    mut imported: UserSettings,
) -> (UserSettings, UserSettingsPatch, Vec<String>) {
    imported.download_last_dir = current.download_last_dir.clone();
    let mut holding = Holding::default();
    hold_protection(current, &mut imported, &mut holding);
    hold_engines(current, &mut imported, &mut holding);
    hold_filter_lists(current, &mut imported, &mut holding);
    hold_page_code(current, &mut imported, &mut holding);
    hold_sites(current, &mut imported, &mut holding);
    hold_destinations(current, &mut imported, &mut holding);
    hold_ai(current, &mut imported, &mut holding);
    (imported, holding.patch, holding.changes)
}

fn hold_protection(current: &UserSettings, imported: &mut UserSettings, holding: &mut Holding) {
    let Holding { patch, changes } = holding;
    if weaker(imported.default_privacy_mode, current.default_privacy_mode) {
        let mode = imported.default_privacy_mode;
        changes.push(format!("Default protection: {}", mode_name(mode)));
        patch.default_privacy_mode = Some(replace(
            &mut imported.default_privacy_mode,
            current.default_privacy_mode,
        ));
    }

    let switches = [
        (
            "Fraudulent website warning",
            current.fraud_warning_enabled,
            &mut imported.fraud_warning_enabled,
            &mut patch.fraud_warning_enabled,
        ),
        (
            "Global Privacy Control",
            current.global_privacy_control,
            &mut imported.global_privacy_control,
            &mut patch.global_privacy_control,
        ),
        (
            "Always launch private",
            current.always_private,
            &mut imported.always_private,
            &mut patch.always_private,
        ),
        (
            "Auto-update filter lists",
            current.filter_list_auto_update,
            &mut imported.filter_list_auto_update,
            &mut patch.filter_list_auto_update,
        ),
        (
            "Extra protection",
            current.extra_protection,
            &mut imported.extra_protection,
            &mut patch.extra_protection,
        ),
    ];
    for (label, was_on, next, held) in switches {
        if was_on && !*next {
            changes.push(format!("{label}: off"));
            *held = Some(replace(next, true));
        }
    }

    if imported.doh_resolver.is_some() && imported.doh_resolver != current.doh_resolver {
        let doh = imported.doh_resolver.as_deref().unwrap_or_default();
        changes.push(format!("Secure DNS server: {}", host_of(doh)));
        patch.doh_resolver = replace(&mut imported.doh_resolver, current.doh_resolver.clone());
    }
}

fn hold_engines(current: &UserSettings, imported: &mut UserSettings, holding: &mut Holding) {
    let engines = added(
        &imported.custom_search_engines,
        &current.custom_search_engines,
    );
    if engines.is_empty() {
        return;
    }
    holding.changes.push(format!(
        "Search engines: {}",
        shown(engines.into_iter().map(|engine| {
            let address = engine.template.replace(SEARCH_TERMS_TOKEN, "");
            format!("{} ({})", quoted(&engine.name), host_of(&address))
        }))
    ));
    holding.patch.custom_search_engines = Some(replace(
        &mut imported.custom_search_engines,
        current.custom_search_engines.clone(),
    ));
}

fn hold_filter_lists(current: &UserSettings, imported: &mut UserSettings, holding: &mut Holding) {
    let lists = added(
        &imported.filter_subscriptions,
        &current.filter_subscriptions,
    );
    let removed = added(
        &current.filter_subscriptions,
        &imported.filter_subscriptions,
    )
    .len();
    let adds = (!lists.is_empty())
        .then(|| format!("adds {}", shown(lists.into_iter().map(|url| host_of(url)))));
    let removes = (removed > 0).then(|| format!("removes {removed}"));
    let said: Vec<String> = adds.into_iter().chain(removes).collect();
    if said.is_empty() {
        return;
    }

    holding
        .changes
        .push(format!("Filter lists: {}", said.join(", ")));
    holding.patch.filter_subscriptions = Some(replace(
        &mut imported.filter_subscriptions,
        current.filter_subscriptions.clone(),
    ));
}

/// User scripts, and hide rules, which become page CSS.
fn hold_page_code(current: &UserSettings, imported: &mut UserSettings, holding: &mut Holding) {
    let scripts = added(&imported.userscripts, &current.userscripts);
    if !scripts.is_empty() {
        holding.changes.push(format!(
            "User scripts that run code on websites: {}",
            shown(scripts.into_iter().map(script_scope))
        ));
        holding.patch.userscripts = Some(replace(
            &mut imported.userscripts,
            current.userscripts.clone(),
        ));
    }
    let hidden = changed(
        &imported.user_cosmetic_rules,
        &current.user_cosmetic_rules,
        |_| true,
    );
    if !hidden.is_empty() {
        holding.changes.push(format!(
            "Hidden page elements: {}",
            shown(hidden.into_iter().cloned())
        ));
        holding.patch.user_cosmetic_rules = Some(replace(
            &mut imported.user_cosmetic_rules,
            current.user_cosmetic_rules.clone(),
        ));
    }
}

/// Any site protection change, as dropping an override can switch protection
/// back on or off, and camera, microphone or app opening allowed.
fn hold_sites(current: &UserSettings, imported: &mut UserSettings, holding: &mut Holding) {
    let Holding { patch, changes } = holding;
    let (next, now) = (
        &imported.site_protection_overrides,
        &current.site_protection_overrides,
    );
    let mut sites: Vec<&String> = changed(next, now, |_| true);
    sites.extend(now.keys().filter(|site| !next.contains_key(*site)));
    sites.sort();
    if !sites.is_empty() {
        changes.push(format!(
            "Site protection: {}",
            shown(sites.into_iter().cloned())
        ));
        patch.site_protection_overrides = Some(replace(
            &mut imported.site_protection_overrides,
            current.site_protection_overrides.clone(),
        ));
    }

    let media = changed(
        &imported.media_permissions,
        &current.media_permissions,
        |&allowed| allowed,
    );
    if !media.is_empty() {
        changes.push(format!(
            "Camera and microphone: {}",
            shown(sites_in(media, |_, site| site.to_owned()))
        ));
        patch.media_permissions = Some(replace(
            &mut imported.media_permissions,
            current.media_permissions.clone(),
        ));
    }

    let apps = changed(
        &imported.app_launch_permissions,
        &current.app_launch_permissions,
        |&allowed| allowed,
    );
    if !apps.is_empty() {
        changes.push(format!(
            "Opening apps: {}",
            shown(sites_in(apps, |scheme, site| format!(
                "{scheme} links from {site}"
            )))
        ));
        patch.app_launch_permissions = Some(replace(
            &mut imported.app_launch_permissions,
            current.app_launch_permissions.clone(),
        ));
    }
}

/// Where links, new tabs and sidebar panels go.
fn hold_destinations(current: &UserSettings, imported: &mut UserSettings, holding: &mut Holding) {
    let Holding { patch, changes } = holding;
    let routes = added(&imported.link_routes, &current.link_routes);
    if !routes.is_empty() {
        changes.push(format!(
            "Link routes: {}",
            shown(routes.into_iter().map(|route| route.pattern.clone()))
        ));
        patch.link_routes = Some(replace(
            &mut imported.link_routes,
            current.link_routes.clone(),
        ));
    }
    if imported.homepage.is_some() && imported.homepage != current.homepage {
        let home = imported.homepage.as_deref().unwrap_or_default();
        changes.push(format!("Home page: {}", host_of(home)));
        patch.homepage = replace(&mut imported.homepage, current.homepage.clone());
    }

    let panels: Vec<String> = imported
        .sidebar_widgets
        .iter()
        .filter(|panel| !panel.url.is_empty())
        .filter(|panel| {
            !current
                .sidebar_widgets
                .iter()
                .any(|mine| mine.url == panel.url)
        })
        .map(|panel| host_of(&panel.url))
        .collect();
    if !panels.is_empty() {
        changes.push(format!("Sidebar panels: {}", shown(panels.into_iter())));
        patch.sidebar_widgets = Some(replace(
            &mut imported.sidebar_widgets,
            current.sidebar_widgets.clone(),
        ));
    }
}

fn hold_ai(current: &UserSettings, imported: &mut UserSettings, holding: &mut Holding) {
    if imported.ai.provider == AiProvider::Anthropic {
        imported.ai.base_url = current.ai.base_url.clone();
    }
    let (next, now) = (&imported.ai, &current.ai);
    let server = next.provider != now.provider || next.base_url != now.base_url;
    let access: Vec<&str> = [
        (next.web_access && !now.web_access, "web"),
        (next.local_data && !now.local_data, "tabs and history"),
        (next.tab_actions && !now.tab_actions, "tab actions"),
    ]
    .into_iter()
    .filter_map(|(gained, what)| gained.then_some(what))
    .collect();
    if server {
        holding.changes.push(format!(
            "AI assistant server, which receives your AI key: {}",
            ai_server(next)
        ));
    }
    if !access.is_empty() {
        holding
            .changes
            .push(format!("AI assistant access: {}", access.join(", ")));
    }
    if server || !access.is_empty() {
        holding.patch.ai = Some(replace(&mut imported.ai, current.ai.clone()));
    }
}

/// A container a restore makes, without its SOCKS5 proxy or protection
/// weaker than `default_mode`, and what it holds of them.
pub fn hold_new(
    mut container: Container,
    default_mode: PrivacyMode,
) -> (Container, Option<HeldContainer>) {
    let upstream = container
        .upstream_proxy
        .take_if(|proxy| matches!(proxy, UpstreamProxy::Socks5 { .. }))
        .map(Some);
    let privacy_mode = weaker(container.privacy_mode, default_mode)
        .then(|| replace(&mut container.privacy_mode, default_mode));
    let held = (upstream.is_some() || privacy_mode.is_some()).then(|| HeldContainer {
        id: container.id,
        name: container.name.clone(),
        upstream,
        privacy_mode,
        lockdown: None,
    });
    (container, held)
}

/// Wherever the backup's `backed` differs from `here`, a container the
/// restore joins, which keeps its own until user confirmation.
pub fn hold_joined(here: &Container, backed: &Container) -> Option<HeldContainer> {
    let upstream =
        (here.upstream_proxy != backed.upstream_proxy).then(|| backed.upstream_proxy.clone());
    let privacy_mode = (here.privacy_mode != backed.privacy_mode).then_some(backed.privacy_mode);
    let lockdown = (here.lockdown != backed.lockdown).then_some(backed.lockdown);
    (upstream.is_some() || privacy_mode.is_some() || lockdown.is_some()).then(|| HeldContainer {
        id: here.id,
        name: here.name.clone(),
        upstream,
        privacy_mode,
        lockdown,
    })
}

/// Wherever the settings' Global differs from Global `here`.
pub fn hold_global(here: &Container, backed: GlobalBackup) -> Option<HeldContainer> {
    hold_joined(here, &backed.into())
}

/// The held changes without Lockdown Mode.
pub fn without_lockdown(containers: Vec<HeldContainer>) -> Vec<HeldContainer> {
    containers
        .into_iter()
        .map(|held| HeldContainer {
            lockdown: None,
            ..held
        })
        .filter(|held| held.upstream.is_some() || held.privacy_mode.is_some())
        .collect()
}

/// `None` when nothing was held.
pub fn held(
    settings: UserSettingsPatch,
    mut changes: Vec<String>,
    containers: Vec<HeldContainer>,
) -> Option<Held> {
    for container in &containers {
        let name = quoted(&container.name);
        match &container.upstream {
            Some(Some(UpstreamProxy::Socks5 { host, port })) => {
                let host = plain(host, MAX_PROXY_HOST_BYTES);
                let host = if host.contains(':') {
                    format!("[{host}]")
                } else {
                    host
                };
                changes.push(format!("{name} container: proxy {host}:{port}"));
            }
            Some(Some(UpstreamProxy::Tor)) => changes.push(format!("{name} container: Tor")),
            Some(None) => changes.push(format!("{name} container: direct connection")),
            None => {}
        }
        if let Some(mode) = container.privacy_mode {
            changes.push(format!("{name} container: {} protection", mode_name(mode)));
        }
        if let Some(on) = container.lockdown {
            let state = if on { "on" } else { "off" };
            changes.push(format!("{name} container: Lockdown Mode {state}"));
        }
    }
    (!changes.is_empty()).then_some(Held {
        settings,
        containers,
        changes,
    })
}

fn weaker(mode: PrivacyMode, than: PrivacyMode) -> bool {
    let strength = |mode| match mode {
        PrivacyMode::Strict => 2,
        PrivacyMode::Balanced => 1,
        PrivacyMode::Permissive => 0,
    };
    strength(mode) < strength(than)
}

fn mode_name(mode: PrivacyMode) -> &'static str {
    match mode {
        PrivacyMode::Strict => "Strict",
        PrivacyMode::Balanced => "Balanced",
        PrivacyMode::Permissive => "Permissive",
    }
}

fn ai_server(ai: &AiSettings) -> String {
    match (&ai.provider, ai.base_url.as_deref()) {
        (AiProvider::OpenAiCompatible, Some(address)) => Url::parse(address)
            .ok()
            .map(|url| url.origin())
            .filter(|origin| origin.is_tuple())
            .map_or_else(
                || plain(address, ADDRESS_CHARS),
                |origin| origin.ascii_serialization(),
            ),
        (AiProvider::OpenAiCompatible, None) => "the default OpenAI-compatible server".to_owned(),
        (AiProvider::Anthropic, _) => "Anthropic".to_owned(),
    }
}

fn script_scope(script: &Userscript) -> String {
    let name = quoted(&script.name);
    if script.matches.iter().any(|pattern| every_site(pattern)) {
        return format!("{name} on every site");
    }
    match script.matches.as_slice() {
        [] => name,
        [only] => format!("{name} on {}", plain(only, ADDRESS_CHARS)),
        [first, rest @ ..] => format!(
            "{name} on {} and {} more",
            plain(first, ADDRESS_CHARS),
            rest.len()
        ),
    }
}

/// A `@match` glob whose host part is only wildcards, so it runs on any site.
fn every_site(pattern: &str) -> bool {
    if pattern == "<all_urls>" {
        return true;
    }
    let host = pattern
        .split_once("://")
        .map_or(pattern, |(_, rest)| rest)
        .split('/')
        .next()
        .unwrap_or_default();
    host.contains('*') && !host.replace('*', "").contains('.')
}

/// Items of `list` that `than` lacks.
fn added<'a, T: PartialEq>(list: &'a [T], than: &[T]) -> Vec<&'a T> {
    list.iter().filter(|item| !than.contains(item)).collect()
}

/// Keys whose value is new and `matters`, sorted.
fn changed<'a, V: PartialEq>(
    map: &'a HashMap<String, V>,
    than: &HashMap<String, V>,
    matters: impl Fn(&V) -> bool,
) -> Vec<&'a String> {
    let mut keys: Vec<&String> = map
        .iter()
        .filter(|(key, value)| matters(value) && than.get(*key) != Some(*value))
        .map(|(key, _)| key)
        .collect();
    keys.sort();
    keys
}

fn shown(mut names: impl Iterator<Item = String>) -> String {
    let listed: Vec<String> = names
        .by_ref()
        .take(NAMES_SHOWN)
        .map(|name| plain(&name, ITEM_CHARS))
        .collect();
    let listed = listed.join(", ");
    match names.count() {
        0 => listed,
        more => format!("{listed} and {more} more"),
    }
}

/// Without hidden or direction-changing characters, cut to `max` characters.
fn plain(text: &str, max: usize) -> String {
    let kept: String = text
        .chars()
        .filter(|&c| !c.is_control() && !is_format_char(c))
        .collect();
    let kept = kept.trim();
    match kept.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", &kept[..cut]),
        None => kept.to_owned(),
    }
}

/// Quotes inside the name turn straight, so it cannot pass for two.
fn quoted(name: &str) -> String {
    let name = plain(name, NAME_CHARS).replace(['“', '”', '„', '‟', '″', '＂', '«', '»'], "\"");
    format!("“{name}”")
}

fn host_of(address: &str) -> String {
    Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| plain(address, ADDRESS_CHARS))
}

/// `kind|site` permission keys as `say` words them, once each.
fn sites_in(
    keys: Vec<&String>,
    say: impl Fn(&str, &str) -> String,
) -> impl Iterator<Item = String> {
    let mut sites: Vec<String> = keys
        .into_iter()
        .map(|key| {
            key.split_once('|')
                .map_or_else(|| key.clone(), |(kind, site)| say(kind, site))
        })
        .collect();
    sites.sort();
    sites.dedup();
    sites.into_iter()
}
