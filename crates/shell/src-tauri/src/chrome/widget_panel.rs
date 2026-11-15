//! Quick-launch widget panels: per-widget child webviews floated above the
//! tab webviews.
//!
//! Each opened widget gets its own panel webview (`widget-panel-<id>`), so
//! switching widgets is a hide/show of already-loaded pages rather than a
//! navigation: instant, and every widget keeps its own in-page state. The
//! frontend keeps the pool small (LRU cap + tab-sleep idle destroy).
//!
//! A panel shares the active workspace's data store (so logins persist like a
//! tab's would) and routes through the workspace proxy; a private
//! workspace gets an incognito panel instead. Like tab webviews it holds no
//! Tauri capability, so the page can never call a command. The chrome owns
//! open / bounds / close; dismissal-on-outside-interaction is wired
//! frontend-side, as are the guardrails (hard-destroy on workspace switch,
//! destroy outright in private workspaces, idle destroy).

use serde::Serialize;
use tauri::webview::{PageLoadEvent, PageLoadPayload, WebviewBuilder};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl};
use url::Url;
use wis_core::{WisError, WisResult};

use crate::state::AppState;

/// Label prefix of widget panel webviews; the suffix is the widget's id.
const WIDGET_PANEL_PREFIX: &str = "widget-panel-";

/// Serializes panel webview creation across all windows (see the guard in
/// [`open_widget_panel`]).
static PANEL_CREATE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Broadcast whenever a panel webview is created or destroyed (not on
/// hide/show), so the settings page can refresh its live-panel readout.
const WIDGET_PANELS_CHANGED_EVENT: &str = "widget-panels-changed";

/// Panel webview -> chrome: the panel's committed URL on each main-frame
/// navigation, so the header bar can show the widget's current host.
const WPANEL_NAV_EVENT: &str = "wis-wpanel-nav";

/// Delay before a freshly-created (about:blank) panel loads its real page, so
/// the heavy first paint lands after the entrance slide. Matches the chrome's
/// `PANEL_ANIM_MS` (features/widgets/panelGeometry.ts).
const WIDGET_ENTRANCE_MS: u64 = 220;

#[derive(Clone, Serialize)]
struct WPanelNavPayload {
    id: String,
    url: String,
    /// The window holding the panel, whose chrome caches its URL.
    window: String,
}

fn notify_panels_changed(app: &AppHandle) {
    if let Err(err) = app.emit(WIDGET_PANELS_CHANGED_EVENT, ()) {
        log::warn!("emit {WIDGET_PANELS_CHANGED_EVENT} failed: {err}");
    }
}

/// Re-promote `window_label`'s live widget panels to the top of that window's
/// subview stack. Tab webviews are created lazily (sleep-wake, splits, layout
/// changes) and each `add_child` lands on top of everything, so panel
/// stacking must be restored whenever a tab webview is created and whenever
/// a panel is shown (a hidden panel keeps its stale position). Callers
/// re-promote overlays afterwards, preserving tabs < panels < overlays.
///
/// **Scoped to one window**: subview order is per `NSWindow`, and reaching into
/// another window's (possibly still-loading) panel views off that window's flow.
pub fn promote_panels_to_front(app: &AppHandle, window_label: &str) {
    #[cfg(target_os = "macos")]
    {
        use objc2::msg_send;
        use objc2::runtime::AnyObject;

        let prefix = panel_prefix(window_label);
        let panels: Vec<_> = app
            .webviews()
            .iter()
            .filter(|(label, _)| label.starts_with(&prefix))
            .map(|(_, wv)| wv.clone())
            .collect();

        for wv in panels {
            let _ = wv.with_webview(|w| unsafe {
                let view: *mut AnyObject = w.inner() as *mut AnyObject;
                if view.is_null() {
                    return;
                }
                let superview: *mut AnyObject = msg_send![view, superview];
                if superview.is_null() {
                    return;
                }
                let _: () = msg_send![superview, addSubview: view];
            });
        }
    }

    #[cfg(windows)]
    {
        let prefix = panel_prefix(window_label);
        let panels: Vec<_> = app
            .webviews()
            .iter()
            .filter(|(label, _)| label.starts_with(&prefix))
            .map(|(_, wv)| wv.clone())
            .collect();

        for wv in panels {
            crate::platform::win_webview2::promote_to_front(&wv);
        }
    }

    // Re-raise each panel's GdkWindow.
    #[cfg(target_os = "linux")]
    {
        let prefix = panel_prefix(window_label);
        let panels: Vec<_> = app
            .webviews()
            .iter()
            .filter(|(label, _)| label.starts_with(&prefix))
            .map(|(_, wv)| wv.clone())
            .collect();

        for wv in panels {
            let _ = wv.with_webview(|w| {
                use gtk::prelude::WidgetExt;

                if let Some(window) = w.inner().window() {
                    window.raise();
                }
            });
        }
    }

    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    {
        let _ = (app, window_label);
    }
}

/// Per-window label prefix: `widget-panel-<window>-`. Scoping by window keeps
/// each OS window's panels distinct (one workspace per window).
fn panel_prefix(window_label: &str) -> String {
    format!("{WIDGET_PANEL_PREFIX}{window_label}-")
}

/// Validate the frontend-supplied widget id before it becomes part of a
/// webview label (UUIDs in practice; reject anything else), then build the
/// per-window panel label.
fn panel_label(window_label: &str, id: &str) -> WisResult<String> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid {
        return Err(WisError::InvalidInput {
            message: format!("invalid widget panel id: {id:?}"),
        });
    }

    Ok(format!("{}{id}", panel_prefix(window_label)))
}

