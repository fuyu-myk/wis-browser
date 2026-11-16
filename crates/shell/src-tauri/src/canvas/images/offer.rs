//! What the last canvas copy offered: the images a paste in another workspace
//! may take from the copying one. A page names only its own workspace's
//! images, so none reaches another workspace unless a copy offered it.

use std::collections::HashSet;

use crate::canvas::store::CanvasTab;

pub(super) struct Offer {
    pub(super) from: CanvasTab,
    ids: HashSet<String>,
}

impl Offer {
    pub(super) fn new(from: CanvasTab, ids: Vec<String>) -> Self {
        Self {
            from,
            ids: ids.into_iter().collect(),
        }
    }

    /// The asked-for images `to` may take: offered, each once, and none to
    /// the workspace that already holds them.
    pub(super) fn wanted(&self, to: CanvasTab, asked: &[String]) -> Vec<String> {
        if to.workspace == self.from.workspace {
            return Vec::new();
        }
        let mut seen = HashSet::new();
        asked
            .iter()
            .filter(|id| self.ids.contains(*id) && seen.insert(id.as_str()))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wis_core::WorkspaceId;

    fn tab() -> CanvasTab {
        CanvasTab {
            workspace: WorkspaceId::new(),
            private: false,
        }
    }

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|&n| n.to_owned()).collect()
    }

    #[test]
    fn a_paste_takes_only_offered_images_each_once() {
        let offer = Offer::new(tab(), ids(&["a", "b"]));
        assert_eq!(
            offer.wanted(tab(), &ids(&["b", "c", "b", "a"])),
            ids(&["b", "a"])
        );
    }

    #[test]
    fn a_paste_in_the_copying_workspace_takes_nothing() {
        let from = tab();
        let offer = Offer::new(from, ids(&["a"]));
        let other_tab = CanvasTab {
            private: true,
            ..from
        };
        assert!(offer.wanted(from, &ids(&["a"])).is_empty());
        assert!(offer.wanted(other_tab, &ids(&["a"])).is_empty());
    }
}
