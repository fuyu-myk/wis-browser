use super::*;

/// A macOS provisional page-load failure surfaced through the wry side
/// channel: `(NSError code, error domain, failing leaf-certificate DER)`.
type NsPageLoadFailure = (i64, String, Option<Vec<u8>>, Option<String>);

/// Create a Tauri child webview for a tab using `WebviewBuilder` directly.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_tab_webview(
    app: AppHandle,
    state: State<'_, AppState>,
    caller: tauri::Window,
    window_label: String,
    label: String,
    url: String,
    workspace_id: WorkspaceId,
    tab_id: TabId,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    restore_state: Option<String>,
) -> WisResult<()> {
    if caller.label() != window_label {
        return Err(WisError::InvalidInput {
            message: "a window builds tabs only for itself".into(),
        });
    }

    let window = app
        .get_window(&window_label)
        .ok_or_else(|| WisError::InvalidInput {
            message: format!("no window labelled {window_label}"),
        })?;

    if let Some(held) = app.webviews().get(&label).cloned() {
        let workspace = state.browser.lock().await.tab(tab_id)?.workspace_id;
        let shows_tab = state.window_workspace(&window_label) == Some(workspace);
        let bounds = (x, y, width, height);
        let handed =
            crate::tabs::handover::hand_over(&app, held, tab_id, window.clone(), shows_tab, bounds)
                .await?;
        if let crate::tabs::handover::Handover::Kept = handed {
            return Ok(());
        }
    }

    let parsed = Url::parse(&url).map_err(|_| WisError::InvalidUrl { url: url.clone() })?;
    // A canvas tab loads its bundled page and may read its workspace's canvases.
    let canvas_tab = parsed.scheme() == crate::canvas::page::SCHEME;
    // Session restore: the frontend passes a blob when waking a slept tab; a
    // reopened (Cmd+Shift+T) tab's blob waits Rust-side keyed by tab id.
    let restore_state = match restore_state {
        Some(blob) => Some(blob),
        None => state.pending_restore_states.lock().await.remove(&tab_id),
    }
    .filter(|_| !canvas_tab);
    let initial_url = if restore_state.is_some() {
        Url::parse("about:blank").expect("about:blank is a valid URL")
    } else {
        parsed.clone()
    };

    let label_ident = label.clone();

    let (
        container_id,
        private,
        user_agent,
        fraud_warning,
        media_extensions,
        nav_privacy_mode,
        global_privacy_control,
        local_off,
        proxied,
    ) = {
        let browser = state.browser.lock().await;
        let container = browser.container_of(workspace_id)?;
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
            user_agent,
            browser.settings.fraud_warning_enabled,
            browser.settings.media_extensions_enabled,
            container.privacy_mode,
            browser.settings.global_privacy_control,
            crate::protection::local_block::applies(container),
            container.upstream_proxy.is_some(),
        )
    };
    #[cfg(target_os = "macos")]
    let _ = proxied;

    // The swipe-nav indicator colour; a new tab bakes the last
    // value the chrome pushed (`set_swipe_accent`).
    let swipe_accent = state
        .swipe_accent
        .lock()
        .expect("swipe_accent poisoned")
        .clone();

    let proxy_port = state
        .ensure_container_proxy(container_id)
        .await
        .map_err(wis_core::WisError::from)?;
    let proxy_url = format!("http://127.0.0.1:{proxy_port}")
        .parse::<Url>()
        .expect("loopback proxy URL is valid");

    let mut builder = WebviewBuilder::new(label, WebviewUrl::External(initial_url))
        .initialization_script(tauri_runtime_wry::SKIP_TAURI_SCRIPTS)
        .devtools(!private)
        .focused(false)
        .proxy_url(proxy_url)
        .accept_first_mouse(true)
        .disable_drag_drop_handler()
        // Global Privacy Control's page signal, in every frame.
        .initialization_script_for_all_frames(crate::protection::gpc::page_script(
            global_privacy_control,
        ))
        // Swipe back/forward: publish the indicator colour, then the gesture+UI.
        .initialization_script(crate::tabs::swipe_nav::accent_script(&swipe_accent));

    // Ride the webview configuration so even an instantly-loading first
    // document (cache, localhost, the restored startup page) gets them. macOS
    // and Linux run these in Wis's own script world instead (`content_world`).
    #[cfg(target_os = "linux")]
    {
        builder = builder.initialization_script(crate::video_popout::page_script());
    }

    // Windows has no such world, so its copies post through a private sender
    // instead (`win_dispatch::private_script`).
    #[cfg(windows)]
    let token = crate::platform::win_dispatch::token(&label_ident);
    #[cfg(windows)]
    {
        let privately =
            |source: &str| crate::platform::win_dispatch::private_script(&token, source, &[]);
        builder = builder
            .initialization_script(privately(crate::video_popout::page_script()))
            .initialization_script(privately(crate::chrome::peek::page_script()))
            .initialization_script(privately(crate::pages::link_open::page_script()))
            .initialization_script(privately(&crate::pages::context_menu::page_script(
                &crate::pages::selection_color::selection_css(),
            )))
            .initialization_script(privately(crate::vault::signup::page_script()))
            .initialization_script(privately(crate::vault::address_field::page_script()));
    }

    // The scroll-phase monitor.
    #[cfg(target_os = "macos")]
    {
        builder = builder.initialization_script(crate::tabs::swipe_nav::phase_flag_script());
    }
    builder = builder.initialization_script(crate::tabs::swipe_nav::page_script());

    // Windows multiplexes every channel over WebView2's single message pipe: the
    // shim recreates `window.webkit.messageHandlers` for the page-world ones, and
    // the acting scripts carry their own private sender (see `win_dispatch`). The
    // camera/mic consent gate and the save-password capture script, which macOS
    // injects via each feature's `install` (a Windows no-op), ride the builder
    // here instead. The gate applies on every tab; capture skips private ones.
    #[cfg(windows)]
    if canvas_tab {
        builder = builder.scroll_bar_style(tauri::webview::ScrollBarStyle::FluentOverlay);
        builder = builder.initialization_script(crate::canvas::page::shim_script(&label_ident));
        let keybindings = state.browser.lock().await.settings.keybindings.clone();
        let effective = wis_core::effective_keymap(&keybindings);
        builder = builder.initialization_script(crate::platform::win_dispatch::private_script(
            &token,
            &crate::chrome::keybind::page_script(&effective),
            &["__wisKeybindUpdate"],
        ));
    } else {
        // Fluent overlay scrollbars. WebView2 only.
        builder = builder.scroll_bar_style(tauri::webview::ScrollBarStyle::FluentOverlay);
        builder = builder
            .initialization_script(crate::platform::win_dispatch::SHIM_SCRIPT)
            .initialization_script(crate::protection::permissions::gate_script())
            .initialization_script(crate::video_popout::pip_flag_script());
        if !private {
            builder = builder.initialization_script(crate::platform::win_dispatch::private_script(
                &token,
                crate::vault::capture::capture_script(),
                &[],
            ));
        }
        // Cosmetic element-hiding page script (macOS injects it via
        // `cosmetic::install`); Permissive workspaces opt out of blocking.
        if nav_privacy_mode != wis_core::PrivacyMode::Permissive {
            builder = builder.initialization_script(crate::protection::cosmetic::page_script());
        }
        // Find-in-page engine (CSS Custom Highlight reimplementation; macOS uses
        // the native WebKit find SPI instead).
        builder = builder.initialization_script(crate::pages::find::engine_script());
        // Navigation-guard click interceptor (macOS injects it via
        // `navguard::install`); applies on every tab like macOS.
        builder = builder.initialization_script(crate::platform::win_dispatch::private_script(
            &token,
            crate::protection::navguard::page_script(),
            &[],
        ));
        // Page-side keyboard shortcuts.
        {
            let keybindings = state.browser.lock().await.settings.keybindings.clone();
            let effective = wis_core::effective_keymap(&keybindings);
            builder = builder.initialization_script(crate::platform::win_dispatch::private_script(
                &token,
                &crate::chrome::keybind::page_script(&effective),
                &["__wisKeybindUpdate"],
            ));
        }
    }

    // Linux (WebKitGTK): inject the page-world scripts for the channels
    // `gtk_dispatch` receives; the rest it installs in Wis's own world.
    #[cfg(target_os = "linux")]
    if !canvas_tab {
        builder = builder.initialization_script(crate::protection::permissions::gate_script());

        // Cosmetic element-hiding page script; Permissive workspaces opt out.
        if nav_privacy_mode != wis_core::PrivacyMode::Permissive {
            builder = builder.initialization_script(crate::protection::cosmetic::page_script());
        }
    }

    #[cfg(target_os = "linux")]
    let keybind_script = {
        let keybindings = state.browser.lock().await.settings.keybindings.clone();
        crate::chrome::keybind::page_script(&wis_core::effective_keymap(&keybindings))
    };

    // The single navigation hook carries three concerns: this machine stays
    // out of reach behind Tor or SOCKS on macOS, custom-scheme navigations
    // are cancelled on every workspace and offered as an app handoff, and the
    // per-page scriptlet swap (uBO `+js` rules) runs before each main-frame
    // navigation commits, except on Permissive workspaces.
    {
        let app_for_nav = app.clone();
        let label_for_nav = label_ident.clone();
        let window_for_nav = window.label().to_string();
        let scriptlets = nav_privacy_mode != wis_core::PrivacyMode::Permissive;
        builder = builder.on_navigation(move |url| {
            if !crate::canvas::page::navigation_allowed(canvas_tab, url) {
                return false;
            }
            if canvas_tab {
                return true;
            }
            if local_off {
                let window = app_for_nav
                    .get_webview(&label_for_nav)
                    .map(|w| w.window().label().to_owned())
                    .unwrap_or_else(|| window_for_nav.clone());
                if crate::protection::local_block::refuses(&app_for_nav, &window, url) {
                    return false;
                }
            }

            if crate::system::app_launch::should_intercept(url) {
                crate::system::app_launch::intake_from_tab(&app_for_nav, tab_id, url.clone());
                return false;
            }
            #[cfg(windows)]
            crate::protection::uncloak::opening_page(
                &app_for_nav.state(),
                &label_for_nav,
                url.as_str(),
            );

            if scriptlets {
                crate::protection::cosmetic::swap_scriptlets(
                    &app_for_nav,
                    &label_for_nav,
                    url.as_str(),
                );
            }

            true
        });
    }
    if let Some(ua) = &user_agent {
        builder = builder.user_agent(ua);
    }
    #[cfg(target_os = "macos")]
    let mut extended = false;
    if canvas_tab {
        #[cfg(target_os = "macos")]
        {
            builder = crate::canvas::webview::with_canvas_configuration(&app, builder).await?;
            builder = builder.transparent(true);
        }
        // The container's in-memory context, kept until quit, so a canvas
        // tab keeps nothing on disk and shares nothing across containers.
        #[cfg(target_os = "linux")]
        {
            builder = builder
                .incognito(true)
                .data_directory(ephemeral_webview_data_dir(&app, container_id, proxied));
        }
        #[cfg(windows)]
        {
            builder = builder.incognito(true).data_directory(if private {
                ephemeral_webview_data_dir(&app, container_id, proxied)
            } else {
                container_webview_data_dir(&app, container_id, proxied)
            });
        }
    } else if private {
        #[cfg(target_os = "macos")]
        {
            builder =
                crate::protection::private_store::with_container_store(&app, container_id, builder)
                    .await?;
        }

        #[cfg(not(target_os = "macos"))]
        {
            builder = builder
                .incognito(true)
                .data_directory(ephemeral_webview_data_dir(&app, container_id, proxied));
        }
    } else {
        builder =
            builder.data_store_identifier(crate::data::site_store::store_identity(container_id));
        // WKWebView honours `data_store_identifier`; WebView2 and WebKitGTK
        // ignore it and key cookie/storage isolation off the user-data folder
        // instead, so each persistent container needs its own directory or they
        // all collapse into one profile (and one shared cookie jar).
        #[cfg(any(windows, target_os = "linux"))]
        {
            builder =
                builder.data_directory(container_webview_data_dir(&app, container_id, proxied));
        }
    }

    // Document title changes: fires when the page sets `<title>` or
    // mutates `document.title` from JS.
    {
        let app = app.clone();
        builder = builder.on_document_title_changed(move |webview, title: String| {
            #[cfg(target_os = "macos")]
            crate::extensions::tab_changed(
                &app,
                webview.label(),
                crate::extensions::TabChange::Title,
            );
            let nav = crate::tabs::swipe_nav::push_nav_state(&webview);
            let app = app.clone();
            let live_url = webview.url().ok();
            tauri::async_runtime::spawn(async move {
                let state = app.state::<AppState>();
                let result = mutate_unit(&app, &state, |s| {
                    s.with_tab_title(tab_id, title.clone())
                        .and_then(|next| match nav {
                            Some((back, fwd)) => next.with_tab_nav_state(tab_id, back, fwd),
                            None => Ok(next),
                        })
                })
                .await;
                if let Err(err) = result {
                    log::warn!("title update for {tab_id} failed: {err}");
                }
                if let Some(url) = live_url {
                    note_in_page_navigation(&app, tab_id, workspace_id, url, title).await;
                }
            });
        });
    }

    {
        let app = app.clone();
        let label_for_load = label_ident.clone();
        builder = builder.on_page_load(move |webview, payload: PageLoadPayload<'_>| {
            let event = payload.event();
            let loading = matches!(event, PageLoadEvent::Started);
            #[cfg(target_os = "macos")]
            crate::extensions::tab_changed(
                &app,
                webview.label(),
                if loading {
                    crate::extensions::TabChange::Started
                } else {
                    crate::extensions::TabChange::Finished
                },
            );
            let url_string = crate::canvas::page::stored_url(payload.url().clone()).to_string();
            let page_url = payload.url().clone();

            #[cfg(target_os = "macos")]
            let ns_failure: Option<NsPageLoadFailure> = if matches!(event, PageLoadEvent::Finished)
            {
                wry::take_last_page_load_error()
            } else {
                None
            };

            #[cfg(not(target_os = "macos"))]
            let ns_failure: Option<NsPageLoadFailure> = None;

            let load_failed = ns_failure.is_some();
            let policy_interrupted = ns_failure.as_ref().is_some_and(|(code, domain, _, _)| {
                *code == FRAME_LOAD_INTERRUPTED && domain == "WebKitErrorDomain"
            });
            let superseded = policy_interrupted && is_loading(&webview);
            let shown = policy_interrupted
                .then(|| {
                    webview
                        .url()
                        .ok()
                        .filter(|url| url.as_str() != "about:blank")
                })
                .flatten()
                .map(|url| (url.to_string(), read_document_title(&webview)));

            // A popped-out tab navigating loses its pinned video.
            let mut tab_closed = false;
            if matches!(event, PageLoadEvent::Started) {
                crate::protection::uncloak::committed(
                    &app.state::<crate::state::AppState>(),
                    &label_for_load,
                    page_url.as_str(),
                );
                crate::protection::page_blocks::forget(&label_for_load);
                #[cfg(target_os = "macos")]
                crate::tabs::sending::forget(&label_for_load);
                crate::translation::forget(&label_for_load);
                crate::canvas::inbox::forgotten(&label_for_load);
                {
                    let (app_for_auth, label) = (app.clone(), label_for_load.clone());
                    let forget = move || {
                        crate::system::http_auth::forget(&app_for_auth, &label);
                        crate::system::page_dialogs::forget(&app_for_auth, &label);
                        crate::system::page_close::withdrawn(&label);
                    };
                    if let Err(err) = app.run_on_main_thread(forget) {
                        log::debug!("sign-in prompts and page dialogs kept on navigation: {err}");
                    }
                }
                crate::vault::signup::forget_field(&tab_id.as_uuid().to_string());
                if let Err(err) = crate::pages::find::clear_webview(&webview) {
                    log::debug!("clearing find on navigation failed: {err}");
                }
                crate::commands::apply_zoom_to_webview(
                    &webview,
                    wis_core::zoom_factor(
                        app.state::<AppState>()
                            .zoom_percent_for_url(payload.url().as_str()),
                    ),
                );
                tab_closed = crate::video_popout::handle_navigation(&app, &label_for_load);
                if !tab_closed {
                    crate::tabs::load_progress::start(&app, tab_id);
                }
            }

            let nav = crate::tabs::swipe_nav::push_nav_state(&webview);

            let app_for_state = app.clone();
            tauri::async_runtime::spawn(async move {
                if superseded {
                    return;
                }

                let state = app_for_state.state::<AppState>();
                let result = mutate_unit(&app_for_state, &state, |s| {
                    if policy_interrupted {
                        return match &shown {
                            Some((url, title)) => {
                                let next = s
                                    .with_tab_loading(tab_id, false)?
                                    .with_tab_url_synced(tab_id, url)?;
                                match title {
                                    Some(title) => next.with_tab_title(tab_id, title.clone()),
                                    None => Ok(next),
                                }
                            }
                            None => with_blank_tab_dropped(s, tab_id),
                        };
                    }

                    let failure =
                        ns_failure
                            .as_ref()
                            .and_then(|(code, domain, _cert, failing_url)| {
                                let url = match failing_url {
                                    Some(url) => url.clone(),
                                    None => s.tab(tab_id).ok()?.url.to_string(),
                                };
                                wis_core::LoadError::from_ns_error(domain, *code, url)
                            });

                    let next = s.with_tab_loading(tab_id, loading && !tab_closed)?;
                    let next = match (&ns_failure, &failure) {
                        (None, _) => next.with_tab_url_synced(tab_id, &url_string)?,
                        (Some(_), Some(err)) => next.with_tab_url_synced(tab_id, &err.url)?,
                        (Some(_), None) => next,
                    };
                    let next = if loading {
                        next.with_tab_reader(tab_id, false)?
                            .with_tab_translated(tab_id, false)?
                            .with_tab_translatable_from(tab_id, None)?
                    } else {
                        next
                    };
                    // Clear on load start; set on a failed finish.
                    let next = if loading {
                        next.with_tab_load_error(tab_id, None)?
                    } else if let Some(err) = failure {
                        next.with_tab_load_error(tab_id, Some(err))?
                    } else {
                        next
                    };

                    match nav {
                        Some((back, fwd)) => next.with_tab_nav_state(tab_id, back, fwd),
                        None => Ok(next),
                    }
                })
                .await;

                if let Err(err) = result {
                    log::warn!("page load update for {tab_id} failed: {err}");
                }
                if policy_interrupted && shown.is_none() {
                    crate::tabs::audio::forget_tab(&app_for_state, tab_id);
                    crate::tabs::preview::forget(&app_for_state, &state, tab_id);
                }
            });

            // Fallback safety guard for navigations not caught by the in-page
            // click interceptor (address bar, JS redirects).
            if matches!(event, PageLoadEvent::Started) {
                let app_for_guard = app.clone();
                let guard_url = page_url.clone();
                tauri::async_runtime::spawn(async move {
                    crate::protection::navguard::maybe_guard(app_for_guard, tab_id, guard_url)
                        .await;
                });
            }

            if matches!(event, PageLoadEvent::Finished) {
                crate::platform::webview_prefs::keep_inactive_selection(&webview);
                if page_url.as_str() != "about:blank" {
                    crate::platform::content_world::cover_first_document(&webview);
                }
            }

            if matches!(event, PageLoadEvent::Finished) && !load_failed {
                if matches!(page_url.scheme(), "http" | "https") {
                    crate::translation::probe(&webview);
                }

                // Re-apply the live swipe-nav colour.
                let color = app
                    .state::<AppState>()
                    .swipe_accent
                    .lock()
                    .expect("swipe_accent poisoned")
                    .clone();
                let _ = webview.eval(crate::tabs::swipe_nav::accent_script(&color));

                let app_for_favicon = app.clone();
                let page_url_for_history = page_url.clone();
                tauri::async_runtime::spawn(async move {
                    crate::data::favicons::capture_favicon(
                        app_for_favicon,
                        tab_id,
                        workspace_id,
                        page_url,
                    )
                    .await;
                });

                let app_for_history = app.clone();
                tauri::async_runtime::spawn(async move {
                    record_history_visit(
                        &app_for_history,
                        tab_id,
                        workspace_id,
                        &page_url_for_history,
                    )
                    .await;
                });

                // Snapshot session cookies after each load so a fresh login
                // (e.g. the redirect that completes an SSO sign-in) is saved
                // promptly, before any quit. Skipped for private workspaces.
                if !private {
                    let app_for_cookies = app.clone();
                    tauri::async_runtime::spawn(async move {
                        crate::data::cookies::persist_session_cookies(
                            &app_for_cookies,
                            container_id,
                        )
                        .await;
                    });

                    // Capture this tab's serialized session (back/forward
                    // history + scroll) to disk, debounced, so it restores
                    // across a full restart. Private tabs never persist.
                    if !canvas_tab {
                        app.state::<AppState>()
                            .tab_session_saver
                            .schedule(app.clone(), tab_id);
                    }
                }
            }
        });
    }

    // Engine new-window requests. A scripted popup that asks for geometry
    // ("Continue with Google" and other OAuth consent windows) stays a native
    // popup, whose shared configuration preserves the `window.opener` link the
    // flow needs, decorated with a read-only address bar. A plain navigation
    // (`target=_blank`, featureless `window.open`) to the opener's own site
    // replaces the current tab; a cross-site one opens a foreground tab in the
    // focused window.
    builder = builder.on_new_window({
        let app = app.clone();
        let opener_label = label_ident.clone();
        move |url, features| {
            if crate::canvas::page::is_canvas_url(&url) {
                return tauri::webview::NewWindowResponse::Deny;
            }
            if crate::system::app_launch::should_intercept(&url) {
                crate::system::app_launch::intake_from_tab(&app, tab_id, url.clone());
                return tauri::webview::NewWindowResponse::Deny;
            }

            if crate::chrome::popup::wants_popup(&url, &features) {
                crate::chrome::popup::ensure_running(&app, url.as_str());
                return tauri::webview::NewWindowResponse::Allow;
            }

            if let Some(wv) = app.webviews().get(&opener_label) {
                let in_place = wv
                    .url()
                    .ok()
                    .is_some_and(|cur| crate::chrome::popup::same_site(&cur, &url));
                if in_place {
                    let clean = crate::protection::clean_links::cleaned(&app, url.as_str())
                        .parse()
                        .unwrap_or(url);
                    if let Err(err) = wv.navigate(clean) {
                        log::warn!("same-site new-window navigate failed: {err}");
                    }
                    return tauri::webview::NewWindowResponse::Deny;
                }
            }

            crate::pages::link_open::open_in_foreground_tab(url.as_str());

            tauri::webview::NewWindowResponse::Deny
        }
    });

    // Downloads land in ~/Downloads with sanitised names; private-workspace
    // downloads are flagged so they never reach persistent history.
    builder = crate::data::downloads::attach_download_handler(builder, private);

    // Restore the container's saved session cookies into its data store before
    // the first page loads, so logins survive a restart. Once per container per
    // run; never for private containers or canvas tabs.
    if !private && !canvas_tab {
        state
            .restored_cookies
            .once(container_id, || {
                crate::data::cookies::restore_session_cookies(&app, container_id)
            })
            .await;
    }

    // After the cookies, so an extension's first requests carry the session.
    #[cfg(target_os = "macos")]
    if !canvas_tab {
        (builder, extended) = crate::extensions::with_extensions(
            &app,
            &state,
            workspace_id,
            container_id,
            proxy_port,
            builder,
        )
        .await?;
    }

    if canvas_tab {
        crate::canvas::page::register(
            &label_ident,
            crate::canvas::store::CanvasTab {
                workspace: workspace_id,
                private,
            },
        );
        let script = crate::canvas::page::page_script(&state.browser.lock().await.settings);
        builder = builder.initialization_script(script);
        #[cfg(target_os = "linux")]
        {
            builder =
                builder.initialization_script(crate::canvas::page::token_script(&label_ident));
        }
    }
    {
        use crate::protection::content_filter::{creation, ready, TAB_WAIT};

        let lists = creation::lists_for(&state, container_id).await;
        ready(&app, lists, false, TAB_WAIT).await;
    }
    let specs = crate::protection::content_filter::creation::lists_for(&state, container_id).await;
    let hardening = if canvas_tab {
        crate::protection::hardening::Hardening::default()
    } else {
        crate::protection::hardening::wanted(&state, container_id).await
    };
    crate::protection::hardening::mark(&label_ident, hardening);
    crate::protection::content_filter::creation::mark(&label_ident, &specs);
    crate::protection::uncloak::register(&state, &label_ident, container_id);
    crate::protection::uncloak::opening_page(&state, &label_ident, &url);
    let child = window
        .add_child(
            builder,
            tauri::LogicalPosition::new(x, y),
            tauri::LogicalSize::new(width, height),
        )
        .map_err(|err| {
            crate::protection::hardening::mark(
                &label_ident,
                crate::protection::hardening::Hardening::default(),
            );
            crate::protection::content_filter::creation::abandon(&label_ident);
            crate::canvas::page::forget(&app, &label_ident);
            WisError::InvalidInput {
                message: format!("add_child failed: {err}"),
            }
        })?;

    crate::chrome::pane_container::wrap(&child);
    let ground = crate::canvas::page::ground_of(&label_ident);
    crate::chrome::pane_container::set_ground(&child, ground.bottom, ground.radius);

    #[cfg(target_os = "linux")]
    if private {
        crate::protection::private_store::remember(&child, container_id);
    }

    #[cfg(target_os = "macos")]
    if extended {
        crate::extensions::tab_opened(&child, container_id, workspace_id);
    }

    // Restore stacking above the freshly added tab webview:
    // tabs < widget panels < overlays.
    crate::chrome::widget_panel::promote_panels_to_front(&app, &window_label);
    crate::chrome::overlay::promote_overlays_to_front(&app, &window_label);

    // Stamp the native WKWebView so the pane-focus mouse monitor can identify
    // which tab a click landed in (see `pane_focus`).
    #[cfg(target_os = "macos")]
    {
        use objc2::msg_send;
        use objc2::runtime::AnyObject;
        let ident = label_ident.clone();
        let _ = child.with_webview(move |w| unsafe {
            let wk: *mut AnyObject = w.inner() as *mut AnyObject;
            if wk.is_null() {
                return;
            }
            let Ok(c) = std::ffi::CString::new(ident.as_str()) else {
                return;
            };
            let ns: *mut AnyObject =
                msg_send![objc2::class!(NSString), stringWithUTF8String: c.as_ptr()];
            let _: () = msg_send![wk, setAccessibilityIdentifier: ns];
            crate::platform::resource_loads::watch(wk.cast());
        });
    }

    attach_lists(&app, &state, &child, &label_ident, container_id, &specs).await;

    // Apple-proxied Safe Browsing warning.
    crate::platform::webview_prefs::apply_fraud_warning(&child, fraud_warning);

    // MSE + EME/FairPlay (adaptive streaming + DRM key system).
    crate::platform::webview_prefs::apply_media_extensions(&child, media_extensions);

    // A muted tab stays muted across sleep/wake webview recreation.
    {
        let muted = state
            .muted_tabs
            .lock()
            .expect("muted_tabs poisoned")
            .contains(&tab_id.as_uuid().to_string());
        if muted {
            crate::tabs::audio::apply_page_muted(&child, true);
        }
    }

    // Wake-from-sleep: restore the serialized session (history, scroll,
    // forms). The restore performs its own navigation from about:blank.
    if let Some(state_b64) = &restore_state {
        crate::tabs::interaction_state::apply(&child, state_b64);

        let fallback_webview = child.clone();
        let fallback_url = parsed.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            let stranded = matches!(fallback_webview.url(), Ok(u) if u.as_str() == "about:blank");
            if stranded {
                if let Err(err) = fallback_webview.navigate(fallback_url) {
                    log::warn!("tab session restore fallback navigation failed: {err}");
                }
            }
        });
    }

    // "Save password?" capture.
    if !private {
        crate::vault::capture::install(&child);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if canvas_tab {
        crate::canvas::page::install(&child, label_ident.clone());
    }

    // Opt+click "Peek" trigger (safe on all tabs; forwards only the link).
    crate::chrome::peek::install(&child);

    // AI page-text channel (inert until the chrome requests extraction).
    crate::pages::text::install(&child);
    crate::pages::source::install(&child);
    crate::translation::install(&child);
    crate::vault::signup::install(&child);
    crate::vault::address_field::install(&child);

    // Right-click: report the target so the chrome can draw its own menu.
    crate::pages::context_menu::install(&child);

    // Cmd/middle-click -> open link in a new background tab.
    crate::pages::link_open::install(&child);

    // Native fallback for page-first editing keys (undo/redo/select-all).
    crate::chrome::edit_keys::install(&child);

    // Page-first shortcuts.
    #[cfg(target_os = "macos")]
    {
        let keybindings = state.browser.lock().await.settings.keybindings.clone();
        crate::chrome::keybind::install(&child, &wis_core::effective_keymap(&keybindings));
    }

    // Video popout channel (playing-state tracking + floating mini player).
    crate::video_popout::install(&child);

    // Per-site camera/microphone consent gate (prompts before getUserMedia).
    // Canvas tabs carry neither it nor cosmetic filtering.
    if !canvas_tab {
        crate::protection::permissions::install(&child);
    }

    // Cosmetic filtering (element hiding). Permissive workspaces opt out of
    // blocking entirely, so they skip the channel too.
    let privacy_mode = state
        .browser
        .lock()
        .await
        .container_of(workspace_id)
        .map_or(wis_core::PrivacyMode::default(), |c| c.privacy_mode);
    if privacy_mode != wis_core::PrivacyMode::Permissive && !canvas_tab {
        crate::protection::cosmetic::install(&child);
        // Seed the document-start scriptlet for the first URL now, before the
        // initial page's scripts run.
        crate::protection::cosmetic::swap_scriptlets(&app, &label_ident, parsed.as_str());
    }

    // Plain-click navigation safety interstitial for risky links.
    crate::protection::navguard::install(&child);

    // Windows: one receiver multiplexes every page->chrome channel registered
    // above (those per-feature installs are macOS no-ops there). `private`
    // gates the save-password channel off and the privacy flag gates cosmetic/zap,
    // matching macOS not installing those handlers in those cases.
    #[cfg(windows)]
    crate::platform::win_dispatch::install(
        &child,
        private,
        privacy_mode != wis_core::PrivacyMode::Permissive && !canvas_tab,
        canvas_tab,
    );

    // Linux: register the same page->chrome channels natively on the WebKitGTK
    // UserContentManager.
    #[cfg(target_os = "linux")]
    crate::platform::gtk_dispatch::install(
        &child,
        private,
        privacy_mode != wis_core::PrivacyMode::Permissive && !canvas_tab,
        canvas_tab,
        keybind_script,
    );

    // Windows/Linux report page-load failures through their own native
    // callbacks.
    #[cfg(any(windows, target_os = "linux"))]
    crate::tabs::load_failure::install(&child, tab_id);

    // Site sign-in prompts; macOS takes every webview's through one wry hook.
    #[cfg(any(windows, target_os = "linux"))]
    crate::system::http_auth::attach(&child, Some(parsed.as_str()));

    // WebView2 keeps a fullscreen element inside the webview's own bounds.
    #[cfg(windows)]
    crate::tabs::element_fullscreen::install(&child);

    // Windows click-to-focus is per-controller (no app-wide mouse monitor like
    // macOS); a no-op elsewhere.
    crate::chrome::pane_focus::install_controller(&child);

    // Zoom belongs to the site, so a restored or woken tab takes the zoom of
    // the page it shows rather than whatever this tab was last set to. Also
    // force the page's `prefers-color-scheme` to match the browser theme.
    let theme = {
        let browser = state.browser.lock().await;
        if canvas_tab {
            crate::canvas::page::appearance(browser.settings.canvas_theme)
        } else {
            browser.settings.theme
        }
    };
    let zoom = wis_core::zoom_factor(state.zoom_percent_for_url(parsed.as_str()));
    if (zoom - 1.0).abs() > f64::EPSILON {
        apply_tab_zoom(&app, tab_id, zoom);
    }
    apply_tab_appearance(&child, theme);

    Ok(())
}

