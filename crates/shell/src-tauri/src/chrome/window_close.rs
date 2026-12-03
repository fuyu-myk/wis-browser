//! Asking a window's pages before it closes (macOS). Each tab with unsaved
//! changes asks in turn, brought forward to do so.

#[cfg(any(target_os = "macos", test))]
use std::collections::BTreeSet;

#[cfg(target_os = "macos")]
use tauri::{AppHandle, Manager};
#[cfg(target_os = "macos")]
use wis_core::{BrowserState, TabId, WorkspaceId};

/// Windows whose close is asking their pages.
#[cfg(target_os = "macos")]
static ASKING: std::sync::Mutex<BTreeSet<String>> = std::sync::Mutex::new(BTreeSet::new());

#[cfg(target_os = "macos")]
fn asking_windows() -> std::sync::MutexGuard<'static, BTreeSet<String>> {
    ASKING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A window's place in [`ASKING`], given up however its ask ends.
#[cfg(target_os = "macos")]
struct Asking(String);

#[cfg(target_os = "macos")]
impl Drop for Asking {
    fn drop(&mut self) {
        asking_windows().remove(&self.0);
    }
}

/// Whether `window`'s close waits on its pages; the window then closes itself
/// once every page agrees. A window with no pages closes now.
pub(crate) fn hold(app: &tauri::AppHandle, window: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        {
            let mut asking = asking_windows();
            if asking.contains(window) {
                return true;
            }
            if tab_labels(app, window).is_empty() {
                return false;
            }

            asking.insert(window.to_owned());
        }
        tauri::async_runtime::spawn(ask(app.clone(), Asking(window.to_owned())));
        true
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, window);
        false
    }
}

#[cfg(target_os = "macos")]
fn tab_labels(app: &AppHandle, window: &str) -> Vec<String> {
    app.webviews()
        .into_iter()
        .filter(|(label, webview)| label.starts_with("tab-") && webview.window().label() == window)
        .map(|(label, _)| label)
        .collect()
}

/// What a window showed before its pages asked.
#[cfg(target_os = "macos")]
struct Before {
    workspace: Option<WorkspaceId>,
    primary: WorkspaceId,
    actives: Vec<(WorkspaceId, Option<TabId>)>,
}

#[cfg(target_os = "macos")]
async fn ask(app: AppHandle, place: Asking) {
    let window = place.0.clone();
    let state = app.state::<crate::state::AppState>();
    let shown = state.window_workspace(&window);
    let (preferred, before) = {
        let browser = state.browser.lock().await;
        let workspace = shown.and_then(|id| browser.workspace(id).ok());
        let others = browser.workspaces.iter().filter(|w| Some(w.id) != shown);
        let preferred: Vec<String> = workspace
            .and_then(|w| w.active_tab_id)
            .into_iter()
            .chain(
                workspace
                    .into_iter()
                    .chain(others)
                    .flat_map(|w| w.tab_order.iter().copied()),
            )
            .map(|id| format!("tab-{}", id.as_uuid()))
            .collect();
        let before = Before {
            workspace: shown,
            primary: browser.active_workspace_id,
            actives: browser
                .workspaces
                .iter()
                .map(|w| (w.id, w.active_tab_id))
                .collect(),
        };
        (preferred, before)
    };

    let ask_page = |tab: String| {
        let app = app.clone();
        async move { crate::system::page_close::may_close_with(&app, &tab, true).await }
    };
    let mut asked = BTreeSet::new();
    loop {
        let tabs: Vec<String> = ask_order(tab_labels(&app, &window), preferred.iter().cloned())
            .into_iter()
            .filter(|tab| !asked.contains(tab))
            .collect();
        if !tabs.is_empty() {
            asked.extend(tabs.iter().cloned());
            if !every_page_agrees(tabs, ask_page).await {
                return;
            }
            continue;
        }

        put_back(&app, &window, &before, &asked).await;
        if close_now(&app, &window, before.workspace, &asked).await != Some(false) {
            return;
        }
    }
}

/// Tears `window`'s pages down and destroys it in one main-thread step,
/// unless a tab opened since asking, back on the workspace it showed unless
/// another window took that. Returns `true` if it closed; `None` when it
/// could not try.
#[cfg(target_os = "macos")]
async fn close_now(
    app: &AppHandle,
    window: &str,
    shown: Option<WorkspaceId>,
    asked: &BTreeSet<String>,
) -> Option<bool> {
    let (closing, label, asked) = (app.clone(), window.to_owned(), asked.clone());
    let closed = crate::tabs::handover::on_main(app, move || {
        if tab_labels(&closing, &label)
            .iter()
            .any(|tab| !asked.contains(tab))
        {
            return false;
        }

        let state = closing.state::<crate::state::AppState>();
        let live = crate::chrome::multi_window::is_live(&closing);
        let back = shown
            .filter(|id| state.window_workspace(&label) != Some(*id))
            .filter(|id| state.window_for_workspace(*id, &live).is_none());
        if let Some(id) = back {
            state.set_window_workspace(&label, id);
        }

        crate::platform::webview_close::terminate_window_pages(&closing, &label);
        if let Some(win) = closing.get_window(&label) {
            if let Err(err) = win.destroy() {
                log::warn!("close window {label}: {err}");
            }
        }

        true
    })
    .await;
    match closed {
        Ok(closed) => Some(closed),
        Err(err) => {
            log::warn!("window {window} kept: {err}");
            None
        }
    }
}

