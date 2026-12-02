//! Full webview teardown. `Webview::close` alone was observed to strand the
//! page's WebContent process, so every destroy path closes the page first
//! via the `_close` SPI, which makes WebKit exit the content process
//! deterministically.

/// Close a webview's WebKit page so its content process exits.
///
/// Called immediately before `Webview::close` on every destroy path. Ordering
/// holds without blocking: `with_webview` and `close` are dispatched FIFO onto
/// the same main-thread queue. No-op off macOS, where teardown already works.
#[cfg(target_os = "macos")]
pub fn terminate_page(webview: &tauri::Webview) {
    use objc2::{msg_send, sel};

    use tauri::Manager;

    let label = webview.label().to_string();
    let app = webview.app_handle().clone();
    let dispatched = webview.with_webview(move |w| {
        crate::extensions::tab_closed(&app, &label);
        crate::protection::page_blocks::forget(&label);
        crate::tabs::sending::forget(&label);
        crate::system::http_auth::forget(&app, &label);
        crate::system::page_dialogs::forget(&app, &label);
        crate::system::page_close::forget(&label);
        let wk = w.inner() as *mut objc2::runtime::AnyObject;
        if wk.is_null() {
            return;
        }

        // SAFETY: `wk` is the live WKWebView handed over by `with_webview` on
        // the main thread; `_close` is gated on `respondsToSelector`.
        unsafe {
            crate::platform::resource_loads::stop_watching(wk.cast());
            let responds: bool = msg_send![wk, respondsToSelector: sel!(_close)];
            if responds {
                let _: () = msg_send![wk, _close];
            }
        }
    });
    if let Err(err) = dispatched {
        log::warn!("terminate_page dispatch failed (content process will leak): {err}");
    }
}

/// Off macOS, where teardown already works, only per-webview state goes.
#[cfg(not(target_os = "macos"))]
pub fn terminate_page(webview: &tauri::Webview) {
    use tauri::Manager;

    let label = webview.label().to_string();
    let app = webview.app_handle().clone();
    let dispatched = webview.with_webview(move |_| {
        #[cfg(windows)]
        crate::protection::gpc::forget(&label);
        crate::system::http_auth::forget(&app, &label);
    });
    if let Err(err) = dispatched {
        log::debug!("terminate_page dispatch failed: {err}");
    }
}

/// Tear down every remote-content webview owned by `window_label` (tabs,
/// widget panels, peek, AI fetches). Runs on window close, where the OS
/// window otherwise drops its children without an explicit page close and
/// leaves the content-process exit to dealloc timing. Chrome and overlay
/// webviews are left alone: they are local app surfaces.
pub fn terminate_window_pages(app: &tauri::AppHandle, window_label: &str) {
    use tauri::Manager;

    for (label, wv) in app.webviews() {
        if wv.window().label() != window_label {
            continue;
        }

        if label.starts_with("tab-") {
            crate::canvas::dictation::forget(app, &label);
            crate::protection::uncloak::hidden(&app.state::<crate::state::AppState>(), &label);
        }
        if label.starts_with("tab-")
            || label.starts_with("widget-panel-")
            || label.starts_with("peek-page-")
            || label.starts_with("wis-fetch-")
        {
            terminate_page(&wv);
        }
    }
}
