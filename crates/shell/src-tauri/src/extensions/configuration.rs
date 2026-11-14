//! The store and configuration a container's extension controller is built
//! on. Main thread only.

use std::ffi::{c_char, CString, OsStr};
use std::path::{Component, Path, PathBuf};

use objc2_06::rc::Retained;
use objc2_06::runtime::AnyObject;
use objc2_06::{msg_send, sel, MainThreadMarker};
use objc2_foundation::{NSArray, NSObjectNSKeyValueCoding, NSString, NSUUID};
use objc2_web_kit::{WKWebExtensionControllerConfiguration, WKWebsiteDataStore};
use wis_core::ContainerId;

#[link(name = "Network", kind = "framework")]
extern "C" {
    fn nw_endpoint_create_host(hostname: *const c_char, port: *const c_char) -> *mut AnyObject;
    fn nw_proxy_config_create_http_connect(
        endpoint: *mut AnyObject,
        tls_options: *mut AnyObject,
    ) -> *mut AnyObject;
}

/// Routes the store through the container's proxy, so nothing an extension
/// fetches goes around it.
pub(super) unsafe fn route_through_proxy(store: &WKWebsiteDataStore, port: u16) -> bool {
    let Ok(port) = CString::new(port.to_string()) else {
        return false;
    };
    let endpoint = nw_endpoint_create_host(c"127.0.0.1".as_ptr(), port.as_ptr());
    let Some(endpoint) = Retained::<AnyObject>::from_raw(endpoint) else {
        return false;
    };
    let proxy = nw_proxy_config_create_http_connect(
        Retained::as_ptr(&endpoint).cast_mut(),
        std::ptr::null_mut(),
    );
    let Some(proxy) = Retained::<AnyObject>::from_raw(proxy) else {
        return false;
    };
    let proxies = NSArray::from_retained_slice(&[proxy]);
    store.setValue_forKey(Some(&proxies), &NSString::from_str("proxyConfigurations"));
    true
}

/// A saved container's controller configuration, keeping its extensions'
/// storage apart from its site data.
pub(super) fn persistent_configuration(
    container: ContainerId,
    mtm: MainThreadMarker,
) -> Retained<WKWebExtensionControllerConfiguration> {
    let identifier = crate::data::site_store::extension_store_identity(container);
    // SAFETY: a class factory with no preconditions, on the main thread.
    unsafe {
        WKWebExtensionControllerConfiguration::configurationWithIdentifier(
            &NSUUID::from_bytes(identifier),
            mtm,
        )
    }
}

/// Where WebKit keeps a saved container's extension storage; `None` when
/// this macOS has no extension controller. Main thread only.
pub(crate) fn storage_folder(
    container: ContainerId,
    mtm: MainThreadMarker,
) -> Result<Option<PathBuf>, String> {
    if !super::host::supported() {
        return Ok(None);
    }
    if super::host::saved_controller(container).is_some() {
        return Err("its extension controller is open".into());
    }

    let path = named_folder(&persistent_configuration(container, mtm))?;
    let identity = crate::data::site_store::extension_store_identity(container);
    if !is_storage_folder(&path, identity) {
        return Err("WebKit named an unexpected folder".into());
    }

    Ok(Some(path))
}

/// The folder WebKit keeps every saved container's extension storage in;
/// `None` when this macOS has no extension controller. Main thread only.
pub(crate) fn storage_root(mtm: MainThreadMarker) -> Result<Option<PathBuf>, String> {
    if !super::host::supported() {
        return Ok(None);
    }
    let global = wis_core::GLOBAL_CONTAINER_ID;
    let configuration = persistent_configuration(global, mtm);
    let folder = named_folder(&configuration)?;
    let identity = crate::data::site_store::extension_store_identity(global);
    if !is_storage_folder(&folder, identity) {
        return Err("WebKit named an unexpected folder".into());
    }
    Ok(folder.parent().map(Path::to_path_buf))
}

/// The folder WebKit names for `configuration`.
fn named_folder(configuration: &WKWebExtensionControllerConfiguration) -> Result<PathBuf, String> {
    // SAFETY: main thread. `_storageDirectoryPath` is WebKit SPI, sent only
    // when the object answers it, and gives a string or nil.
    let path: Option<Retained<NSString>> = unsafe {
        let answers: bool =
            msg_send![configuration, respondsToSelector: sel!(_storageDirectoryPath)];
        if !answers {
            return Err("WebKit does not name the folder".into());
        }
        msg_send![configuration, _storageDirectoryPath]
    };
    Ok(PathBuf::from(
        path.ok_or("WebKit named no folder")?.to_string(),
    ))
}

/// `.../WebExtensions/<IDENTITY>`, as WebKit names a controller's folder.
fn is_storage_folder(path: &Path, identity: [u8; 16]) -> bool {
    let named = uuid::Uuid::from_bytes(identity)
        .to_string()
        .to_ascii_uppercase();
    path.is_absolute()
        && path
            .components()
            .all(|part| matches!(part, Component::RootDir | Component::Normal(_)))
        && path.file_name() == Some(OsStr::new(&named))
        && path.parent().and_then(Path::file_name) == Some(OsStr::new("WebExtensions"))
}

#[cfg(test)]
mod tests {
    use objc2::runtime::AnyObject;
    use objc2::{class, sel};

    type Obj = *mut AnyObject;

    /// The proxy is set through key-value coding, which the typed bindings
    /// do not cover. A wrong message type aborts at runtime only.
    #[test]
    fn the_proxy_send_matches_its_method() {
        class!(WKWebsiteDataStore)
            .verify_sel::<(Obj, Obj), ()>(sel!(setValue:forKey:))
            .unwrap();
    }

    #[test]
    fn the_storage_folder_send_matches_its_method() {
        let Some(class) = objc2::runtime::AnyClass::get("WKWebExtensionControllerConfiguration")
        else {
            return;
        };
        class
            .verify_sel::<(), Obj>(sel!(_storageDirectoryPath))
            .unwrap();
    }

    #[test]
    fn only_a_webkit_extensions_folder_named_for_the_container_is_taken() {
        use std::path::Path;

        let identity: [u8; 16] = std::array::from_fn(|i| i as u8);
        let named = "00010203-0405-0607-0809-0A0B0C0D0E0F";
        let folder = format!("/Users/me/Library/WebKit/app.myk.wis/WebExtensions/{named}");
        assert!(super::is_storage_folder(Path::new(&folder), identity));
        for other in [
            format!("/Users/me/Library/WebKit/app.myk.wis/WebsiteData/{named}"),
            format!("/Users/me/Library/WebKit/app.myk.wis/WebExtensions/../WebExtensions/{named}"),
            format!(
                "/Users/me/Library/WebKit/app.myk.wis/WebExtensions/{}",
                named.to_lowercase()
            ),
            "/Users/me/Library/WebKit/app.myk.wis/WebExtensions/Default".to_owned(),
            "/Users/me/Library/WebKit/app.myk.wis/WebExtensions".to_owned(),
            format!("WebExtensions/{named}"),
            "/".to_owned(),
        ] {
            assert!(
                !super::is_storage_folder(Path::new(&other), identity),
                "{other}"
            );
        }
    }
}
