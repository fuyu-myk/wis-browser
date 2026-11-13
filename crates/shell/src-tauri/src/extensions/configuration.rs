//! The store and configuration a container's extension controller is built
//! on. Main thread only.

use std::ffi::{c_char, CString};

use objc2_06::rc::Retained;
use objc2_06::runtime::AnyObject;
use objc2_06::MainThreadMarker;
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

/// The container's store, as wry opens it for `data_store_identifier`.
pub(super) fn container_store(
    container: ContainerId,
    mtm: MainThreadMarker,
) -> Retained<WKWebsiteDataStore> {
    let id = NSUUID::from_bytes(crate::data::site_store::store_identity(container));
    // SAFETY: a class factory with no preconditions (macOS 14+), on the main thread.
    unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&id, mtm) }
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
}
