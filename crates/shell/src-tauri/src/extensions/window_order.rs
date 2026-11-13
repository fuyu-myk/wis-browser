//! The order of a container's extension windows, and which one WebKit was
//! told has focus.

use wis_core::WorkspaceId;

#[derive(Default)]
pub(super) struct WindowOrder {
    /// Front to back.
    order: Vec<WorkspaceId>,
    told: Option<WorkspaceId>,
}

impl WindowOrder {
    /// Adds a workspace's window, in front when its OS window has focus or it
    /// is the first. True when WebKit is to be told it has focus.
    pub fn open(&mut self, workspace: WorkspaceId, front: Option<WorkspaceId>) -> bool {
        if self.order.contains(&workspace) {
            return false;
        }
        if self.order.is_empty() || front == Some(workspace) {
            self.order.insert(0, workspace);
            self.told = Some(workspace);
            return true;
        }
        self.order.push(workspace);
        false
    }

    /// Brings a workspace's window to the front. True when WebKit is to be
    /// told it has focus.
    pub fn focus(&mut self, workspace: WorkspaceId) -> bool {
        let Some(at) = self.order.iter().position(|w| *w == workspace) else {
            return false;
        };
        self.order.remove(at);
        self.order.insert(0, workspace);
        self.told.replace(workspace) != Some(workspace)
    }

    pub fn close(&mut self, workspace: WorkspaceId) {
        self.order.retain(|w| *w != workspace);
        if self.told == Some(workspace) {
            self.told = None;
        }
    }

    pub fn front_to_back(&self) -> &[WorkspaceId] {
        &self.order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> [WorkspaceId; 3] {
        [WorkspaceId::new(), WorkspaceId::new(), WorkspaceId::new()]
    }

    #[test]
    fn the_first_window_and_the_focused_one_open_in_front() {
        let [a, b, c] = three();
        let mut order = WindowOrder::default();
        assert!(order.open(a, None), "the first");
        assert!(!order.open(b, Some(c)), "opened behind the focused window");
        assert!(order.open(c, Some(c)));
        assert_eq!(order.front_to_back(), [c, a, b]);
        assert!(!order.open(c, Some(c)), "already open");
    }

    #[test]
    fn webkit_is_told_only_of_a_change_of_focus() {
        let [a, b, _] = three();
        let mut order = WindowOrder::default();
        order.open(a, None);
        order.open(b, None);
        assert!(!order.focus(a), "already told");
        assert!(order.focus(b));
        assert_eq!(order.front_to_back(), [b, a]);
        assert!(!order.focus(WorkspaceId::new()), "not in this container");
    }

    #[test]
    fn closing_the_focused_window_lets_the_next_focus_through() {
        let [a, b, _] = three();
        let mut order = WindowOrder::default();
        order.open(a, None);
        order.open(b, None);
        order.close(a);
        assert_eq!(order.front_to_back(), [b]);
        assert!(order.focus(b), "WebKit was told of the closed window");
    }
}