/// Apply the panel's rounded grey backing to its WKWebView.
#[cfg(target_os = "macos")]
fn apply_panel_surface<R: tauri::Runtime>(
    webview: &tauri::webview::Webview<R>,
    dark: bool,
    done: Option<std::sync::mpsc::Sender<()>>,
) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    let _ = webview.with_webview(move |w| unsafe {
        let signal = || {
            if let Some(tx) = &done {
                let _ = tx.send(());
            }
        };
        let view: *mut AnyObject = w.inner() as *mut AnyObject;
        if view.is_null() {
            signal();
            return;
        }

        let _: () = msg_send![view, setWantsLayer: true];
        let layer: *mut AnyObject = msg_send![view, layer];
        if layer.is_null() {
            signal();
            return;
        }

        let _: () = msg_send![layer, setCornerRadius: 12.0_f64];
        let mask: usize = (1 << 2) | (1 << 3);
        let _: () = msg_send![layer, setMaskedCorners: mask];
        let _: () = msg_send![layer, setMasksToBounds: true];

        // Mirrors --surface-raised in tokens.css.
        let key_c = std::ffi::CString::new("drawsBackground").expect("no NUL");
        let key: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: key_c.as_ptr()];
        let no_value: *mut AnyObject = msg_send![class!(NSNumber), numberWithBool: false];
        let _: () = msg_send![view, setValue: no_value, forKey: key];

        let (r, g, b) = if dark {
            (0.255_f64, 0.255_f64, 0.298_f64) // #41414C
        } else {
            (0.980_f64, 0.980_f64, 0.976_f64) // #FAFAF9
        };
        let surface: *mut AnyObject = msg_send![
            class!(NSColor),
            colorWithSRGBRed: r, green: g, blue: b, alpha: 1.0_f64
        ];
        if !surface.is_null() {
            #[repr(transparent)]
            #[derive(Clone, Copy)]
            struct CGColorRef(*const std::ffi::c_void);

            unsafe impl objc2::encode::Encode for CGColorRef {
                const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Pointer(
                    &objc2::encode::Encoding::Struct("CGColor", &[]),
                );
            }
            let cg: CGColorRef = msg_send![surface, CGColor];
            if !cg.0.is_null() {
                let _: () = msg_send![layer, setBackgroundColor: cg];

                #[repr(C)]
                #[derive(Clone, Copy)]
                struct CGPoint {
                    x: f64,
                    y: f64,
                }

                #[repr(C)]
                #[derive(Clone, Copy)]
                struct CGSize {
                    width: f64,
                    height: f64,
                }

                #[repr(C)]
                #[derive(Clone, Copy)]
                struct CGRect {
                    origin: CGPoint,
                    size: CGSize,
                }

                unsafe impl objc2::encode::Encode for CGPoint {
                    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct(
                        "CGPoint",
                        &[
                            <f64 as objc2::encode::Encode>::ENCODING,
                            <f64 as objc2::encode::Encode>::ENCODING,
                        ],
                    );
                }

                unsafe impl objc2::encode::Encode for CGSize {
                    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct(
                        "CGSize",
                        &[
                            <f64 as objc2::encode::Encode>::ENCODING,
                            <f64 as objc2::encode::Encode>::ENCODING,
                        ],
                    );
                }

                unsafe impl objc2::encode::Encode for CGRect {
                    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct(
                        "CGRect",
                        &[
                            <CGPoint as objc2::encode::Encode>::ENCODING,
                            <CGSize as objc2::encode::Encode>::ENCODING,
                        ],
                    );
                }

                let big = CGRect {
                    origin: CGPoint { x: 0.0, y: 0.0 },
                    size: CGSize {
                        width: 100_000.0,
                        height: 100_000.0,
                    },
                };
                let bg_layer: *mut AnyObject = msg_send![class!(CALayer), layer];
                if !bg_layer.is_null() {
                    let _: () = msg_send![bg_layer, setBackgroundColor: cg];
                    let _: () = msg_send![bg_layer, setFrame: big];
                    let _: () = msg_send![layer, insertSublayer: bg_layer, atIndex: 0_u32];
                }
            }
            let _: () = msg_send![view, setUnderPageBackgroundColor: surface];
        }
        signal();
    });
}