/// The engine user-data folder for a saved container (Windows WebView2 /
/// Linux WebKitGTK, both of which isolate by folder). Named by the container
/// id so it is stable across restarts (cookies/storage persist); the engine
/// creates the folder if it is missing. The macOS analogue is
/// [`store_identity`](crate::data::site_store::store_identity) via
/// `data_store_identifier`. Behind Tor or SOCKS, Windows uses a folder of its
/// own (`proxied_folder`).
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn container_webview_data_dir(
    app: &AppHandle,
    container: wis_core::ContainerId,
    proxied: bool,
) -> std::path::PathBuf {
    let base = app
        .path()
        .app_local_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("app.myk.wis"));
    base.join("webviews")
        .join(crate::platform::proxied_folder::name(
            &container.as_uuid().to_string(),
            proxied,
        ))
}

/// The WebView2 user-data folder for a private container's webviews
/// (Windows). InPrivate controllers keep browsing data out of it, but
/// WebView2 still needs a dedicated folder so the environment's browser
/// arguments (`--proxy-server`) never collide with the default folder's
/// already-running browser process. Private container ids are minted per
/// session, so [`sweep_ephemeral_webview_data`] clears stale trees at startup.
/// On Linux the path only names the container's shared in-memory context.
/// Behind Tor or SOCKS, Windows uses a folder of its own (`proxied_folder`).
#[cfg(not(target_os = "macos"))]
pub(crate) fn ephemeral_webview_data_dir(
    app: &AppHandle,
    container: wis_core::ContainerId,
    proxied: bool,
) -> std::path::PathBuf {
    let base = app
        .path()
        .app_local_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("app.myk.wis"));
    base.join("webviews-ephemeral")
        .join(crate::platform::proxied_folder::name(
            &container.as_uuid().to_string(),
            proxied,
        ))
}

