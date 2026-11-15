//! The window layout saved for the next launch: exactly the windows open at
//! quit, with the workspace the main window reopens on first.

use std::collections::HashMap;

use wis_core::{BrowserState, WorkspaceId};

use super::multi_window::MAIN_WINDOW;

/// The workspaces to save from the window bindings, main's first. A closed
/// main window keeps its place only while no other window is open. Once one
/// is, the next launch opens main on that window's workspace instead.
pub(crate) fn saved_layout(
    bound: &HashMap<String, WorkspaceId>,
    main_closed: bool,
) -> Vec<WorkspaceId> {
    let mut others: Vec<(&String, &WorkspaceId)> = bound
        .iter()
        .filter(|(label, _)| *label != MAIN_WINDOW)
        .collect();
    others.sort_by(|a, b| a.0.cmp(b.0));
    let main = bound
        .get(MAIN_WINDOW)
        .filter(|_| !main_closed || others.is_empty());
    main.into_iter()
        .chain(others.into_iter().map(|(_, id)| id))
        .copied()
        .collect()
}

/// The workspace the main window opens on at launch: the first saved one that
/// still exists and is not private. `None` keeps the persisted primary, as
/// does a list holding it.
pub(crate) fn relaunch_workspace(
    state: &BrowserState,
    saved: &[WorkspaceId],
) -> Option<WorkspaceId> {
    let opens = |id: &WorkspaceId| matches!(state.is_private(*id), Ok(false));
    if saved
        .iter()
        .any(|id| *id == state.active_workspace_id && opens(id))
    {
        return None;
    }
    saved.iter().copied().find(opens)
}

/// A window other than main closed, showing `closed`. Where closing the last
/// window quits the app, a closed main takes over its workspace, so the
/// window open at quit is the one that returns.
pub(crate) fn last_close(
    bound: &mut HashMap<String, WorkspaceId>,
    closed: Option<WorkspaceId>,
    main_closed: bool,
    quits_on_last_close: bool,
) {
    let alone = !bound.keys().any(|label| label != MAIN_WINDOW);
    if let (Some(id), true, true, true) = (closed, main_closed, quits_on_last_close, alone) {
        bound.insert(MAIN_WINDOW.to_string(), id);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use wis_core::{AccentColor, BrowserState};

    use super::{last_close, relaunch_workspace, saved_layout};

    fn bound(pairs: &[(&str, wis_core::WorkspaceId)]) -> HashMap<String, wis_core::WorkspaceId> {
        pairs
            .iter()
            .map(|(label, id)| ((*label).to_string(), *id))
            .collect()
    }

    fn three_workspaces() -> (BrowserState, [wis_core::WorkspaceId; 3]) {
        let state = BrowserState::new_with_defaults();
        let first = state.active_workspace_id;
        let (state, second) = state.with_new_workspace("Second".into(), AccentColor::Mint);
        let (state, third) = state.with_new_workspace("Third".into(), AccentColor::Rose);
        (state, [first, second.id, third.id])
    }

    #[test]
    fn main_s_workspace_leads_the_saved_layout_while_main_is_open() {
        let (_, [a, b, c]) = three_workspaces();
        let map = bound(&[("win-2", c), ("main", a), ("win-1", b)]);
        assert_eq!(saved_layout(&map, false), vec![a, b, c]);
    }

    #[test]
    fn a_closed_main_window_drops_out_while_another_window_is_open() {
        let (_, [a, b, c]) = three_workspaces();
        let map = bound(&[("win-2", c), ("main", a), ("win-1", b)]);
        assert_eq!(saved_layout(&map, true), vec![b, c]);
    }

    #[test]
    fn a_main_window_closed_last_keeps_its_workspace_for_the_next_launch() {
        let (_, [a, ..]) = three_workspaces();
        assert_eq!(saved_layout(&bound(&[("main", a)]), true), vec![a]);
    }

    #[test]
    fn main_relaunches_on_the_first_saved_workspace_that_still_exists() {
        let (state, [_, second, third]) = three_workspaces();
        let gone = state.with_workspace_removed(second).unwrap();
        assert_eq!(relaunch_workspace(&gone, &[second, third]), Some(third));
    }

    #[test]
    fn main_skips_private_saved_workspaces() {
        let (state, [_, second, _]) = three_workspaces();
        let (state, private) = state.with_new_private_workspace("P".into(), AccentColor::Ink);
        assert_eq!(
            relaunch_workspace(&state, &[private.id, second]),
            Some(second)
        );
    }

    #[test]
    fn closing_the_last_window_after_main_hands_main_its_workspace_where_that_quits() {
        let (_, [a, b, _]) = three_workspaces();
        let mut map = bound(&[("main", a)]);
        last_close(&mut map, Some(b), true, true);
        assert_eq!(saved_layout(&map, true), vec![b]);
    }

    #[test]
    fn where_closing_the_last_window_does_not_quit_main_keeps_its_workspace() {
        let (_, [a, b, _]) = three_workspaces();
        let mut map = bound(&[("main", a)]);
        last_close(&mut map, Some(b), true, false);
        assert_eq!(saved_layout(&map, true), vec![a]);
    }

    #[test]
    fn closing_one_of_several_windows_hands_main_nothing() {
        let (_, [a, b, c]) = three_workspaces();
        let mut map = bound(&[("main", a), ("win-2", c)]);
        last_close(&mut map, Some(b), true, true);
        assert_eq!(saved_layout(&map, true), vec![c]);
        let mut open = bound(&[("main", a)]);
        last_close(&mut open, Some(b), false, true);
        assert_eq!(saved_layout(&open, false), vec![a]);
    }

    #[test]
    fn main_keeps_its_own_workspace_when_an_older_build_saved_it_out_of_order() {
        let (state, [first, second, _]) = three_workspaces();
        assert_eq!(relaunch_workspace(&state, &[second, first]), None);
    }

    #[test]
    fn nothing_saved_leaves_the_persisted_primary() {
        let (state, _) = three_workspaces();
        assert_eq!(relaunch_workspace(&state, &[]), None);
    }
}
