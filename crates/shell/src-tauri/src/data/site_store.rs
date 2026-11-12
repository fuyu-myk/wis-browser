//! Where a container's site data lives. A workspace's own container shares the
//! workspace's id.

use wis_core::ContainerId;

/// The identifier wry and WebKit open a container's persistent store by.
pub(crate) fn store_identity(container: ContainerId) -> [u8; 16] {
    *container.as_uuid().as_bytes()
}

/// The container's extension storage.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn extension_store_identity(container: ContainerId) -> [u8; 16] {
    store_identity(container).map(|byte| byte ^ 0xa5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wis_core::WorkspaceId;

    const ID: u128 = 0x0123_4567_89ab_4def_8123_4567_89ab_cdef;

    #[test]
    fn a_workspace_s_own_container_opens_the_store_the_workspace_used() {
        let workspace = WorkspaceId::new();
        assert_eq!(
            store_identity(ContainerId::of_workspace(workspace)),
            *workspace.as_uuid().as_bytes()
        );
    }

    #[test]
    fn the_identifiers_never_change() {
        let container = ContainerId::from_uuid(uuid::Uuid::from_u128(ID));
        assert_eq!(store_identity(container), ID.to_be_bytes());
        assert_eq!(
            extension_store_identity(container),
            ID.to_be_bytes().map(|byte| byte ^ 0xa5)
        );
    }
}