/// Best-effort removal of ephemeral webview data folders left by previous
/// runs (a crash, or WebView2 still flushing at quit). Runs off the setup
/// path; failures only log.
#[cfg(windows)]
pub(crate) fn sweep_ephemeral_webview_data(app: &AppHandle) {
    let Ok(base) = app.path().app_local_data_dir() else {
        return;
    };
    let dir = base.join("webviews-ephemeral");
    tauri::async_runtime::spawn_blocking(move || {
        if dir.exists() {
            if let Err(err) = std::fs::remove_dir_all(&dir) {
                log::warn!("sweep ephemeral webview data: {err}");
            }
        }
    });
}

/// Destroy a tab's native webview, closing its WebKit page first so the
/// content process exits (see `webview_close`); the JS `Webview.close` alone
/// leaks it on macOS. Tab labels only: widget panels and peek tear down
/// through their own commands. A missing webview is a silent no-op.
/// A call from a window that no longer holds the webview is ignored.
#[tauri::command]
pub async fn close_tab_webview(
    app: AppHandle,
    window: tauri::Window,
    label: String,
) -> WisResult<()> {
    let Some(webview) = crate::tabs::handover::tab_webview(&app, &label)? else {
        return Ok(());
    };
    crate::tabs::handover::close_held(&app, webview, window.label().to_owned()).await
}