#[cfg(not(target_os = "macos"))]
fn apply_panel_surface<R: tauri::Runtime>(
    _webview: &tauri::webview::Webview<R>,
    _dark: bool,
    done: Option<std::sync::mpsc::Sender<()>>,
) {
    if let Some(tx) = done {
        let _ = tx.send(());
    }
}

/// Open widget `id`'s panel at `url` with the given rect. If that panel is
/// already live (visible or hidden) it is revealed, navigating only if needed.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn open_widget_panel(
    app: AppHandle,
    window: tauri::Window,
    state: State<'_, AppState>,
    id: String,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    dark: bool,
) -> WisResult<()> {
    let label = panel_label(window.label(), &id)?;
    let parsed = Url::parse(&url).map_err(|_| WisError::InvalidUrl { url: url.clone() })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(WisError::InvalidInput {
            message: format!("widget panel refuses non-web URL: {}", parsed.scheme()),
        });
    }

    // Already live: just reveal it (state kept; no reload).
    if app.webviews().contains_key(&label) {
        let shown = show_widget_panel(window.clone(), id, x, y, width, height).await?;
        debug_assert!(shown);
        return Ok(());
    }

    // One native creation at a time: WebView2 environment creation pumps the
    // Win32 message queue while the runtime holds a non-reentrant web-context
    // lock, so overlapping creations from rapid opens can deadlock silently.
    let _create_guard = PANEL_CREATE_LOCK.lock().await;
    // Re-check: a queued concurrent open may have created this panel already.
    if app.webviews().contains_key(&label) {
        if !show_widget_panel(window.clone(), id, x, y, width, height).await? {
            log::warn!("widget panel {label} closed while a queued open waited");
        }

        return Ok(());
    }

    let (
        container_id,
        private,
        privacy_mode,
        local_off,
        proxied,
        user_agent,
        fraud_warning,
        media_extensions,
        global_privacy_control,
    ) = {
        let browser = state.browser.lock().await;
        // One workspace per window: the panel belongs to the calling window's
        // workspace (its data store, proxy, privacy mode).
        let ws_id = state
            .window_workspace(window.label())
            .unwrap_or(browser.active_workspace_id);
        let container = browser.container_of(ws_id)?;
        let user_agent = wis_core::ua_for_host(
            wis_core::sites::domain::site_url(&parsed)
                .as_deref()
                .and_then(url::Url::host_str)
                .unwrap_or_default(),
            &browser.settings.ua_site_overrides,
            &browser.settings.user_agent_profile,
            wis_core::UaPlatform::host(),
        );

        (
            container.id,
            container.is_private(),
            container.privacy_mode,
            crate::protection::local_block::applies(container),
            container.upstream_proxy.is_some(),
            user_agent,
            browser.settings.fraud_warning_enabled,
            browser.settings.media_extensions_enabled,
            browser.settings.global_privacy_control,
        )
    };

    #[cfg(target_os = "macos")]
    let _ = proxied;
    let proxy_port = state
        .ensure_container_proxy(container_id)
        .await
        .map_err(wis_core::WisError::from)?;
    let proxy_url = format!("http://127.0.0.1:{proxy_port}")
        .parse::<Url>()
        .expect("loopback proxy URL is valid");

    // Start at about:blank so the panel slides in idle; the real page is loaded
    // after the entrance.
    let blank = Url::parse("about:blank").expect("about:blank is a valid URL");
    let mut builder = WebviewBuilder::new(&label, WebviewUrl::External(blank))
        .initialization_script(tauri_runtime_wry::SKIP_TAURI_SCRIPTS)
        .focused(true)
        .disable_drag_drop_handler()
        .proxy_url(proxy_url);

    // macOS and Linux install the link scripts in Wis's own script world instead.
    #[cfg(windows)]
    {
        let token = crate::platform::win_dispatch::token(&label);
        let privately =
            |source: &str| crate::platform::win_dispatch::private_script(&token, source, &[]);
        builder = builder
            .initialization_script(privately(crate::pages::link_open::page_script()))
            .initialization_script(privately(crate::pages::link_open::panel_page_script()));
    }
    builder = builder.initialization_script_for_all_frames(crate::protection::gpc::page_script(
        global_privacy_control,
    ));

    // Fluent overlay scrollbars; WebView2 only.
    #[cfg(windows)]
    {
        builder = builder
            .scroll_bar_style(tauri::webview::ScrollBarStyle::FluentOverlay)
            .initialization_script(crate::platform::win_dispatch::SHIM_SCRIPT);
    }

    // This machine out of reach behind Tor or SOCKS on macOS, and custom-scheme
    // navigations app handoff.
    {
        let app_for_nav = app.clone();
        let label_for_nav = label.clone();
        let window_for_nav = window.label().to_string();
        builder = builder.on_navigation(move |url| {
            if local_off
                && crate::protection::local_block::refuses(&app_for_nav, &window_for_nav, url)
            {
                return false;
            }
            if crate::system::app_launch::should_intercept(url) {
                crate::system::app_launch::intake_from_webview(
                    &app_for_nav,
                    label_for_nav.clone(),
                    url.clone(),
                );

                return false;
            }
            #[cfg(windows)]
            crate::protection::uncloak::opening_page(
                &app_for_nav.state(),
                &label_for_nav,
                url.as_str(),
            );

            true
        });
    }

    if let Some(ua) = &user_agent {
        builder = builder.user_agent(ua);
    }
    if private {
        #[cfg(target_os = "macos")]
        {
            builder =
                crate::protection::private_store::with_container_store(&app, container_id, builder)
                    .await?;
        }

        #[cfg(not(target_os = "macos"))]
        {
            builder = builder.incognito(true).data_directory(
                crate::commands::ephemeral_webview_data_dir(&app, container_id, proxied),
            );
        }
    } else {
        state
            .restored_cookies
            .once(container_id, || {
                crate::data::cookies::restore_session_cookies(&app, container_id)
            })
            .await;
        builder =
            builder.data_store_identifier(crate::data::site_store::store_identity(container_id));
        // WebView2 and WebKitGTK isolate by user-data folder, not
        // `data_store_identifier`.
        #[cfg(any(windows, target_os = "linux"))]
        {
            builder = builder.data_directory(crate::commands::container_webview_data_dir(
                &app,
                container_id,
                proxied,
            ));
        }
    }
    // File downloads from widget sites go through the same sanitised-download pipeline as tabs.
    builder = crate::data::downloads::attach_download_handler(builder, private);
    builder = builder.on_new_window({
        let app = app.clone();
        move |url, features| {
            if crate::chrome::popup::wants_popup(&url, &features) {
                crate::chrome::popup::ensure_running(&app, url.as_str());
                return tauri::webview::NewWindowResponse::Allow;
            }

            crate::pages::link_open::open_in_foreground_tab(url.as_str());

            tauri::webview::NewWindowResponse::Deny
        }
    });

    // Report the panel's URL on each navigation so the header shows its host.
    builder = builder.on_page_load({
        let app = app.clone();
        let id = id.clone();
        let window = window.label().to_string();
        move |_webview, payload: PageLoadPayload<'_>| {
            // Skip the about:blank placeholder.
            if matches!(payload.event(), PageLoadEvent::Started)
                && payload.url().as_str() != "about:blank"
            {
                let _ = app.emit(
                    WPANEL_NAV_EVENT,
                    WPanelNavPayload {
                        id: id.clone(),
                        url: payload.url().to_string(),
                        window: window.clone(),
                    },
                );
            }
        }
    });

    crate::protection::hardening::mark(
        &label,
        crate::protection::hardening::wanted(&state, container_id).await,
    );
    crate::protection::uncloak::register(&state, &label, container_id);
    crate::protection::uncloak::opening_page(&state, &label, parsed.as_str());
    let child = window
        .add_child(
            builder,
            tauri::LogicalPosition::new(x, y),
            tauri::LogicalSize::new(width.max(1.0), height.max(1.0)),
        )
        .map_err(|err| {
            crate::protection::hardening::mark(
                &label,
                crate::protection::hardening::Hardening::default(),
            );
            WisError::InvalidInput {
                message: format!("widget panel add_child failed: {err}"),
            }
        })?;

    #[cfg(target_os = "linux")]
    if private {
        crate::protection::private_store::remember(&child, container_id);
    }

    // Apply the grey backing while the panel stays hidden.
    let _ = child.hide();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    apply_panel_surface(&child, dark, Some(tx));
    let _ =
        tokio::task::spawn_blocking(move || rx.recv_timeout(std::time::Duration::from_millis(500)))
            .await;

    // Apple-proxied Safe Browsing warning.
    crate::platform::webview_prefs::apply_fraud_warning(&child, fraud_warning);
    crate::platform::webview_prefs::apply_media_extensions(&child, media_extensions);

    // Per-site camera/microphone consent gate.
    crate::protection::permissions::install(&child);

    // Native replay channel for unconsumed page-first editing combos.
    crate::chrome::edit_keys::install(&child);

    #[cfg(any(windows, target_os = "linux"))]
    crate::system::http_auth::attach(&child, None);

    crate::pages::link_open::install_panel(&child);
    #[cfg(windows)]
    crate::platform::win_dispatch::install_link_open_only(&child);
    #[cfg(target_os = "linux")]
    crate::platform::gtk_dispatch::install_link_open_only(&child);

    // While the cursor is over the panel, suppress hover on the tabs it covers.
    crate::chrome::hover_guard::install_panel_hover_guard(&child, window.label());

    // A muted widget stays muted across panel reclaim/reopen.
    {
        let muted = state
            .muted_widgets
            .lock()
            .expect("muted_widgets poisoned")
            .contains(&id);
        if muted {
            crate::tabs::audio::apply_page_muted(&child, true);
        }
    }

    // Restore the stack: tabs < panels < overlays. Raise this panel last so it
    // is topmost among the panels (see `show_widget_panel`); Windows only.
    promote_panels_to_front(&app, window.label());

    #[cfg(windows)]
    crate::platform::win_webview2::promote_to_front(&child);

    crate::chrome::overlay::promote_overlays_to_front(&app, window.label());
    notify_panels_changed(&app);

    // Same engine-level tracker blocking as tab webviews; best-effort.
    let specs = state.rule_specs(privacy_mode, local_off);
    if let Err(err) = crate::protection::content_filter::attach_rule_lists(&child, &specs) {
        log::warn!("widget panel: content filter attach skipped: {err}");
    }

    // Load the real page after the entrance slide (the panel was created at
    // about:blank).
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(WIDGET_ENTRANCE_MS)).await;
        if let Err(err) = child.navigate(parsed) {
            log::warn!("widget panel deferred navigate: {err}");
        }
    });

    Ok(())
}

