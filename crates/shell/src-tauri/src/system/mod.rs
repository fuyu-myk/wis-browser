//! OS services and dialogs: the default browser, other apps, the clipboard, files, idle and memory.

pub(crate) mod app_launch;
pub(crate) mod clipboard;
pub(crate) mod default_browser;
pub(crate) mod external;
pub(crate) mod fatal_dialog;
pub(crate) mod held_files;
pub(crate) mod http_auth;
pub(crate) mod idle;
pub(crate) mod memory;
pub(crate) mod page_close;
pub(crate) mod page_dialogs;
pub(crate) mod panels;
pub(crate) mod proxy_idle;
pub(crate) mod updates;
pub(crate) mod wake;
#[cfg(windows)]
pub(crate) mod win_default_browser;