/// Attaches the lists the tab's configuration did not take, or the current
/// ones when its workspace changed lists while it was being created. Filtering
/// is best-effort.
async fn attach_lists(
    app: &AppHandle,
    state: &AppState,
    child: &tauri::Webview,
    label: &str,
    container: wis_core::ContainerId,
    specs: &[crate::protection::content_filter::RuleSpec],
) {
    use crate::protection::content_filter::{
        attach_rule_lists, creation, mark_attached, replace_rule_lists,
    };

    let creation::Created { taken, late } = creation::created(label, specs);
    let current = creation::lists_for(state, container).await;
    let attached = if creation::same_lists(&current, specs) {
        for spec in &taken {
            mark_attached(app, spec);
        }
        attach_rule_lists(child, &late)
    } else {
        replace_rule_lists(child, &current)
    };
    if let Err(err) = attached {
        log::warn!("content filter: attach skipped: {err}");
    }
}

pub(crate) fn destroy_tab_webview(app: &AppHandle, webview: &tauri::Webview) -> tauri::Result<()> {
    let label = webview.label();
    crate::platform::webview_close::terminate_page(webview);
    crate::platform::content_world::forget(label);
    crate::translation::forget(label);
    crate::canvas::page::forget(app, label);
    crate::protection::uncloak::hidden(&app.state::<crate::state::AppState>(), label);
    #[cfg(windows)]
    crate::platform::win_dispatch::forget(label);
    #[cfg(windows)]
    crate::tabs::element_fullscreen::forget(app, label);
    webview.close()
}

