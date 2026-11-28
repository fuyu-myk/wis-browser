//! User data stored in or imported into the profile.

pub(crate) mod backup;
pub(crate) mod bookmarks;
pub(crate) mod browser_import;
pub(crate) mod container_data;
pub(crate) mod cookies;
pub(crate) mod downloads;
#[cfg(target_os = "macos")]
pub(crate) mod extension_storage;
pub(crate) mod favicons;
pub(crate) mod file_io;
#[cfg(target_os = "macos")]
pub(crate) mod kept_stores;
pub(crate) mod scene_files;
pub(crate) mod site_store;
pub(crate) mod suggest;
pub(crate) mod themes;
pub(crate) mod usage;
pub(crate) mod wallpapers;
pub(crate) mod weather;
