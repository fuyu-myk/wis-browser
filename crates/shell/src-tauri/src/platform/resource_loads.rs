//! The one resource-load delegate a tab's web view can have (macOS, WebKit
//! SPI): loads that send data go to [`crate::tabs::sending`], and failed loads
//! to the site panel's block count ([`crate::protection::page_blocks`]).

use std::cell::OnceCell;

use objc2_06::rc::Retained;
use objc2_06::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2_06::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSData, NSError, NSString, NSURL};

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WisResourceLoadDelegate"]
    struct LoadDelegate;

    unsafe impl NSObjectProtocol for LoadDelegate {}

    impl LoadDelegate {
        #[unsafe(method(webView:resourceLoad:didSendRequest:))]
        fn did_send(&self, webview: &AnyObject, load: &AnyObject, request: &AnyObject) {
            // SAFETY: WebKit passes the live load info on the main thread.
            let (method, kind): (Option<Retained<NSString>>, isize) =
                unsafe { (msg_send![load, originalHTTPMethod], msg_send![load, resourceType]) };
            if !method.is_some_and(|m| crate::tabs::sending::sends_data(&m.to_string(), kind)) {
                return;
            }
            let view: *const AnyObject = webview;
            // SAFETY: as above, with the live webview and request.
            let (id, body, label) = unsafe {
                let id: u64 = msg_send![load, resourceLoadID];
                let body: Option<Retained<NSData>> = msg_send![request, HTTPBody];
                (id, body.map(|b| b.length()), crate::platform::native_webview::label(view.cast()))
            };
            if let Some(label) = label {
                crate::tabs::sending::started(view as usize, id, &label, body);
            }
        }

        #[unsafe(method(webView:resourceLoad:didReceiveResponse:))]
        fn did_receive(&self, webview: &AnyObject, load: &AnyObject, _response: &AnyObject) {
            let view: *const AnyObject = webview;
            // SAFETY: WebKit passes the live load info on the main thread.
            let id: u64 = unsafe { msg_send![load, resourceLoadID] };
            crate::tabs::sending::replied(view as usize, id);
        }

        #[unsafe(method(webView:resourceLoad:didCompleteWithError:response:))]
        fn did_complete(
            &self,
            webview: &AnyObject,
            load: &AnyObject,
            error: Option<&NSError>,
            _response: Option<&AnyObject>,
        ) {
            let view: *const AnyObject = webview;
            // SAFETY: WebKit passes the live load info on the main thread.
            let id: u64 = unsafe { msg_send![load, resourceLoadID] };
            crate::tabs::sending::ended(view as usize, id);
            if error.is_none() {
                return;
            }
            // SAFETY: as above, with the live webview.
            let (label, url) = unsafe {
                let url: Option<Retained<NSURL>> = msg_send![load, originalURL];
                (
                    crate::platform::native_webview::label(view.cast()),
                    url.and_then(|u| u.absoluteString()),
                )
            };
            if let (Some(label), Some(url)) = (label, url) {
                crate::protection::page_blocks::record_failed_load(&label, &url.to_string());
            }
        }
    }
);

thread_local! {
    static DELEGATE: OnceCell<Retained<LoadDelegate>> = const { OnceCell::new() };
}

/// `_resourceLoadDelegate` is weak, so one delegate lives for the app.
///
/// # Safety
///
/// Main thread only; `webview` is a live `WKWebView`.
pub unsafe fn watch(webview: *mut std::ffi::c_void) {
    let (Some(webview), Some(mtm)) = (
        webview.cast::<AnyObject>().as_ref(),
        MainThreadMarker::new(),
    ) else {
        return;
    };
    // SAFETY: on the main thread with a live WKWebView; the SPI setter is
    // checked before it is sent.
    let supported: bool = msg_send![webview, respondsToSelector: sel!(_setResourceLoadDelegate:)];
    if !supported {
        return;
    }
    DELEGATE.with(|cell| {
        let delegate = cell.get_or_init(|| {
            let this = LoadDelegate::alloc(mtm).set_ivars(());
            msg_send![super(this), init]
        });
        let _: () = msg_send![webview, _setResourceLoadDelegate: &**delegate];
    });
}

/// # Safety
///
/// Main thread only; `webview` is a live `WKWebView`.
pub unsafe fn stop_watching(webview: *mut std::ffi::c_void) {
    let Some(webview) = webview.cast::<AnyObject>().as_ref() else {
        return;
    };
    // SAFETY: on the main thread with a live WKWebView; the SPI setter is
    // checked before it is sent.
    let supported: bool = msg_send![webview, respondsToSelector: sel!(_setResourceLoadDelegate:)];
    if supported {
        let none: *mut AnyObject = std::ptr::null_mut();
        let _: () = msg_send![webview, _setResourceLoadDelegate: none];
    }
}

#[cfg(test)]
mod tests {
    use objc2_06::runtime::AnyObject;
    use objc2_06::{class, sel, ClassType};
    use objc2_foundation::NSError;

    #[test]
    fn the_delegate_registers_webkit_s_methods() {
        super::LoadDelegate::class()
            .verify_sel::<(&AnyObject, &AnyObject, &AnyObject), ()>(
                sel!(webView:resourceLoad:didSendRequest:),
            )
            .unwrap();
        super::LoadDelegate::class()
            .verify_sel::<(&AnyObject, &AnyObject, &AnyObject), ()>(
                sel!(webView:resourceLoad:didReceiveResponse:),
            )
            .unwrap();
        super::LoadDelegate::class()
            .verify_sel::<(&AnyObject, &AnyObject, Option<&NSError>, Option<&AnyObject>), ()>(
                sel!(webView:resourceLoad:didCompleteWithError:response:),
            )
            .unwrap();
    }

    #[test]
    fn every_send_matches_its_method() {
        class!(WKWebView)
            .verify_sel::<(*mut AnyObject,), ()>(sel!(_setResourceLoadDelegate:))
            .unwrap();
        let info = class!(_WKResourceLoadInfo);
        info.verify_sel::<(), *mut AnyObject>(sel!(originalURL))
            .unwrap();
        info.verify_sel::<(), *mut AnyObject>(sel!(originalHTTPMethod))
            .unwrap();
        info.verify_sel::<(), isize>(sel!(resourceType)).unwrap();
        info.verify_sel::<(), u64>(sel!(resourceLoadID)).unwrap();
        class!(NSURLRequest)
            .verify_sel::<(), *mut AnyObject>(sel!(HTTPBody))
            .unwrap();
    }
}