/// Set a tab webview's position and size in a single IPC round-trip, applying
/// both atomically. Resolving the webview is best-effort: a not-yet-created webview is
/// a silent no-op, as is a call from a window that no longer holds it.
#[tauri::command]
pub async fn set_tab_webview_bounds(
    app: AppHandle,
    window: tauri::Window,
    label: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> WisResult<()> {
    let Some(webview) = crate::tabs::handover::tab_webview(&app, &label)? else {
        return Ok(());
    };
    if !crate::tabs::handover::held_by(&app, &webview, window.label()) {
        return Ok(());
    }
    if crate::chrome::pane_container::set_bounds(&webview, x, y, width, height) {
        return Ok(());
    }
    #[cfg(windows)]
    if crate::tabs::element_fullscreen::hold_bounds(&webview, x, y, width, height) {
        return Ok(());
    }

    webview
        .set_position(tauri::LogicalPosition::new(x, y))
        .map_err(|err| WisError::InvalidInput {
            message: format!("set webview position failed: {err}"),
        })?;
    webview
        .set_size(tauri::LogicalSize::new(width, height))
        .map_err(|err| WisError::InvalidInput {
            message: format!("set webview size failed: {err}"),
        })?;

    #[cfg(windows)]
    crate::platform::win_webview2::reapply_corner_radius(&webview, (width, height));

    #[cfg(windows)]
    crate::tabs::element_fullscreen::hold_bounds(&webview, x, y, width, height);

    Ok(())
}

/// Read the current URL of a tab's native webview. Returns `None` if the
/// webview hasn't been created yet (chrome tab or not yet reconciled).
#[tauri::command]
pub async fn webview_url(app: AppHandle, label: String) -> WisResult<Option<String>> {
    let Some(webview) = app.webviews().get(&label).cloned() else {
        return Ok(None);
    };

    match webview.url() {
        Ok(url) => Ok(Some(url.to_string())),
        Err(err) => Err(WisError::InvalidInput {
            message: format!("read webview url failed: {err}"),
        }),
    }
}

/// How far a canvas tab reaches past its pane, and its corner radius, so the
/// page can paint its panel inside the pane. Ignored for other tabs.
#[tauri::command]
pub async fn set_canvas_ground(
    app: AppHandle,
    label: String,
    bottom: f64,
    radius: f64,
) -> WisResult<()> {
    crate::canvas::page::set_ground(&app, &label, bottom, radius);
    Ok(())
}

/// Apply a CSS-style corner radius to a tab's native webview surface
/// (macOS CALayer / Windows WebView2 region; no-op elsewhere). The chrome
/// derives the radius from the Corners design setting via `--radius-scale`.
#[tauri::command]
pub async fn set_webview_corner_radius(
    app: AppHandle,
    label: String,
    radius: f64,
) -> WisResult<()> {
    let webview = app
        .webviews()
        .get(&label)
        .cloned()
        .ok_or_else(|| WisError::InvalidInput {
            message: format!("no webview labelled {label}"),
        })?;

    #[cfg(target_os = "macos")]
    if !crate::chrome::pane_container::set_corner_radius(&webview, radius) {
        use objc2::msg_send;
        use objc2::runtime::AnyObject;

        webview
            .with_webview(move |w| unsafe {
                let wkwebview: *mut AnyObject = w.inner() as *mut AnyObject;
                if wkwebview.is_null() {
                    return;
                }

                // Force the view to be layer-backed.
                let _: () = msg_send![wkwebview, setWantsLayer: true];

                let layer: *mut AnyObject = msg_send![wkwebview, layer];
                if layer.is_null() {
                    return;
                }

                // Round + clip.
                let _: () = msg_send![layer, setCornerRadius: radius];
                let _: () = msg_send![layer, setMasksToBounds: true];
            })
            .map_err(|err| WisError::InvalidInput {
                message: format!("with_webview failed: {err}"),
            })?;
    }

    #[cfg(windows)]
    crate::platform::win_webview2::set_corner_radius(&webview, radius);

    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = webview;
        let _ = radius;
    }

    Ok(())
}