/// Re-show widget `id`'s hidden panel without navigating, preserving its
/// in-page state. Returns `false` when that panel isn't live (the caller
/// should open it).
#[tauri::command]
pub async fn show_widget_panel(
    window: tauri::Window,
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> WisResult<bool> {
    let label = panel_label(window.label(), &id)?;
    let app = window.app_handle();
    let Some(wv) = app.webviews().get(&label).cloned() else {
        return Ok(false);
    };
    wv.show().map_err(|err| WisError::InvalidInput {
        message: format!("widget panel show: {err}"),
    })?;
    set_media_suspended(&wv, false);

    promote_panels_to_front(app, window.label());

    #[cfg(windows)]
    crate::platform::win_webview2::promote_to_front(&wv);

    crate::chrome::overlay::promote_overlays_to_front(app, window.label());
    set_widget_panel_bounds(window, id, x, y, width, height).await?;

    Ok(true)
}

/// Navigate widget `id`'s live panel to a new URL (e.g. re-applying a
/// theme-dependent query parameter). No-op when the panel isn't live.
#[tauri::command]
pub async fn navigate_widget_panel(
    window: tauri::Window,
    id: String,
    url: String,
) -> WisResult<()> {
    let label = panel_label(window.label(), &id)?;
    let parsed = Url::parse(&url).map_err(|_| WisError::InvalidUrl { url: url.clone() })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(WisError::InvalidInput {
            message: format!("widget panel refuses non-web URL: {}", parsed.scheme()),
        });
    }
    let Some(wv) = window.app_handle().webviews().get(&label).cloned() else {
        return Ok(());
    };
    crate::protection::uncloak::opening_page(&window.state(), &label, parsed.as_str());
    wv.navigate(parsed).map_err(|err| WisError::InvalidInput {
        message: format!("widget panel navigate: {err}"),
    })?;

    Ok(())
}

