//! A container's loopback proxy, with its sockets and tasks, is dropped once
//! no webview has used it for a while; `ensure_proxy_for` starts it again for
//! the next. The containers windows show are exempt.

use std::collections::{HashMap, HashSet};
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use wis_core::{BrowserState, ContainerId, WorkspaceId};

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
            let shown = crate::chrome::multi_window::shown_workspaces(&app, None);
            let live = {
                let browser = state.browser.lock().await;
                let registered = state
                    .webview_containers
                    .read()
                    .unwrap_or_else(PoisonError::into_inner);
                live_containers(
                    &browser,
                    &registered,
                    labels.iter().map(String::as_str),
                    shown.into_iter(),
                )
            };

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

/// The containers a live webview uses, and those of the workspaces windows
/// show, whose Peek and widget panels may be opening.
fn live_containers<'a>(
    browser: &BrowserState,
    registered: &HashMap<String, ContainerId>,
    labels: impl Iterator<Item = &'a str>,
    shown: impl Iterator<Item = WorkspaceId>,
) -> HashSet<ContainerId> {
    let windows = shown
        .chain([browser.active_workspace_id])
        .filter_map(|ws| browser.workspace(ws).ok().map(|w| w.container_id));
    labels
        .filter_map(|label| registered.get(label).copied())
        .chain(windows)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wis_core::AccentColor;

    #[test]
    fn a_container_is_live_while_a_webview_or_a_window_uses_it() {
        let (state, work) =
            BrowserState::new_with_defaults().with_new_workspace("Work".into(), AccentColor::Mint);
        let (state, other) = state.with_new_workspace("Other".into(), AccentColor::Rose);
        let (state, work) = state.with_new_container_for(work.id).expect("own");
        let (state, other_container) = state.with_new_container_for(other.id).expect("own");
        let home = state
            .workspace(state.active_workspace_id)
            .expect("home")
            .container_id;
        let registered = HashMap::from([
            ("tab-a".to_owned(), work.id),
            ("peek-x".to_owned(), other_container.id),
        ]);

        assert_eq!(
            live_containers(
                &state,
                &registered,
                ["tab-a", "peek-x", "chrome"].into_iter(),
                std::iter::empty()
            ),
            HashSet::from([home, work.id, other_container.id])
        );
        assert_eq!(
            live_containers(
                &state,
                &registered,
                ["tab-a"].into_iter(),
                [other.id].into_iter()
            ),
            HashSet::from([home, work.id, other_container.id]),
            "a window shows Other, whose Peek may be opening"
        );
        assert_eq!(
            live_containers(&state, &registered, std::iter::empty(), std::iter::empty()),
            HashSet::from([home]),
            "every webview is gone"
        );
    }
}
