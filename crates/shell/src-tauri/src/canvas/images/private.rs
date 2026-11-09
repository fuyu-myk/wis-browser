//! Private workspaces' images, which stay in memory.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use wis_core::canvas::image::ImageBytes;
use wis_core::{WisResult, WorkspaceId};

use super::refused;

const MAX_PRIVATE_BYTES: usize = 256 * 1024 * 1024;

pub(super) struct Kept {
    pub(super) full: ImageBytes,
    pub(super) preview: Option<ImageBytes>,
}

impl Kept {
    fn weight(&self) -> usize {
        self.full.bytes.len() + self.preview.as_ref().map_or(0, |p| p.bytes.len())
    }
}

#[derive(Default)]
pub(super) struct PrivateImages {
    images: HashMap<(WorkspaceId, String), Arc<Kept>>,
    bytes: HashMap<WorkspaceId, usize>,
}

impl PrivateImages {
    pub(super) fn put(&mut self, workspace: WorkspaceId, id: &str, kept: Kept) -> WisResult<()> {
        let key = (workspace, id.to_owned());
        let had = match self.images.get(&key) {
            Some(have) if have.preview.is_some() || kept.preview.is_none() => return Ok(()),
            Some(have) => have.weight(),
            None => 0,
        };

        let held = self.bytes.entry(workspace).or_default();
        debug_assert!(
            had <= *held,
            "a workspace's total counts each of its images"
        );
        let next = held.saturating_sub(had) + kept.weight();
        if next > MAX_PRIVATE_BYTES {
            return Err(refused(
                "This private workspace is holding as many images as it can.",
            ));
        }

        *held = next;
        self.images.insert(key, Arc::new(kept));

        Ok(())
    }

    pub(super) fn get(&self, workspace: WorkspaceId, id: &str) -> Option<Arc<Kept>> {
        self.images.get(&(workspace, id.to_owned())).cloned()
    }

    pub(super) fn keep_only(&mut self, workspace: WorkspaceId, named: &HashSet<String>) {
        self.images
            .retain(|(owner, id), _| *owner != workspace || named.contains(id));
        let held: usize = self
            .images
            .iter()
            .filter(|((owner, _), _)| *owner == workspace)
            .map(|(_, kept)| kept.weight())
            .sum();
        if held == 0 {
            self.bytes.remove(&workspace);
        } else {
            self.bytes.insert(workspace, held);
        }
    }

    pub(super) fn release(&mut self, workspace: WorkspaceId) {
        self.images.retain(|(owner, _), _| *owner != workspace);
        self.bytes.remove(&workspace);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wis_core::canvas::image::ImageType;

    fn kept(size: usize) -> Kept {
        Kept {
            full: ImageBytes {
                kind: ImageType::Png,
                bytes: vec![0; size],
            },
            preview: None,
        }
    }

    #[test]
    fn each_private_workspace_has_its_own_cap_and_counts_an_image_once() {
        let mut memory = PrivateImages::default();
        let (ws, other) = (WorkspaceId::new(), WorkspaceId::new());
        memory.put(ws, "a", kept(MAX_PRIVATE_BYTES - 10)).unwrap();
        memory.put(ws, "a", kept(MAX_PRIVATE_BYTES - 10)).unwrap();
        assert!(memory.put(ws, "b", kept(11)).is_err());
        memory.put(ws, "c", kept(10)).unwrap();
        memory.put(other, "b", kept(11)).unwrap();
        memory.release(ws);
        assert_eq!(memory.bytes.get(&ws), None);
        assert!(memory.get(other, "b").is_some());
    }

    #[test]
    fn a_preview_joins_an_image_kept_without_one() {
        let mut memory = PrivateImages::default();
        let ws = WorkspaceId::new();
        memory.put(ws, "a", kept(10)).unwrap();
        let previewed = || Kept {
            preview: Some(ImageBytes {
                kind: ImageType::Png,
                bytes: vec![0; 4],
            }),
            ..kept(10)
        };
        memory.put(ws, "a", previewed()).unwrap();
        assert!(memory.get(ws, "a").unwrap().preview.is_some());
        assert_eq!(memory.bytes.get(&ws), Some(&14));

        memory.put(ws, "a", kept(10)).unwrap();
        assert!(
            memory.get(ws, "a").unwrap().preview.is_some(),
            "a later copy without one keeps it"
        );
        assert_eq!(memory.bytes.get(&ws), Some(&14));
    }

    #[test]
    fn keeping_only_named_images_frees_the_rest_of_that_workspace() {
        let mut memory = PrivateImages::default();
        let (ws, other) = (WorkspaceId::new(), WorkspaceId::new());
        memory.put(ws, "a", kept(10)).unwrap();
        memory.put(ws, "b", kept(20)).unwrap();
        memory.put(other, "b", kept(5)).unwrap();

        memory.keep_only(ws, &HashSet::from(["a".to_string()]));
        assert!(memory.get(ws, "a").is_some());
        assert!(memory.get(ws, "b").is_none());
        assert!(memory.get(other, "b").is_some());
        assert_eq!(memory.bytes.get(&ws), Some(&10));

        memory.keep_only(ws, &HashSet::new());
        assert_eq!(memory.bytes.get(&ws), None);
        assert_eq!(memory.bytes.get(&other), Some(&5));
    }
}