/// Hard-reload widget `id`'s panel (bypasses caches). Native `reloadFromOrigin`
/// rather than injected JS, so it works even when the page is hung and would
/// never execute an injected `location.reload()`. No-op when the panel isn't
/// live.
#[tauri::command]
pub async fn reload_widget_panel(window: tauri::Window, id: String) -> WisResult<()> {
    let label = panel_label(window.label(), &id)?;
    let Some(wv) = window.app_handle().webviews().get(&label).cloned() else {
        return Ok(());
    };

    #[cfg(target_os = "macos")]
    {
        use objc2::msg_send;
        use objc2::runtime::AnyObject;
        wv.with_webview(|w| unsafe {
            let wk: *mut AnyObject = w.inner() as *mut AnyObject;
            if !wk.is_null() {
                let _: *mut AnyObject = msg_send![wk, reloadFromOrigin];
            }
        })
        .map_err(|err| WisError::InvalidInput {
            message: format!("widget panel reload: {err}"),
        })?;
    }

    #[cfg(not(target_os = "macos"))]
    {
        wv.eval("window.location.reload()")
            .map_err(|err| WisError::InvalidInput {
                message: format!("widget panel reload eval: {err}"),
            })?;
    }

    Ok(())
}

/// Hide widget `id`'s panel, keeping the page alive for an instant re-show.
/// No-op when it isn't live.
#[tauri::command]
pub async fn hide_widget_panel(window: tauri::Window, id: String) -> WisResult<()> {
    let label = panel_label(window.label(), &id)?;
    if let Some(wv) = window.app_handle().webviews().get(&label).cloned() {
        wv.hide().map_err(|err| WisError::InvalidInput {
            message: format!("widget panel hide: {err}"),
        })?;

        set_media_suspended(&wv, true);
    }

    crate::chrome::hover_guard::set_window_tabs_suppressed(window.label(), false);

    Ok(())
}

