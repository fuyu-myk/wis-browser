//! A private workspace belongs to the last window that showed it, which holds
//! its pages, and ends when that window closes.

use std::collections::HashMap;

use wis_core::{BrowserState, WorkspaceId};

/// The window each workspace was last switched away from in, while no other
/// window has shown since.
#[derive(Debug, Default)]
pub(crate) struct LeftBehind {
    by: HashMap<WorkspaceId, String>,
}

impl LeftBehind {
    /// `window` went from showing `from` to showing `to`.
    pub(crate) fn switched(&mut self, window: &str, from: Option<WorkspaceId>, to: WorkspaceId) {
        self.by.remove(&to);
        if let Some(from) = from.filter(|from| *from != to) {
            self.by.insert(from, window.to_owned());
        }
    }

    /// Forgets what `window` was left holding, and returns it.
    pub(crate) fn take_window(&mut self, window: &str) -> Vec<WorkspaceId> {
        let held = self
            .by
            .iter()
            .filter(|(_, holder)| holder.as_str() == window)
            .map(|(workspace, _)| *workspace)
            .collect();
        self.by.retain(|_, holder| holder.as_str() != window);
        held
    }

    pub(crate) fn forget(&mut self, workspace: WorkspaceId) {
        self.by.remove(&workspace);
    }
}

/// The private workspaces a closed window ends: the one it showed and those
/// it was left holding, unless a window still shows them.
pub(crate) fn ending(
    browser: &BrowserState,
    showed: Option<WorkspaceId>,
    held: &[WorkspaceId],
    shown: &[WorkspaceId],
) -> Vec<WorkspaceId> {
    let mut ending = Vec::new();
    for workspace in showed.into_iter().chain(held.iter().copied()) {
        let lasts = shown.contains(&workspace) || ending.contains(&workspace);
        if !lasts && matches!(browser.is_private(workspace), Ok(true)) {
            ending.push(workspace);
        }
    }
    ending
}

#[cfg(test)]
mod tests {
    use wis_core::AccentColor;

    use super::*;

    fn with_private() -> (BrowserState, WorkspaceId, WorkspaceId) {
        let state = BrowserState::new_with_defaults();
        let regular = state.workspaces[0].id;
        let (state, private) = state.with_new_private_workspace("Private".into(), AccentColor::Ink);
        (state, regular, private.id)
    }

    #[test]
    fn a_window_is_left_holding_the_workspace_it_switched_away_from() {
        let (a, b) = (WorkspaceId::new(), WorkspaceId::new());
        let mut left = LeftBehind::default();
        left.switched("main", None, a);
        assert!(
            left.take_window("main").is_empty(),
            "a first binding leaves nothing"
        );

        left.switched("main", Some(a), b);
        left.switched("main", Some(b), b);
        assert_eq!(left.take_window("main"), [a]);
        assert!(left.take_window("main").is_empty(), "taken once");
    }

    #[test]
    fn the_last_window_to_switch_away_holds_it() {
        let (a, b) = (WorkspaceId::new(), WorkspaceId::new());
        let mut left = LeftBehind::default();
        left.switched("main", Some(a), b);
        left.switched("win-2", Some(a), b);
        assert!(left.take_window("main").is_empty());
        assert_eq!(left.take_window("win-2"), [a]);
    }

    #[test]
    fn the_window_that_shows_it_last_holds_it() {
        let (private, regular) = (WorkspaceId::new(), WorkspaceId::new());
        let mut left = LeftBehind::default();
        left.switched("main", Some(private), regular);
        left.switched("win-2", Some(regular), private);
        assert!(
            left.take_window("main").is_empty(),
            "showing it in win-2 took it from main"
        );

        left.switched("win-2", Some(private), regular);
        assert_eq!(left.take_window("win-2"), [private]);
    }

    #[test]
    fn a_forgotten_workspace_is_held_by_no_window() {
        let (a, b) = (WorkspaceId::new(), WorkspaceId::new());
        let mut left = LeftBehind::default();
        left.switched("main", Some(a), b);
        left.forget(a);
        assert!(left.take_window("main").is_empty());
    }

    #[test]
    fn a_closed_window_ends_the_private_workspace_it_showed_or_held() {
        let (state, regular, private) = with_private();
        assert_eq!(ending(&state, Some(private), &[], &[]), [private]);
        assert_eq!(ending(&state, Some(regular), &[private], &[]), [private]);
        assert_eq!(
            ending(&state, Some(private), &[private], &[]),
            [private],
            "once"
        );
    }

    #[test]
    fn it_never_ends_a_regular_workspace_or_one_another_window_shows() {
        let (state, regular, private) = with_private();
        assert!(ending(&state, Some(regular), &[regular], &[]).is_empty());
        assert!(ending(&state, None, &[private], &[private]).is_empty());
        assert!(ending(&state, Some(WorkspaceId::new()), &[], &[]).is_empty());
    }
}
