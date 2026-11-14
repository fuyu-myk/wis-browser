//! Containers isolate: a container owns its pages' site data, network route
//! and protection, and each workspace links to one.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ids::{ContainerId, WorkspaceId};
use crate::library::download::is_format_char;
use crate::privacy::policy::PrivacyMode;
use crate::workspaces::proxy::UpstreamProxy;

/// The longest a container's name may be.
pub const MAX_CONTAINER_NAME_CHARS: usize = 120;

/// A container name without control or hidden characters, trimmed and cut to
/// [`MAX_CONTAINER_NAME_CHARS`], or `None` when nothing is left.
pub fn clean_container_name(name: &str) -> Option<String> {
    let shown: String = name.chars().filter(|&c| !is_hidden(c)).collect();
    let cut: String = shown
        .trim_matches(is_edge)
        .chars()
        .take(MAX_CONTAINER_NAME_CHARS)
        .collect();
    let cut = cut.trim_end_matches(is_edge);
    cut.chars().any(|c| !is_tag(c)).then(|| cut.to_owned())
}

/// What a name never starts or ends with: white space, or a joiner with
/// nothing to join.
fn is_edge(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{200c}' | '\u{200d}')
}

fn is_tag(c: char) -> bool {
    matches!(c, '\u{e0020}'..='\u{e007f}')
}

/// A control, direction-changing or invisible character. The joiners and tag
/// characters that words and emoji need stay.
fn is_hidden(c: char) -> bool {
    c.is_control() || (is_format_char(c) && !matches!(c, '\u{200c}' | '\u{200d}') && !is_tag(c))
}

/// The built-in container every profile has.
pub const GLOBAL_CONTAINER_ID: ContainerId =
    ContainerId::from_uuid(Uuid::from_u128(0x4cb5fe05_8715_4617_877b_8487639a5b16));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerKind {
    /// Built in, never deleted.
    Global,
    Regular,
    /// In memory only, and never saved.
    Private,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Container {
    pub id: ContainerId,
    pub name: String,
    pub kind: ContainerKind,
    pub privacy_mode: PrivacyMode,
    /// `None` connects directly.
    #[serde(default)]
    pub upstream_proxy: Option<UpstreamProxy>,
    /// WebKit's Lockdown Mode for the container's pages (macOS 14+).
    #[serde(default)]
    pub lockdown: bool,
}

impl ContainerId {
    /// The id of the container a workspace made before containers was given
    /// (and of a private workspace's), so the site data stored under the
    /// workspace's id stays its container's.
    pub const fn of_workspace(workspace: WorkspaceId) -> Self {
        Self::from_uuid(*workspace.as_uuid())
    }
}

impl Container {
    pub fn global() -> Self {
        Self {
            id: GLOBAL_CONTAINER_ID,
            name: "Global".to_owned(),
            kind: ContainerKind::Global,
            privacy_mode: PrivacyMode::default(),
            upstream_proxy: None,
            lockdown: false,
        }
    }

    /// The container a private workspace gets, and one made before
    /// containers was given, under the workspace's id.
    pub fn own(workspace: WorkspaceId, name: &str, private: bool, mode: PrivacyMode) -> Self {
        Self {
            id: ContainerId::of_workspace(workspace),
            name: name.to_owned(),
            kind: if private {
                ContainerKind::Private
            } else {
                ContainerKind::Regular
            },
            privacy_mode: mode,
            upstream_proxy: None,
            lockdown: false,
        }
    }

    pub fn is_private(&self) -> bool {
        self.kind == ContainerKind::Private
    }

    pub fn with_name(&self, name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..self.clone()
        }
    }

    pub fn with_privacy_mode(&self, privacy_mode: PrivacyMode) -> Self {
        Self {
            privacy_mode,
            ..self.clone()
        }
    }

    pub fn with_upstream_proxy(&self, upstream_proxy: Option<UpstreamProxy>) -> Self {
        Self {
            upstream_proxy,
            ..self.clone()
        }
    }

    pub fn with_lockdown(&self, lockdown: bool) -> Self {
        Self {
            lockdown,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_s_own_container_keeps_its_id_and_so_its_site_data() {
        let workspace = WorkspaceId::new();
        let own = Container::own(workspace, "Work", false, PrivacyMode::Strict);
        assert_eq!(own.id.as_uuid(), workspace.as_uuid());
        assert_eq!(own.name, "Work");
        assert_eq!(own.kind, ContainerKind::Regular);
        assert_eq!(own.privacy_mode, PrivacyMode::Strict);
        assert_eq!((own.upstream_proxy, own.lockdown), (None, false));
    }

    #[test]
    fn a_private_workspace_s_container_is_private() {
        let own = Container::own(WorkspaceId::new(), "Private", true, PrivacyMode::Balanced);
        assert_eq!(own.kind, ContainerKind::Private);
        assert!(own.is_private());
        assert!(!Container::global().is_private());
    }

    #[test]
    fn a_container_name_loses_hidden_characters() {
        assert_eq!(
            clean_container_name(" \u{200b}Wo\u{202e}rk\u{7}\n ").as_deref(),
            Some("Work")
        );
        assert_eq!(clean_container_name("\u{feff}\u{2066} \u{0}"), None);
        let long = format!("{}\u{200b}yz", "x".repeat(MAX_CONTAINER_NAME_CHARS - 1));
        assert_eq!(
            clean_container_name(&long),
            Some(format!("{}y", "x".repeat(MAX_CONTAINER_NAME_CHARS - 1)))
        );
    }

    #[test]
    fn a_container_name_keeps_the_joiners_and_tags_text_and_emoji_use() {
        for name in [
            "\u{1f469}\u{200d}\u{1f4bb} Dev",
            "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f} Home",
            "\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}",
        ] {
            assert_eq!(clean_container_name(name).as_deref(), Some(name));
        }
        assert_eq!(clean_container_name("\u{200d} \u{e0067}"), None);
        let edged = clean_container_name("\u{200c}Work\u{200d} \u{200d}");
        assert_eq!(edged.as_deref(), Some("Work"));
    }

    #[test]
    fn the_global_container_has_one_fixed_id() {
        let global = Container::global();
        assert_eq!(global.id, GLOBAL_CONTAINER_ID);
        assert_eq!(global.kind, ContainerKind::Global);
        assert_eq!(global.privacy_mode, PrivacyMode::default());
        assert_eq!(
            GLOBAL_CONTAINER_ID.as_uuid().to_string(),
            "4cb5fe05-8715-4617-877b-8487639a5b16"
        );
    }
}