/// `WebKitErrorFrameLoadInterruptedByPolicyChange`: the engine abandoned a
/// provisional navigation on a policy decision (it became a download, or was
/// cancelled), so nothing commits and the tab keeps showing its current page.
const FRAME_LOAD_INTERRUPTED: i64 = 102;

/// The webview's live document title (macOS; `None` elsewhere or when empty).
fn read_document_title<R: tauri::Runtime>(webview: &tauri::webview::Webview<R>) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        use objc2::msg_send;
        use objc2::runtime::AnyObject;

        let (tx, rx) = std::sync::mpsc::sync_channel::<String>(1);
        let _ = webview.with_webview(move |w| unsafe {
            let wk: *mut AnyObject = w.inner() as *mut AnyObject;
            if wk.is_null() {
                return;
            }

            let title: *mut AnyObject = msg_send![wk, title];
            if title.is_null() {
                return;
            }

            let utf8: *const std::os::raw::c_char = msg_send![title, UTF8String];
            if utf8.is_null() {
                return;
            }

            let _ = tx.send(
                std::ffi::CStr::from_ptr(utf8)
                    .to_string_lossy()
                    .into_owned(),
            );
        });

        rx.recv_timeout(std::time::Duration::from_millis(100))
            .ok()
            .filter(|title| !title.is_empty())
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = webview;
        None
    }
}

pub(crate) fn is_loading<R: tauri::Runtime>(webview: &tauri::webview::Webview<R>) -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2::msg_send;
        use objc2::runtime::AnyObject;

        let (tx, rx) = std::sync::mpsc::sync_channel::<bool>(1);
        let _ = webview.with_webview(move |w| unsafe {
            let wk: *mut AnyObject = w.inner() as *mut AnyObject;
            if !wk.is_null() {
                let loading: bool = msg_send![wk, isLoading];
                let _ = tx.send(loading);
            }
        });
        rx.recv_timeout(std::time::Duration::from_millis(100))
            .unwrap_or(false)
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = webview;
        false
    }
}

/// Drop a tab whose only navigation was abandoned before anything rendered:
/// closed when the workspace has other tabs, else reset to the new-tab page.
fn with_blank_tab_dropped(
    s: &wis_core::BrowserState,
    tab_id: TabId,
) -> WisResult<wis_core::BrowserState> {
    let workspace_id = s.tab(tab_id)?.workspace_id;
    if s.workspace(workspace_id)?.tab_order.len() > 1 {
        s.with_tab_closed(tab_id)
    } else {
        s.with_navigated_tab(tab_id, "about:blank")
            .map(|(next, _)| next)
    }
}