/// Suspend or resume all media playback in a panel webview (macOS 11.3+
/// public API; silently skipped when the selector is unavailable).
fn set_media_suspended<R: tauri::Runtime>(wv: &tauri::webview::Webview<R>, suspended: bool) {
    let _ = wv.with_webview(move |w| {
        #[cfg(target_os = "macos")]
        unsafe {
            use objc2::runtime::AnyObject;
            use objc2::{msg_send, sel};

            let wk = w.inner() as *mut AnyObject;
            if wk.is_null() {
                return;
            }

            let responds: bool = msg_send![
                wk,
                respondsToSelector: sel!(setAllMediaPlaybackSuspended:completionHandler:)
            ];
            if !responds {
                return;
            }

            let nil_block: *mut AnyObject = std::ptr::null_mut();
            let _: () = msg_send![
                wk,
                setAllMediaPlaybackSuspended: suspended,
                completionHandler: nil_block
            ];
        }

        #[cfg(not(target_os = "macos"))]
        {
            let _ = (w, suspended);
        }
    });
}

/// Reposition/resize widget `id`'s panel. No-op when it isn't live.
#[tauri::command]
pub async fn set_widget_panel_bounds(
    window: tauri::Window,
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> WisResult<()> {
    let label = panel_label(window.label(), &id)?;
    let Some(wv) = window.app_handle().webviews().get(&label).cloned() else {
        return Ok(());
    };

    wv.set_position(tauri::LogicalPosition::new(x, y))
        .map_err(|err| WisError::InvalidInput {
            message: format!("widget panel set_position: {err}"),
        })?;
    wv.set_size(tauri::LogicalSize::new(width.max(1.0), height.max(1.0)))
        .map_err(|err| WisError::InvalidInput {
            message: format!("widget panel set_size: {err}"),
        })?;

    Ok(())
}

/// Destroy widget `id`'s panel webview. No-op when it isn't live.
#[tauri::command]
pub async fn close_widget_panel(window: tauri::Window, id: String) -> WisResult<()> {
    let label = panel_label(window.label(), &id)?;
    let app = window.app_handle();
    if let Some(wv) = app.webviews().get(&label).cloned() {
        crate::platform::webview_close::terminate_page(&wv);
        wv.close().map_err(|err| WisError::InvalidInput {
            message: format!("widget panel close: {err}"),
        })?;
        notify_panels_changed(app);
    }

    crate::chrome::hover_guard::set_window_tabs_suppressed(window.label(), false);

    Ok(())
}

/// Destroy every live widget panel in the calling window (workspace switch,
/// dock unmount). Scoped to the window so it never reaps another window's panels.
#[tauri::command]
pub async fn close_all_widget_panels(window: tauri::Window) -> WisResult<()> {
    close_window_panels(window.app_handle(), window.label());
    crate::chrome::hover_guard::set_window_tabs_suppressed(window.label(), false);

    Ok(())
}

pub(crate) fn close_window_panels(app: &AppHandle, window_label: &str) {
    let prefix = panel_prefix(window_label);
    let panels: Vec<_> = app
        .webviews()
        .iter()
        .filter(|(label, _)| label.starts_with(&prefix))
        .map(|(_, wv)| wv.clone())
        .collect();
    let any = !panels.is_empty();
    for wv in panels {
        crate::platform::webview_close::terminate_page(&wv);
        if let Err(err) = wv.close() {
            log::warn!("widget panel close: {err}");
        }
    }
    if any {
        notify_panels_changed(app);
    }
}

/// Mute or unmute widget `id`'s page (engine-level, so messaging pings stay
/// silent too). Session-scoped: re-applied when a reclaimed panel reopens.
#[tauri::command]
pub async fn set_widget_panel_muted(
    window: tauri::Window,
    state: State<'_, AppState>,
    id: String,
    muted: bool,
) -> WisResult<()> {
    let label = panel_label(window.label(), &id)?;
    {
        let mut set = state.muted_widgets.lock().expect("muted_widgets poisoned");
        if muted {
            set.insert(id);
        } else {
            set.remove(&id);
        }
    }
    if let Some(wv) = window.app_handle().webviews().get(&label).cloned() {
        crate::tabs::audio::apply_page_muted(&wv, muted);
    }

    Ok(())
}

/// Whether widget `id` is currently muted.
#[tauri::command]
pub async fn widget_panel_muted(state: State<'_, AppState>, id: String) -> WisResult<bool> {
    Ok(state
        .muted_widgets
        .lock()
        .expect("muted_widgets poisoned")
        .contains(&id))
}

/// Widget ids of the currently live panel webviews (visible or hidden), for
/// the settings Performance readout.
#[tauri::command]
pub async fn list_widget_panels(window: tauri::Window) -> WisResult<Vec<String>> {
    let prefix = panel_prefix(window.label());
    Ok(window
        .app_handle()
        .webviews()
        .keys()
        .filter_map(|label| label.strip_prefix(&prefix).map(str::to_string))
        .collect())
}
