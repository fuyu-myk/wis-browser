//! Each container's CNAME uncloaking state ([`wis_network::cloaking`]), kept
//! with its proxy, and which container each webview opens pages in.

use std::collections::HashSet;
use std::sync::{Arc, PoisonError};

use wis_core::ContainerId;
use wis_network::cloaking::Cloaking;

use crate::state::AppState;

/// WebKitGTK's navigation handler also sees subframes, so a page could spare
/// its own cloaked hosts by framing them.
pub const SUPPORTED: bool = !cfg!(target_os = "linux");

pub fn cloaking_for(state: &AppState, container: ContainerId) -> Arc<Cloaking> {
    state
        .cloaking
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(container)
        .or_default()
        .clone()
}

/// When a window showing the container closes, so a private container's next
/// session starts with none of this one's pages.
pub fn clear(state: &AppState, container: ContainerId) {
    let cloaking = state
        .cloaking
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&container)
        .cloned();
    if let Some(cloaking) = cloaking {
        cloaking.clear();
    }
}

pub fn forget_container(state: &AppState, container: ContainerId) {
    state
        .cloaking
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&container);
    state
        .webview_containers
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|_, owner| *owner != container);
}

/// Before creating the webview labelled `label`. A tab moved from another
/// container stops showing its page there.
pub fn register(state: &AppState, label: &str, container: ContainerId) {
    let before = state
        .webview_containers
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(label.to_owned(), container);
    if let Some(before) = before.filter(|before| *before != container) {
        cloaking_for(state, before).closed(label);
    }
}

pub fn forget(state: &AppState, label: &str) {
    hidden(state, label);
    state
        .webview_containers
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(label);
}

/// For slept or closed tabs.
pub fn hidden(state: &AppState, label: &str) {
    if let Some(cloaking) = cloaking_of(state, label) {
        cloaking.closed(label);
    }
}

fn cloaking_of(state: &AppState, label: &str) -> Option<Arc<Cloaking>> {
    if !SUPPORTED {
        return None;
    }
    let container = *state
        .webview_containers
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(label)?;
    Some(cloaking_for(state, container))
}

/// Before the webview's main frame navigates to `url`, so its container's
/// proxy spares the host. A tab's page is also spared by the lists until the
/// tab moves on.
pub fn opening_page(state: &AppState, label: &str, url: &str) {
    if let Some(cloaking) = cloaking_of(state, label) {
        cloaking.opening_page(url);
        if label.starts_with("tab-") {
            cloaking.navigating(label, url);
        }
    }
}

/// A tab's main-frame navigation to `url` committed. Only then does it show
/// the site, so a navigation a page starts and stops counts for nothing more.
pub fn committed(state: &AppState, label: &str, url: &str) {
    if !label.starts_with("tab-") {
        return;
    }
    if let Some(cloaking) = cloaking_of(state, label) {
        cloaking.committed(label, url);
    }
}

pub fn was_uncloaked(state: &AppState, label: &str, host: &str) -> bool {
    cloaking_of(state, label).is_some_and(|cloaking| cloaking.was_uncloaked(host))
}

/// Sites with blocking off in the site panel, saved or this session, by
/// registrable domain.
pub fn unblocked_sites(state: &AppState) -> Arc<HashSet<String>> {
    let saved = state
        .site_protection
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let session = state
        .site_protection_session
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let sites = saved
        .iter()
        .filter(|(site, _)| !session.contains_key(*site))
        .chain(session.iter())
        .filter(|(_, protection)| !protection.blocking)
        .map(|(site, _)| wis_core::sites::domain::registrable_domain(site))
        .collect();
    Arc::new(sites)
}
