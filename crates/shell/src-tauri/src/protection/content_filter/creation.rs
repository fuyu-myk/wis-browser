//! Rule lists added to a webview's configuration as it is created.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use wis_core::{PrivacyMode, WorkspaceId};

use super::RuleSpec;
use crate::state::AppState;

/// The lists a webview about to be created wants, then those its
/// configuration took.
#[derive(Default)]
struct Creations {
    marks: HashMap<String, Mark>,
}

enum Mark {
    Wanted(Vec<String>),
    Added(Vec<String>),
}

impl Creations {
    fn mark(&mut self, label: &str, identifiers: Vec<String>) {
        self.marks
            .insert(label.to_owned(), Mark::Wanted(identifiers));
    }

    /// For the configuration hook: the lists to add, once.
    fn wanted(&mut self, label: &str) -> Option<Vec<String>> {
        match self.marks.remove(label)? {
            Mark::Wanted(identifiers) => Some(identifiers),
            added @ Mark::Added(_) => {
                self.marks.insert(label.to_owned(), added);
                None
            }
        }
    }

    fn added(&mut self, label: &str, identifiers: Vec<String>) {
        self.marks
            .insert(label.to_owned(), Mark::Added(identifiers));
    }

    /// The lists the configuration took, none when the hook never ran.
    fn created(&mut self, label: &str) -> Vec<String> {
        match self.marks.remove(label) {
            Some(Mark::Added(identifiers)) => identifiers,
            _ => Vec::new(),
        }
    }

    /// Keeps a mark another creation of the label has used.
    fn abandon(&mut self, label: &str) {
        if matches!(self.marks.get(label), Some(Mark::Wanted(_))) {
            self.marks.remove(label);
        }
    }
}

static CREATIONS: LazyLock<Mutex<Creations>> = LazyLock::new(Default::default);

fn creations() -> MutexGuard<'static, Creations> {
    CREATIONS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The lists a workspace's tabs attach now.
pub async fn lists_for(state: &AppState, workspace: WorkspaceId) -> Vec<RuleSpec> {
    let (mode, local) = state
        .browser
        .lock()
        .await
        .container_of(workspace)
        .map_or((PrivacyMode::default(), false), |c| {
            (c.privacy_mode, crate::protection::local_block::applies(c))
        });
    state.rule_specs(mode, local)
}

pub fn same_lists(a: &[RuleSpec], b: &[RuleSpec]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.identifier == b.identifier)
}

/// Before creating the webview labelled `label`, after the creation's last
/// await.
pub fn mark(label: &str, specs: &[RuleSpec]) {
    let identifiers = specs.iter().map(|spec| spec.identifier.clone()).collect();
    creations().mark(label, identifiers);
}

/// The lists a webview's configuration took, and those still to attach.
pub struct Created {
    pub taken: Vec<RuleSpec>,
    pub late: Vec<RuleSpec>,
}

fn split(specs: &[RuleSpec], added: &[String]) -> Created {
    let (taken, late) = specs
        .iter()
        .cloned()
        .partition(|spec| added.contains(&spec.identifier));
    Created { taken, late }
}

/// After creating the webview.
pub fn created(label: &str, specs: &[RuleSpec]) -> Created {
    split(specs, &creations().created(label))
}

/// After failing to create it.
pub fn abandon(label: &str) {
    creations().abandon(label);
}

/// For the configuration hook: adds the marked lists that are compiled.
///
/// # Safety
///
/// Main thread only, with the `WKWebViewConfiguration` the webview is about to
/// be created from.
#[cfg(target_os = "macos")]
pub unsafe fn add(label: &str, config: *mut objc2::runtime::AnyObject) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    let Some(wanted) = creations().wanted(label) else {
        return;
    };
    let controller: *mut AnyObject = msg_send![config, userContentController];
    let added = if controller.is_null() {
        Vec::new()
    } else {
        wanted
            .into_iter()
            .filter(|identifier| {
                super::store::with_ready(identifier, |list| {
                    let _: () = msg_send![controller, addContentRuleList: list];
                })
            })
            .collect()
    };
    creations().added(label, added);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn lists_the_configuration_took_are_not_attached_again() {
        let mut creations = Creations::default();
        creations.mark("tab-1", ids(&["trackers", "notices"]));
        assert_eq!(
            creations.wanted("tab-1"),
            Some(ids(&["trackers", "notices"]))
        );
        creations.added("tab-1", ids(&["trackers"]));
        assert_eq!(creations.created("tab-1"), ids(&["trackers"]));
    }

    #[test]
    fn without_the_hook_every_list_attaches_after_creation() {
        let mut creations = Creations::default();
        creations.mark("tab-1", ids(&["trackers"]));
        assert!(creations.created("tab-1").is_empty());
    }

    #[test]
    fn a_mark_serves_one_creation() {
        let mut creations = Creations::default();
        creations.mark("tab-1", ids(&["trackers"]));
        assert!(creations.wanted("tab-1").is_some());
        assert_eq!(creations.wanted("tab-1"), None, "the hook adds them once");
        creations.added("tab-1", ids(&["trackers"]));
        creations.created("tab-1");
        assert_eq!(
            creations.wanted("tab-1"),
            None,
            "a later creation is unmarked"
        );
        assert!(creations.created("tab-1").is_empty());
    }

    /// A wrong message type aborts at runtime only.
    #[cfg(target_os = "macos")]
    #[test]
    fn every_send_matches_its_method() {
        use objc2::runtime::AnyObject;
        use objc2::{class, sel};

        type Obj = *mut AnyObject;
        class!(WKWebViewConfiguration)
            .verify_sel::<(), Obj>(sel!(userContentController))
            .unwrap();
        class!(WKUserContentController)
            .verify_sel::<(Obj,), ()>(sel!(addContentRuleList:))
            .unwrap();
    }

    #[test]
    fn an_unmarked_webview_takes_nothing() {
        let mut creations = Creations::default();
        assert_eq!(creations.wanted("overlay-main-find"), None);
        assert!(creations.created("overlay-main-find").is_empty());
    }

    #[test]
    fn a_failed_creation_leaves_a_mark_another_creation_used() {
        let mut creations = Creations::default();
        creations.mark("tab-1", ids(&["trackers"]));
        creations.abandon("tab-1");
        assert_eq!(creations.wanted("tab-1"), None);

        creations.mark("tab-1", ids(&["trackers"]));
        creations.wanted("tab-1");
        creations.added("tab-1", ids(&["trackers"]));
        creations.abandon("tab-1");
        assert_eq!(creations.created("tab-1"), ids(&["trackers"]));
    }

    fn spec(identifier: &str) -> RuleSpec {
        RuleSpec {
            identifier: identifier.to_owned(),
            ..super::super::local_spec().clone()
        }
    }

    #[test]
    fn lists_split_into_those_taken_at_creation_and_the_rest() {
        let specs = [spec("local"), spec("trackers"), spec("notices")];
        let Created { taken, late } = split(&specs, &ids(&["local", "notices"]));
        let names = |specs: &[RuleSpec]| -> Vec<String> {
            specs.iter().map(|spec| spec.identifier.clone()).collect()
        };
        assert_eq!(names(&taken), ids(&["local", "notices"]));
        assert_eq!(names(&late), ids(&["trackers"]));
    }

    #[test]
    fn lists_match_only_in_the_same_order() {
        let a = [spec("local"), spec("trackers")];
        assert!(same_lists(&a, &[spec("local"), spec("trackers")]));
        assert!(!same_lists(&a, &[spec("trackers")]));
        assert!(!same_lists(&a, &[spec("trackers"), spec("local")]));
    }
}
