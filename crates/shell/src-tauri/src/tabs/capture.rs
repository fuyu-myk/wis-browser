//! Whether a tab's page is using the camera, microphone or screen (macOS).

use objc2_06::runtime::AnyObject;
use objc2_06::{msg_send, sel};

/// `WKMediaCaptureStateNone`; active and muted both mean a capture is on.
const NONE: isize = 0;

/// # Safety
///
/// Main thread only; `webview` is null or a live `WKWebView`.
pub unsafe fn capturing(webview: *mut std::ffi::c_void) -> bool {
    let Some(wk) = webview.cast::<AnyObject>().as_ref() else {
        return false;
    };
    let camera: isize = msg_send![wk, cameraCaptureState];
    let microphone: isize = msg_send![wk, microphoneCaptureState];
    let responds: bool = msg_send![wk, respondsToSelector: sel!(_displayCaptureState)];
    let screen: isize = if responds {
        msg_send![wk, _displayCaptureState]
    } else {
        NONE
    };
    [camera, microphone, screen]
        .iter()
        .any(|state| *state != NONE)
}

#[cfg(test)]
mod tests {
    use objc2_06::{class, sel};

    #[test]
    fn every_send_matches_its_method() {
        for sel in [
            sel!(cameraCaptureState),
            sel!(microphoneCaptureState),
            sel!(_displayCaptureState),
        ] {
            class!(WKWebView).verify_sel::<(), isize>(sel).unwrap();
        }
    }
}
