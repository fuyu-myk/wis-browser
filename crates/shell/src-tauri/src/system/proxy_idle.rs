//! A container's loopback proxy, with its sockets and tasks, is dropped once
//! no webview has used it for a while; `ensure_proxy_for` starts it again for
//! the next. The active workspace's container is exempt.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use wis_core::{BrowserState, ContainerId};

use crate::state::AppState;

const IDLE: Duration = Duration::from_secs(10 * 60);
const EVERY: Duration = Duration::from_secs(60);

pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut idle_since: HashMap<ContainerId, Instant> = HashMap::new();
        let mut tick = tokio::time::interval(EVERY);
        tick.tick().await;
        loop {
            tick.tick().await;
            let state = app.state::<AppState>();
            let labels: Vec<String> = app.webviews().into_keys().collect();
            let live = live_containers(
                &*state.browser.lock().await,
                labels.iter().map(String::as_str),
            );

            let mut proxies = state.proxies.lock().await;
            let now = Instant::now();
            idle_since.retain(|id, _| proxies.contains_key(id));
            for id in proxies.keys().copied().collect::<Vec<_>>() {
                if live.contains(&id) {
                    idle_since.remove(&id);
                    continue;
                }

                let since = *idle_since.entry(id).or_insert(now);
                if now.duration_since(since) >= IDLE {
                    proxies.remove(&id);
                    idle_since.remove(&id);
                    log::info!(
                        "container {id} proxy torn down (no live webviews for {}s)",
                        IDLE.as_secs()
                    );
                }
            }
        }
    });
}

/// The containers a webview still uses: the active workspace's and each open
/// tab's.
fn live_containers<'a>(
    browser: &BrowserState,
    labels: impl Iterator<Item = &'a str>,
) -> HashSet<ContainerId> {
    let open: HashSet<&str> = labels.filter_map(|l| l.strip_prefix("tab-")).collect();
    browser
        .tabs
        .iter()
        .filter(|tab| open.contains(tab.id.as_uuid().to_string().as_str()))
        .map(|tab| tab.workspace_id)
        .chain([browser.active_workspace_id])
        .filter_map(|ws| browser.workspace(ws).ok().map(|w| w.container_id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wis_core::AccentColor;

    #[test]
    fn a_container_is_live_while_a_tab_or_the_active_workspace_uses_it() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let (state, tab) = state
            .with_new_tab(work.id, "https://example.test/")
            .expect("tab");
        let home = state.workspace(state.active_workspace_id).expect("home");
        let label = format!("tab-{}", tab.id.as_uuid());

        assert_eq!(
            live_containers(&state, [label.as_str(), "peek-page"].into_iter()),
            HashSet::from([home.container_id, work.container_id])
        );
        assert_eq!(
            live_containers(&state, std::iter::empty()),
            HashSet::from([home.container_id]),
            "the tab's webview is gone"
        );
    }

    #[test]
    fn a_shared_container_is_live_through_any_of_its_workspaces() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let (mut state, tab) = state
            .with_new_tab(work.id, "https://example.test/")
            .expect("tab");
        let home = state.active_workspace_id;
        state
            .workspaces
            .iter_mut()
            .filter(|w| w.id == home)
            .for_each(|w| w.container_id = work.container_id);
        let label = format!("tab-{}", tab.id.as_uuid());

        assert_eq!(
            live_containers(&state, [label.as_str()].into_iter()),
            HashSet::from([work.container_id])
        );
    }
}
