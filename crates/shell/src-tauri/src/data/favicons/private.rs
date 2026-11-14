//! Private containers' favicons, which stay in memory.

use std::collections::{HashMap, VecDeque};

use wis_core::ContainerId;

/// What one private container may hold; the oldest icons go first.
const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Default)]
struct Held {
    icons: HashMap<String, Vec<u8>>,
    order: VecDeque<String>,
    bytes: usize,
}

#[derive(Default)]
pub(super) struct PrivateIcons {
    held: HashMap<ContainerId, Held>,
}

impl PrivateIcons {
    pub(super) fn put(&mut self, container: ContainerId, hash: &str, bytes: Vec<u8>) {
        if bytes.len() > MAX_BYTES {
            return;
        }
        let held = self.held.entry(container).or_default();
        if held.icons.contains_key(hash) {
            return;
        }
        while held.bytes + bytes.len() > MAX_BYTES {
            let Some(oldest) = held.order.pop_front() else {
                break;
            };
            if let Some(gone) = held.icons.remove(&oldest) {
                held.bytes -= gone.len();
            }
        }
        held.bytes += bytes.len();
        held.order.push_back(hash.to_owned());
        held.icons.insert(hash.to_owned(), bytes);
    }

    pub(super) fn has(&self, container: ContainerId, hash: &str) -> bool {
        self.held
            .get(&container)
            .is_some_and(|held| held.icons.contains_key(hash))
    }

    /// The icon `container` holds for `hash`.
    pub(super) fn find(&self, container: ContainerId, hash: &str) -> Option<Vec<u8>> {
        self.held
            .get(&container)
            .and_then(|held| held.icons.get(hash).cloned())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    pub(super) fn release(&mut self, container: ContainerId) {
        self.held.remove(&container);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_container_keeps_the_icons_it_fetched() {
        let (mine, other) = (ContainerId::new(), ContainerId::new());
        let mut icons = PrivateIcons::default();
        icons.put(mine, "abc", vec![1, 2, 3]);

        assert!(icons.has(mine, "abc"));
        assert!(!icons.has(other, "abc"), "each container fetches its own");
        assert_eq!(icons.find(mine, "abc"), Some(vec![1, 2, 3]));
        assert_eq!(icons.find(other, "abc"), None, "nor sees another's");
        assert_eq!(icons.find(mine, "def"), None);
    }

    #[test]
    fn the_oldest_icons_make_room_and_an_oversized_one_is_not_kept() {
        let container = ContainerId::new();
        let mut icons = PrivateIcons::default();
        let half = MAX_BYTES / 2;
        icons.put(container, "first", vec![0; half]);
        icons.put(container, "second", vec![0; half]);
        icons.put(container, "third", vec![0; 1]);

        assert!(!icons.has(container, "first"));
        assert!(icons.has(container, "second"));
        assert!(icons.has(container, "third"));

        icons.put(container, "huge", vec![0; MAX_BYTES + 1]);
        assert!(!icons.has(container, "huge"));
        assert!(icons.has(container, "third"), "nothing went for it");
    }

    #[test]
    fn an_icon_of_the_whole_budget_replaces_every_other() {
        let container = ContainerId::new();
        let mut icons = PrivateIcons::default();
        icons.put(container, "small", vec![0; 10]);
        icons.put(container, "full", vec![0; MAX_BYTES]);
        assert!(!icons.has(container, "small"));
        assert!(icons.has(container, "full"));
    }

    #[test]
    fn an_icon_is_kept_once() {
        let container = ContainerId::new();
        let mut icons = PrivateIcons::default();
        icons.put(container, "abc", vec![0; MAX_BYTES / 2]);
        icons.put(container, "abc", vec![0; MAX_BYTES / 2]);
        icons.put(container, "def", vec![0; MAX_BYTES / 2]);
        assert!(icons.has(container, "abc"), "the second put took no room");
    }

    #[test]
    fn a_released_container_holds_nothing() {
        let (gone, kept) = (ContainerId::new(), ContainerId::new());
        let mut icons = PrivateIcons::default();
        icons.put(gone, "abc", vec![1]);
        icons.put(kept, "def", vec![2]);
        icons.release(gone);

        assert_eq!(icons.find(gone, "abc"), None);
        assert_eq!(icons.find(kept, "def"), Some(vec![2]));
    }
}