/// Undoes what bringing pages forward changed, before the window goes.
#[cfg(target_os = "macos")]
async fn put_back(app: &AppHandle, window: &str, before: &Before, asked: &BTreeSet<String>) {
    let state = app.state::<crate::state::AppState>();
    let live = crate::chrome::multi_window::is_live(app);
    let mine: Vec<(WorkspaceId, Option<TabId>)> = before
        .actives
        .iter()
        .filter(|(id, _)| {
            state
                .window_for_workspace(*id, &live)
                .is_none_or(|w| w == window)
        })
        .copied()
        .collect();
    let primary = (window == crate::chrome::multi_window::MAIN_WINDOW).then_some(before.primary);
    let asked: BTreeSet<TabId> = asked
        .iter()
        .filter_map(|label| crate::tabs::busy::tab_of_label(label))
        .collect();
    let restore = |s: &BrowserState| restored(s, &mine, primary, &asked);

    let unchanged = restore(&*state.browser.lock().await).is_none();
    if unchanged {
        return;
    }

    let put =
        crate::commands::mutate_unit(app, &state, |s| Ok(restore(s).unwrap_or_else(|| s.clone())));
    if let Err(err) = put.await {
        log::warn!("tabs shown before {window} closed not restored: {err}");
    }
}

/// `s` with what [`put_back`] restores, skipping what no longer exists; `None`
/// when nothing changes.
#[cfg(target_os = "macos")]
fn restored(
    s: &BrowserState,
    mine: &[(WorkspaceId, Option<TabId>)],
    primary: Option<WorkspaceId>,
    asked: &BTreeSet<TabId>,
) -> Option<BrowserState> {
    let now: Vec<_> = s
        .workspaces
        .iter()
        .map(|w| (w.id, w.active_tab_id))
        .collect();
    let tabs = shown_again(mine, &now, |tab| asked.contains(&tab));
    let primary = primary
        .filter(|id| *id != s.active_workspace_id)
        .and_then(|id| s.with_active_workspace(id).ok());
    if tabs.is_empty() && primary.is_none() {
        return None;
    }
    let start = primary.unwrap_or_else(|| s.clone());
    Some(
        tabs.into_iter()
            .fold(start, |next, tab| next.with_active_tab(tab).unwrap_or(next)),
    )
}

/// The tab each workspace showed before, where one of `asked` took its place.
#[cfg(any(target_os = "macos", test))]
fn shown_again<W: PartialEq, T: PartialEq + Copy>(
    before: &[(W, Option<T>)],
    now: &[(W, Option<T>)],
    asked: impl Fn(T) -> bool,
) -> Vec<T> {
    before
        .iter()
        .filter_map(|(workspace, shown)| {
            let shown = (*shown)?;
            let (_, current) = now.iter().find(|(w, _)| w == workspace)?;
            let current = (*current)?;
            (current != shown && asked(current)).then_some(shown)
        })
        .collect()
}

/// Asks each tab in turn; the first that stays ends the asking.
#[cfg(any(target_os = "macos", test))]
async fn every_page_agrees<F, Fut>(tabs: Vec<String>, mut ask: F) -> bool
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for tab in tabs {
        if !ask(tab).await {
            return false;
        }
    }
    true
}

/// The window's tab labels in asking order: `preferred` first, the rest by
/// label.
#[cfg(any(target_os = "macos", test))]
fn ask_order(live: Vec<String>, preferred: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut rest: BTreeSet<String> = live.into_iter().collect();
    let mut order: Vec<String> = preferred
        .into_iter()
        .filter(|label| rest.remove(label))
        .collect();
    order.extend(rest);
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn tabs_ask_in_the_order_given() {
        let live = labels(&["tab-c", "tab-a", "tab-b"]);
        let order = ask_order(live, labels(&["tab-b", "tab-a", "tab-b", "tab-c"]));
        assert_eq!(order, labels(&["tab-b", "tab-a", "tab-c"]));
    }

    #[test]
    fn only_open_pages_ask_and_the_rest_follow_by_label() {
        let live = labels(&["tab-z", "tab-b", "tab-y"]);
        let order = ask_order(live, labels(&["tab-gone", "tab-b"]));
        assert_eq!(order, labels(&["tab-b", "tab-y", "tab-z"]));
    }

    #[tokio::test]
    async fn the_first_page_that_stays_keeps_the_window() {
        let asked = std::cell::RefCell::new(Vec::new());
        let ask = |tab: String| {
            let stays = tab == "tab-b";
            asked.borrow_mut().push(tab);
            async move { !stays }
        };
        assert!(!every_page_agrees(labels(&["tab-a", "tab-b", "tab-c"]), ask).await);
        assert_eq!(*asked.borrow(), labels(&["tab-a", "tab-b"]));

        let all = |_: String| async { true };
        assert!(every_page_agrees(labels(&["tab-a", "tab-b"]), all).await);
    }

    #[test]
    fn a_window_without_pages_asks_nothing() {
        assert!(ask_order(Vec::new(), labels(&["tab-a"])).is_empty());
    }

    #[test]
    fn each_workspace_gets_back_the_tab_a_page_that_asked_replaced() {
        let before = [
            (1, Some(10)),
            (2, Some(20)),
            (3, Some(30)),
            (4, None),
            (5, Some(50)),
        ];
        let now = [(1, Some(11)), (2, Some(21)), (3, Some(30)), (4, Some(41))];
        let asked = |tab| tab == 11 || tab == 30 || tab == 41;
        assert_eq!(shown_again(&before, &now, asked), [10]);
    }
}
