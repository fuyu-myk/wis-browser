// macOS is the primary platform and keeps the strict dead-code gate.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

mod ai;
mod canvas;
mod chrome;
mod commands;
mod data;
mod error_compat;
mod extensions;
mod pages;
mod platform;
mod protection;
mod save_coalescer;
mod state;
mod system;
mod tabs;
pub mod translation;
mod vault;
mod video_popout;

use std::sync::Arc;

use tauri::Manager;
use wis_core::BrowserState;
use wis_network::filter_lists;
use wis_network::TrackerBlocker;
use wis_storage::{SqliteStorage, Storage, StorageError};

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    canvas::document_text::serve_child();
    canvas::deck::serve_child();
    canvas::table::serve_child();
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,wis_network=debug"));
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .with_writer(std::io::stderr)
        .finish();
    let _ = tracing::subscriber::set_global_default(subscriber);
    platform::webview_prefs::keep_ipc_global_off_remote_pages();
    #[cfg(target_os = "macos")]
    platform::webkit_features::install_configuration_hook();

    let mut builder = tauri::Builder::default();

    #[cfg(any(windows, target_os = "linux"))]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            system::default_browser::handle_external_urls(app, argv.into_iter().skip(1));
            if let Some(window) = app.get_webview_window("main") {
                if let Err(err) = window.set_focus() {
                    log::warn!("focus after second-instance launch failed: {err}");
                }
            }
        }));
    }

    #[cfg(windows)]
    {
        builder = builder.plugin(chrome::overlay_focus::plugin());
    }

    builder = builder.register_asynchronous_uri_scheme_protocol(
        canvas::page::SCHEME,
        canvas::page::handle_request,
    );
    #[cfg(windows)]
    platform::proxied_folder::install();
    #[cfg(windows)]
    wry::set_profile_name_hook(Box::new(|label| {
        canvas::page::is_canvas_tab(label).then(|| canvas::page::WINDOWS_PROFILE.to_string())
    }));

    builder = builder
        .register_asynchronous_uri_scheme_protocol(
            "wis-asset",
            data::wallpapers::handle_asset_request,
        )
        .plugin(
            tauri_plugin_log::Builder::default()
                .level(if cfg!(debug_assertions) {
                    log::LevelFilter::Debug
                } else {
                    log::LevelFilter::Warn
                })
                .build(),
        );

    // Auto-update is desktop-only: the updater verifies signed bundles against
    // the public key in tauri.conf.json (driven by `system::updates`).
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }

    builder
        .manage(system::updates::Updates::default())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("could not resolve app data directory");
            std::fs::create_dir_all(&data_dir)?;
            vault::store::keep_sealed_key_in(&data_dir);
            let db_path = data_dir.join("wis.db");

            log::info!("opening database at {}", db_path.display());
            let (storage, browser_state, origin) = match open_profile(&data_dir, &db_path) {
                Ok(opened) => opened,
                Err(fault) => refuse_to_launch(&fault, &db_path),
            };

            let storage: Arc<dyn Storage> = Arc::new(storage);

            // Pick the initial filter list: cached EasyPrivacy however old,
            // otherwise the bundled fallback.
            let filter_cache_dir = data_dir.join("filter_lists");
            let (filter_text, _source) = filter_lists::load_cached_or_default(&filter_cache_dir);
            // Cache-aware build: a warm launch deserializes the compiled
            // engine instead of re-parsing the whole filter list.
            let sub_urls = browser_state.settings.subscribed_lists();
            let (tracker_blocker, content_rules) = match protection::filter_engine::build(
                &filter_cache_dir,
                &filter_text,
                &protection::filter_engine::Subscriptions::of(&browser_state.settings),
            ) {
                Ok((blocker, rules)) => (Arc::new(blocker), rules),
                Err(err) => {
                    log::error!(
                        "failed to build tracker blocker ({err}); falling back to empty list"
                    );
                    (
                        Arc::new(TrackerBlocker::empty()),
                        protection::content_filter::build_rule_specs_from(
                            &[std::sync::Arc::from(filter_text.as_str())],
                            None,
                            None,
                        ),
                    )
                }
            };
            let resolver = std::sync::Arc::new(wis_network::SwappableResolver::new(
                state::build_resolver(browser_state.settings.doh_resolver.as_deref()),
            ));
            let auto_update = browser_state.settings.filter_list_auto_update;
            let initial_keybindings = browser_state.settings.keybindings.clone();
            let primary_workspace = browser_state.active_workspace_id;
            let restored_tab_ids: Vec<wis_core::TabId> =
                browser_state.tabs.iter().map(|t| t.id).collect();

            app.manage(AppState::new(
                browser_state,
                storage,
                tracker_blocker,
                resolver,
                filter_cache_dir.clone(),
                content_rules,
            ));

            // Restore persisted per-workspace window geometry into the cache
            // before any window opens (secondary windows read it at build time).
            {
                let state = app.state::<AppState>();
                if let Ok(Some(json)) = state.storage.get_meta(state::WINDOW_GEOMETRY_META) {
                    state.load_window_geometry(state::parse_window_geometry(&json));
                }
            }

            // Seed persisted per-tab sessions (WKWebView `interactionState`) so
            // each tab restores its full back/forward history + scroll on its
            // first webview creation.
            {
                let state = app.state::<AppState>();
                if let Err(err) = state.storage.purge_tab_sessions_except(&restored_tab_ids) {
                    log::warn!("purge orphaned tab sessions: {err}");
                }
                if let Some(dir) = tabs::preview::previews_dir(app.handle()) {
                    tabs::preview::purge_except(&dir, &restored_tab_ids);
                }

                match state.storage.load_tab_sessions() {
                    Ok(sessions) if !sessions.is_empty() => {
                        let restored: std::collections::HashSet<wis_core::TabId> =
                            restored_tab_ids.iter().copied().collect();
                        match state.pending_restore_states.try_lock() {
                            Ok(mut guard) => {
                                for (id, blob) in sessions {
                                    if restored.contains(&id) {
                                        guard.insert(id, blob);
                                    }
                                }
                            }
                            Err(_) => {
                                log::warn!("pending_restore_states busy at startup; not seeded")
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(err) => log::warn!("load persisted tab sessions: {err}"),
                }
            }

            // The main window is created hidden (`visible: false`): revealed after
            // sized/positioned according to its workspace's saved geometry.
            if let Some(main) = app.get_webview_window("main") {
                if let Some(g) = app
                    .state::<AppState>()
                    .window_geometry_for(primary_workspace)
                {
                    let _ = main.set_size(tauri::LogicalSize::new(g.width, g.height));
                    let _ = main.set_position(tauri::LogicalPosition::new(g.x, g.y));
                }
                let app_handle = app.handle().clone();

                main.on_window_event(move |event| {
                    match event {
                        // Same page teardown as secondary windows (windows.rs).
                        tauri::WindowEvent::CloseRequested { api, .. } => {
                            if chrome::window_close::hold(&app_handle, "main") {
                                api.prevent_close();
                            } else {
                                platform::webview_close::terminate_window_pages(
                                    &app_handle,
                                    "main",
                                );
                            }
                        }
                        tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                            chrome::multi_window::record_window_geometry(&app_handle, "main");
                        }
                        _ => {}
                    }
                });

                // Windows glass applied by Mica.
                #[cfg(windows)]
                let _ = main.set_effects(chrome::multi_window::chrome_window_effects());

                // Forward the boot activation's frame-level WM_SETFOCUS (and
                // every later one) into a webview, before the window can gain
                // focus for the first time; see `win_focus`.
                #[cfg(windows)]
                if let Some(win) = app.get_window("main") {
                    platform::win_focus::install(&win);
                }

                let _ = main.show();

                // On Windows, show() alone may leave the window shown but not
                // focused, and keyboard focus only reaches a WebView2 once the
                // window has it (the chrome also calls focus_self on mount for
                // the webview-level half; see useKeybindCapture).
                #[cfg(windows)]
                let _ = main.set_focus();
            }

            // Clear any private-workspace WebView2 data folders a previous run left behind.
            #[cfg(windows)]
            commands::sweep_ephemeral_webview_data(app.handle());
            // Remove what deleted containers left on disk.
            data::container_data::remove_queued(app.handle(), origin == StateOrigin::Disk);
            #[cfg(target_os = "linux")]
            data::container_data::remove_shared_canvas_store(app.handle());

            // Drop compiled rule lists from previous filter-list versions so
            // the WebKit store doesn't accumulate stale entries forever, and
            // ready the current ones for the tabs about to be restored.
            {
                let state = app.state::<AppState>();
                protection::content_filter::prune_stale_rule_lists(state.wis_rule_list_ids());
                let lists = state.each_rule_list();
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    use protection::content_filter::{ready, REFRESH_WAIT};
                    ready(&handle, lists, false, REFRESH_WAIT).await;
                });
            }

            // Background EasyPrivacy refresh. Runs once per launch when the
            // setting is on and the cache is stale; failures only log so
            // offline launches still proceed with the bundled fallback.
            let subs_stale = sub_urls
                .iter()
                .any(|u| filter_lists::fetch::subscription_is_stale(&filter_cache_dir, u));
            if auto_update
                && (filter_lists::fetch::cache_is_stale(&filter_cache_dir)
                    || filter_lists::fetch::easylist_cache_is_stale(&filter_cache_dir)
                    || filter_lists::fetch::resources_are_stale(&filter_cache_dir)
                    || subs_stale)
            {
                let handle = app.handle().clone();
                let sub_urls = sub_urls.clone();
                tauri::async_runtime::spawn(async move {
                    if filter_lists::fetch::cache_is_stale(&filter_cache_dir) {
                        if let Err(err) =
                            filter_lists::fetch::refresh_easyprivacy(&filter_cache_dir).await
                        {
                            log::warn!("filter_lists: easyprivacy refresh failed: {err}");
                        }
                    }
                    if filter_lists::fetch::easylist_cache_is_stale(&filter_cache_dir) {
                        if let Err(err) =
                            filter_lists::fetch::refresh_easylist(&filter_cache_dir).await
                        {
                            log::warn!("filter_lists: easylist refresh failed: {err}");
                        }
                    }
                    if filter_lists::fetch::resources_are_stale(&filter_cache_dir) {
                        if let Err(err) =
                            filter_lists::fetch::refresh_resources(&filter_cache_dir).await
                        {
                            log::warn!("filter_lists: resources refresh failed: {err}");
                        }
                    }
                    for url in &sub_urls {
                        if filter_lists::fetch::subscription_is_stale(&filter_cache_dir, url) {
                            if let Err(err) =
                                filter_lists::fetch::refresh_subscription(&filter_cache_dir, url)
                                    .await
                            {
                                log::warn!("filter_lists: subscription refresh failed: {err}");
                            }
                        }
                    }

                    // One rebuild picks up whatever landed.
                    let state = handle.state::<AppState>();
                    if let Err(err) = commands::rebuild_filter_lists(&handle, &state).await {
                        log::warn!("filter_lists: rebuild after refresh failed: {err}");
                    }
                });
            }

            #[cfg(target_os = "macos")]
            apply_transparent_chrome_webview(app);

            // Native menu + accelerator wiring.
            let effective_keymap = wis_core::effective_keymap(&initial_keybindings);
            if let Err(err) = chrome::menu::install_menu(app, &effective_keymap) {
                log::error!("menu install failed: {err}");
            }

            // Native click-to-focus for split panes.
            chrome::pane_focus::install(app.handle());

            // Trackpad scroll-phase monitor (macOS; no-op elsewhere).
            tabs::swipe_nav::install_phase_monitor(app.handle());

            // PDFs and attachment responses download instead of rendering in
            // WebKit's viewer.
            #[cfg(target_os = "macos")]
            wry::set_main_frame_download_policy(&["application/pdf"], true);

            // App handle for the native "Save password?" capture handler.
            vault::capture::set_app_handle(app.handle().clone());
            #[cfg(target_os = "macos")]
            pages::preferences::install_hook(app.handle().clone());
            #[cfg(target_os = "linux")]
            tabs::autoplay::install_hook(app.handle().clone());
            #[cfg(target_os = "macos")]
            protection::page_blocks::install(app.handle().clone());
            #[cfg(any(target_os = "macos", windows))]
            protection::clean_links::install(app.handle().clone());
            vault::signup::set_app_handle(app.handle().clone());

            // App handle for the AI page-text channel's native handler.
            pages::text::set_app_handle(app.handle().clone());
            pages::context_menu::set_app_handle(app.handle().clone());
            pages::source::set_app_handle(app.handle().clone());

            // App handle for the assistant's web-fetch dispatchers.
            #[cfg(any(windows, target_os = "linux"))]
            ai::fetch::set_app_handle(app.handle().clone());

            // App handle for the native Opt+click "Peek" handler.
            chrome::peek::set_app_handle(app.handle().clone());

            // App handle for the link-open handler.
            pages::link_open::set_app_handle(app.handle().clone());

            // A first launch's argv can itself carry a URL (Wis started by a
            // link click); queued until the chrome drains it.
            #[cfg(any(windows, target_os = "linux"))]
            system::default_browser::handle_external_urls(
                app.handle(),
                std::env::args_os()
                    .skip(1)
                    .filter_map(|a| a.into_string().ok()),
            );

            // App handle for the cosmetic-filtering handler.
            protection::cosmetic::set_app_handle(app.handle().clone());

            // App handle for the native click navigation-guard handler.
            protection::navguard::set_app_handle(app.handle().clone());

            // App handle for the video-popout message handler.
            video_popout::set_app_handle(app.handle().clone());

            // App handle for the popup hover-guard.
            chrome::hover_guard::set_app_handle(app.handle().clone());

            system::wake::install(app.handle());

            // App handle for the camera/microphone consent message handler.
            protection::permissions::set_app_handle(app.handle().clone());

            // App handle for the popup open-in-app navigation delegate.
            system::app_launch::set_app_handle(app.handle().clone());
            #[cfg(target_os = "macos")]
            system::http_auth::install(app.handle().clone());
            #[cfg(target_os = "macos")]
            system::page_dialogs::install(app.handle().clone());
            #[cfg(target_os = "macos")]
            system::page_close::install();
            #[cfg(target_os = "linux")]
            system::app_launch::install_popup_hook();

            // App handle for the find-in-page match-count delegate.
            pages::find::set_app_handle(app.handle().clone());

            // App handle for the page-side keyboard-shortcut forwarder.
            chrome::keybind::set_app_handle(app.handle().clone());
            #[cfg(target_os = "macos")]
            chrome::keybind::offer_page_first_combos_to_tabs();

            // App handle for the native page-load failure callbacks.
            #[cfg(any(windows, target_os = "linux"))]
            tabs::load_failure::set_app_handle(app.handle().clone());

            // Per-tab audibility poll (tab audio icons + click-to-mute).
            tabs::audio::start_poll(app.handle().clone());
            tabs::archive::start(app.handle().clone());
            #[cfg(target_os = "macos")]
            data::downloads::engine::watch(app.handle());
            #[cfg(target_os = "macos")]
            tabs::busy::start(app.handle().clone());
            data::usage::start(app.handle().clone());
            canvas::page::start(app.handle().clone());
            #[cfg(target_os = "macos")]
            extensions::start(app.handle());

            data::cookies::snapshots::start(app.handle());
            system::proxy_idle::start(app.handle());
            system::updates::start(app.handle());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::set_workspace_background,
            commands::set_workspace_icon,
            commands::set_tab_folder_icon,
            data::wallpapers::import_wallpaper,
            data::scene_files::list_scene_files,
            data::scene_files::check_scene_file,
            data::scene_files::add_scene_file,
            data::scene_files::read_scene_file,
            data::scene_files::remove_scene_file,
            data::weather::scene_weather,
            data::themes::set_active_theme,
            data::themes::export_theme,
            data::themes::import_theme,
            data::themes::encode_theme_code,
            data::themes::decode_theme_code,
            data::backup::export_backup,
            data::backup::import_backup,
            commands::set_workspace_custom_accent,
            commands::get_browser_state,
            commands::get_workspace,
            commands::get_tab,
            commands::get_settings,
            commands::get_history,
            commands::delete_history,
            commands::clear_history,
            data::cookies::clear_site_data,
            data::cookies::list_site_data,
            data::cookies::delete_site_data,
            vault::passwords::vault_status,
            vault::passwords::vault_unlock,
            vault::passwords::vault_lock,
            vault::recovery::vault_recovery_key,
            vault::recovery::vault_set_recovery_key,
            vault::recovery::vault_remove_recovery_key,
            vault::recovery::vault_recover,
            vault::recovery::vault_reset,
            vault::store::vault_create_password,
            vault::addresses::address_list,
            vault::addresses::address_any,
            vault::address_field::address_fill,
            vault::address_field::release_address_field,
            vault::address_field::card_fill::card_fill,
            vault::address_save::address_capture_pending,
            vault::address_save::address_capture_save,
            vault::address_save::address_capture_match,
            vault::address_save::address_capture_update,
            vault::address_save::address_capture_dismiss,
            vault::address_save::address_capture_hush,
            vault::addresses::address_save,
            vault::addresses::address_delete,
            vault::cards::card_list,
            vault::cards::card_details,
            vault::cards::card_save,
            vault::cards::card_delete,
            vault::card_save::card_capture_pending,
            vault::card_save::card_capture_save,
            vault::card_save::card_capture_dismiss,
            vault::card_save::card_capture_hush,
            vault::store::vault_unlock_password,
            vault::store::vault_change_password,
            vault::passwords::vault_list,
            vault::passwords::vault_save,
            vault::passwords::vault_reveal,
            vault::passwords::generate_password,
            vault::passwords::vault_check_breaches,
            vault::passwords::vault_delete,
            vault::passwords::vault_has_credentials,
            vault::csv::vault_import_csv,
            vault::csv::vault_export_csv,
            vault::passwords::autofill_candidates,
            vault::passwords::autofill_fill,
            vault::passwords::generate_password_for_field,
            data::suggest::get_url_suggestions,
            data::suggest::record_search,
            data::suggest::delete_search,
            vault::capture::capture_save,
            vault::capture::capture_dismiss,
            vault::capture::capture_pending,
            commands::create_workspace,
            commands::create_private_workspace,
            commands::rename_workspace,
            commands::delete_workspace,
            commands::recolor_workspace,
            commands::set_active_workspace,
            commands::set_container_privacy_mode,
            commands::set_container_upstream,
            commands::set_workspace_container,
            commands::create_workspace_container,
            commands::create_container,
            commands::rename_container,
            commands::delete_container,
            commands::test_upstream,
            commands::tor_available,
            commands::create_tab,
            commands::create_loose_tab,
            commands::create_background_tab,
            commands::create_related_tab,
            commands::split_pane,
            commands::split_pane_with,
            commands::replace_pane_leaf,
            commands::set_pane_ratio,
            commands::unsplit_panes,
            commands::close_tab,
            commands::restore_closed_tab,
            commands::reopen_closed_tab,
            commands::list_closed_tabs,
            commands::forget_closed_tab,
            commands::clear_closed_tabs,
            commands::move_tab_to_new_window,
            commands::move_tab_to_workspace,
            commands::tab_hard_reload,
            commands::tab_zoom,
            commands::zoom_forget_site,
            protection::site_protection::tab_set_site_protection,
            protection::hardening::set_container_lockdown,
            protection::site_protection::site_protection_session,
            protection::page_blocks::tab_page_blocks,
            commands::reorder_tabs,
            commands::pin_tab,
            commands::create_tab_folder,
            commands::rename_tab_folder,
            commands::recolor_tab_folder,
            commands::set_tab_folder_collapsed,
            commands::delete_tab_folder,
            commands::reorder_tab_folders,
            commands::assign_tab_to_folder,
            commands::select_tab_folder,
            commands::set_active_tab,
            commands::navigate_tab,
            commands::set_webview_corner_radius,
            commands::set_canvas_ground,
            commands::create_tab_webview,
            commands::close_tab_webview,
            commands::set_tab_webview_bounds,
            commands::webview_url,
            commands::sync_tab_url,
            commands::update_tab_title,
            commands::update_tab_loading,
            commands::tab_reload,
            commands::tab_stop,
            commands::tab_set_reader,
            translation::command::tab_set_translated,
            commands::tab_go_back,
            commands::tab_go_forward,
            tabs::preview::stash_tab_preview,
            tabs::preview::capture_tab_preview,
            commands::update_settings,
            commands::apply_shortcuts,
            commands::check_url_policy,
            commands::resolve_hostname,
            commands::set_window_icon,
            commands::set_dock_icon,
            commands::refresh_filter_lists,
            system::external::open_in_external_browser,
            system::updates::update_status,
            system::updates::update_check_now,
            system::updates::update_dismiss,
            system::updates::update_restart,
            system::default_browser::default_browser_status,
            system::default_browser::set_default_browser,
            system::default_browser::drain_external_urls,
            system::default_browser::route_external_link,
            system::clipboard::copy_text,
            system::clipboard::clean_link,
            protection::clean_links::clean_followed_link,
            system::memory::list_webview_memory,
            commands::start_element_picker,
            commands::import_userscript,
            data::downloads::list_downloads,
            data::downloads::cancel_download,
            data::downloads::remove_download,
            data::downloads::remove_downloads,
            data::downloads::open_download,
            data::downloads::reveal_download,
            tabs::interaction_state::tab_interaction_state,
            tabs::handover::set_tab_webview_shown,
            tabs::session::persist_tab_session,
            pages::find::tab_find_string,
            pages::find::tab_find_clear,
            pages::print::print_active_tab,
            pages::screenshot::capture_to_clipboard,
            pages::devtools::inspect_tab,
            pages::archive::save_page_archive,
            pages::image::copy_image,
            canvas::send::canvas_targets,
            canvas::send::send_to_canvas,
            canvas::send::send_image_to_canvas,
            pages::context_menu::clear_menu_selection,
            vault::signup::fill_generated_password,
            vault::signup::signup_field,
            vault::signup::release_signup_field,
            pages::source::capture_page_source,
            pages::source::page_source,
            pages::image::save_image_as,
            pages::save_url::save_url_as,
            pages::screenshot::save_last_screenshot,
            chrome::peek::open_peek,
            chrome::peek::set_peek_bounds,
            chrome::peek::close_peek,
            chrome::peek::peek_set_reader,
            chrome::peek::peek_go_back,
            chrome::peek::peek_go_forward,
            chrome::peek::peek_reload,
            chrome::widget_panel::open_widget_panel,
            chrome::widget_panel::show_widget_panel,
            chrome::widget_panel::hide_widget_panel,
            chrome::widget_panel::set_widget_panel_bounds,
            chrome::widget_panel::close_widget_panel,
            chrome::widget_panel::close_all_widget_panels,
            chrome::widget_panel::list_widget_panels,
            chrome::widget_panel::reload_widget_panel,
            chrome::widget_panel::navigate_widget_panel,
            video_popout::open_video_popout,
            video_popout::close_video_popout,
            tabs::audio::set_tab_muted,
            tabs::audio::tab_audio_state,
            tabs::busy::tab_busy_state,
            chrome::widget_panel::set_widget_panel_muted,
            chrome::widget_panel::widget_panel_muted,
            chrome::multi_window::new_window,
            chrome::multi_window::open_url_in_new_window,
            chrome::multi_window::free_workspaces,
            chrome::multi_window::restore_session_windows,
            tabs::swipe_nav::set_swipe_accent,
            protection::navguard::nav_guard_proceed,
            ai::chat::ai_set_key,
            ai::chat::ai_key_present,
            ai::chat::ai_clear_key,
            ai::chat::ai_chat,
            ai::chat::ai_cancel,
            ai::chat::ai_assess_link,
            ai::models::ai_list_models,
            extensions::extensions_supported,
            extensions::extension_choose,
            extensions::extension_install,
            extensions::extension_discard,
            extensions::extension_remove,
            extensions::extension_set_container,
            extensions::extension_set_private,
            extensions::extension_set_pinned,
            extensions::extension_actions,
            extensions::extension_run,
            extensions::extension_open_options,
            extensions::access::extension_answer_permission,
            extensions::access::extension_granted_abilities,
            extensions::access::extension_revoke_granted,
            extensions::access::extension_set_site_access,
            extensions::access::extension_set_site,
            extensions::access::extension_set_site_here,
            extensions::store::extension_store_offer,
            extensions::store::extension_stage_from_store,
            extensions::updates::extension_check_updates,
            extensions::updates::extension_approve_update,
            extensions::linking::extension_link_store,
            extensions::linking::extension_decline_listing,
            extensions::extension_dismiss_popup,
            ai::fetch::ai_web_search,
            ai::fetch::ai_web_fetch,
            ai::actions::ai_preview_tabs,
            ai::actions::ai_preview_urls,
            ai::actions::ai_open_tabs,
            ai::actions::ai_switch_tab,
            ai::actions::ai_close_tabs,
            ai::actions::ai_group_tabs,
            ai::local::ai_list_tabs,
            ai::local::ai_resolve_tab,
            ai::local::ai_search_history,
            ai::local::ai_search_bookmarks,
            pages::text::request_page_text,
            protection::permissions::resolve_media_permission,
            system::app_launch::app_launch_decide,
            system::http_auth::http_auth_respond,
            system::page_dialogs::page_dialog_respond,
            data::bookmarks::list_bookmark_folders,
            data::bookmarks::list_bookmarks,
            data::bookmarks::create_bookmark_folder,
            data::bookmarks::rename_bookmark_folder,
            data::bookmarks::reorder_bookmark_folders,
            data::bookmarks::delete_bookmark_folder,
            data::bookmarks::add_bookmark,
            data::bookmarks::move_bookmark,
            data::bookmarks::set_bookmark_pinned,
            data::bookmarks::reorder_pinned_bookmarks,
            data::bookmarks::reorder_bookmarks,
            data::bookmarks::delete_bookmark,
            data::bookmarks::export_bookmarks_html,
            data::bookmarks::import_bookmarks_html,
            data::browser_import::list_import_sources,
            data::browser_import::import_browser_bookmarks,
            data::browser_import::import_browser_history,
            data::usage::usage_summary,
            chrome::overlay::focus_webview,
            chrome::overlay::focus_self,
            platform::announce::announce,
            chrome::overlay::ensure_overlay,
            chrome::overlay::set_overlay_bounds,
            chrome::overlay::set_overlay_position,
            chrome::overlay::size_overlay,
            chrome::overlay::hide_overlay,
            chrome::overlay::cursor_in_window,
            chrome::overlay::promote_overlay,
            data::favicons::get_favicon_data_url,
            data::favicons::favicon_origin_hash,
            data::favicons::prefetch_favicon,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            // Flush any debounced state save before the process goes away, so
            // the coalescer's quiet-period window can never lose the last
            // mutations of a session.
            if matches!(
                event,
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
            ) {
                flush_before_exit(app_handle);
                canvas::page::quit(app_handle);
            }
            if matches!(event, tauri::RunEvent::Exit) {
                system::http_auth::cancel_all();
                system::page_dialogs::cancel_all();
                system::page_close::settle_all();
            }

            if let tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Focused(focused),
                ..
            } = &event
            {
                data::usage::window_focused(app_handle, label, *focused);
                system::app_launch::window_focused(label, *focused);

                #[cfg(target_os = "macos")]
                if let Some(workspace) = app_handle
                    .state::<AppState>()
                    .window_workspace(label)
                    .filter(|_| *focused)
                {
                    extensions::focus(app_handle, workspace);
                }
            }

            // The floating video popout must not outlive the main window
            // (its chrome orchestration dies with it); without this the
            // orphaned popout would also keep the app alive.
            if let tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Destroyed,
                ..
            } = &event
            {
                if label == "main" {
                    chrome::multi_window::prompts_closed_with(app_handle, label);
                    video_popout::close_popout_window(app_handle);
                    if let Some(id) = app_handle.state::<AppState>().window_workspace("main") {
                        chrome::multi_window::release_shown(app_handle, "main", id);
                    }
                    app_handle.state::<AppState>().main_window_closed();
                }
            }

            // Links opened from other apps (Wis as the default browser)
            // arrive as Apple Events; queued until the chrome can open tabs.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &event {
                system::default_browser::handle_external_urls(
                    app_handle,
                    urls.iter().map(|u| u.to_string()),
                );
            }
        });
}

/// A profile that refuses to launch over, because launching would either lose
/// data or pretend a broken profile is fine.
#[derive(Debug)]
enum ProfileFault {
    /// Written by a build newer than this one.
    TooNew { found: usize, supported: usize },
    /// Passes SQLite's integrity check but still would not open.
    Unreadable(String),
    /// Opens, but its saved workspaces or settings do not read.
    StateUnreadable(String),
}

/// Tells the user why this profile cannot open, then quits without touching it.
fn refuse_to_launch(fault: &ProfileFault, db_path: &std::path::Path) -> ! {
    let message = fault.user_message(db_path);
    log::error!("refusing to launch: {message}");
    system::fatal_dialog::show("Wis cannot open this profile", &message);
    std::process::exit(1);
}

impl ProfileFault {
    /// Message shown to the user before the app quits. Actionable without a
    /// console.
    fn user_message(&self, db_path: &std::path::Path) -> String {
        match self {
            Self::TooNew { found, supported } => format!(
                "This profile was created by a newer version of Wis \
                 (profile format v{found}; this build understands v{supported}).\n\n\
                 Your data is safe and untouched. Update Wis, or launch the newer \
                 build, to open it.\n\n{}",
                db_path.display()
            ),
            Self::Unreadable(err) => format!(
                "Wis could not open your profile, but the file is undamaged. \
                 \n\n{err}\n\n{}",
                db_path.display()
            ),
            Self::StateUnreadable(err) => format!(
                "Wis could not read the workspaces or settings saved in this profile. A newer \
                 version of Wis may have saved them.\n\n\
                 Your data is safe and untouched. Launch the newer build to open it, \
                 or move the profile aside to start fresh.\n\n{err}\n\n{}",
                db_path.display()
            ),
        }
    }
}

/// A locked database is transient and undamaged: another process may hold it
/// for a moment during launch. Retry before concluding anything.
const OPEN_ATTEMPTS: usize = 5;
const OPEN_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(200);

fn open_with_retry(db_path: &std::path::Path) -> Result<SqliteStorage, StorageError> {
    for attempt in 1..=OPEN_ATTEMPTS {
        match SqliteStorage::open(db_path) {
            Err(err) if err.is_transient() && attempt < OPEN_ATTEMPTS => {
                log::warn!("state DB busy ({err}); retrying ({attempt}/{OPEN_ATTEMPTS})");
                std::thread::sleep(OPEN_RETRY_DELAY);
            }
            other => return other,
        }
    }

    unreachable!("loop returns on its final attempt")
}

/// Move `wis.db` and its WAL sidecars aside under a shared timestamp.
///
/// The sidecars travel *with* the database rather than being deleted: a WAL can
/// hold committed transactions that have not been checkpointed yet.
fn set_aside(data_dir: &std::path::Path, db_path: &std::path::Path) -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let target = format!("wis.db.corrupt-{stamp}");

    for suffix in ["-wal", "-shm"] {
        let sidecar = data_dir.join(format!("wis.db{suffix}"));
        if sidecar.exists() {
            let _ = std::fs::rename(&sidecar, data_dir.join(format!("{target}{suffix}")));
        }
    }
    let _ = std::fs::rename(db_path, data_dir.join(&target));

    target
}

/// Open the state DB resiliently. A profile is only ever set aside when SQLite
/// itself says the file is damaged; every other failure leaves the file
/// untouched:
///  1. Open the primary DB, retrying while it is merely busy.
///  2. A profile from a newer build, or an intact-but-unopenable one, is a
///     [`ProfileFault`]: report it and let the caller refuse to launch.
///  3. Only genuine corruption sets the file aside (with its WAL sidecars) and
///     restores from `wis.db.bak`, falling back to a fresh profile.
fn open_storage_resilient(
    data_dir: &std::path::Path,
    db_path: &std::path::Path,
) -> Result<SqliteStorage, ProfileFault> {
    let open_err = match open_with_retry(db_path) {
        Ok(storage) => return Ok(storage),
        Err(err) => err,
    };

    if let StorageError::ProfileTooNew { found, supported } = open_err {
        log::error!("profile is from a newer build (v{found} > v{supported}); leaving it alone");
        return Err(ProfileFault::TooNew { found, supported });
    }

    if db_path.exists() && wis_storage::is_intact(db_path) {
        log::error!("state DB failed to open ({open_err}) but is intact; leaving it alone");
        return Err(ProfileFault::Unreadable(open_err.to_string()));
    }

    log::error!("state DB is corrupt ({open_err}); attempting recovery");
    let set_aside_as = set_aside(data_dir, db_path);
    log::warn!("corrupt profile kept as {set_aside_as}");

    let backup = data_dir.join("wis.db.bak");
    if backup.exists() && std::fs::copy(&backup, db_path).is_ok() {
        match open_with_retry(db_path) {
            Ok(storage) => {
                log::warn!("recovered previous session from backup");
                #[cfg(target_os = "macos")]
                data::extension_storage::keep_all(&storage);
                return Ok(storage);
            }
            Err(err) => log::error!("backup recovery failed ({err}); starting fresh"),
        }
        let _ = std::fs::remove_file(db_path);
    }

    let storage =
        open_with_retry(db_path).map_err(|err| ProfileFault::Unreadable(err.to_string()))?;
    #[cfg(target_os = "macos")]
    data::extension_storage::keep_all(&storage);
    Ok(storage)
}

/// Writes what is still waiting to be saved, before the process goes: on
/// quit, and before an update installs (on Windows the installer ends the
/// process itself).
pub(crate) fn flush_before_exit(app: &tauri::AppHandle) {
    let state = app.state::<state::AppState>();
    state.save_coalescer.flush(&state.storage);
    data::usage::flush_now(&state);
    canvas::page::flush_logged(state.storage.as_ref());
}

/// Where the hydrated state came from.
///
/// Only a profile that actually loaded is worth backing up.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StateOrigin {
    Disk,
    Fresh,
}

/// Opens the profile and reads its saved state, refreshing `wis.db.bak` only
/// from a state that loaded. A [`ProfileFault`] comes back before anything is
/// written, so the caller can refuse to launch with the profile as it was.
fn open_profile(
    data_dir: &std::path::Path,
    db_path: &std::path::Path,
) -> Result<(SqliteStorage, BrowserState, StateOrigin), ProfileFault> {
    let storage = open_storage_resilient(data_dir, db_path)?;
    let (state, origin) = hydrate_state(&storage)?;
    if origin == StateOrigin::Disk {
        if let Err(err) = storage.backup_to(&data_dir.join("wis.db.bak")) {
            log::warn!("session backup failed (non-fatal): {err}");
        }
    }
    Ok((storage, state, origin))
}

/// Load persisted state, falling back to defaults when there is none. A saved
/// state that does not read is a [`ProfileFault`], as starting fresh would
/// save over it. Logs the chosen path so a user can tell from the dev console
/// whether their data survived a restart.
fn hydrate_state(storage: &SqliteStorage) -> Result<(BrowserState, StateOrigin), ProfileFault> {
    let (state, origin) = match storage.load_state() {
        Ok(Some(state)) => {
            log::info!(
                "hydrated state from disk: {} workspaces, {} tabs",
                state.workspaces.len(),
                state.tabs.len(),
            );
            (state, StateOrigin::Disk)
        }
        Ok(None) => {
            log::info!("no persisted state found, starting with defaults");
            (BrowserState::new_first_run(), StateOrigin::Fresh)
        }
        Err(err) => return Err(ProfileFault::StateUnreadable(err.to_string())),
    };

    let mut healed = if cfg!(target_os = "macos") {
        state
    } else {
        state.without_lockdown()
    };
    // Heal any workspace that lost its tabs.
    let empty_workspace_ids: Vec<_> = healed
        .workspaces
        .iter()
        .filter(|w| w.tab_order.is_empty())
        .map(|w| w.id)
        .collect();

    for ws_id in empty_workspace_ids {
        match healed.with_new_tab(ws_id, "about:blank") {
            Ok((next, _)) => healed = next,
            Err(err) => log::warn!("could not seed tab for workspace {ws_id}: {err}"),
        }
    }

    let saved = storage.load_windowed_workspaces().unwrap_or_else(|err| {
        log::warn!("load windowed workspaces: {err}");
        Vec::new()
    });
    if let Some(id) = chrome::window_layout::relaunch_workspace(&healed, &saved) {
        if let Ok(next) = healed.with_active_workspace(id) {
            healed = next;
        }
    }

    if healed.settings.always_private {
        let (next, private_ws) =
            healed.with_new_private_workspace("Private".to_string(), wis_core::AccentColor::Ink);
        healed = next;
        match healed.with_new_tab(private_ws.id, "about:blank") {
            Ok((next, _)) => healed = next,
            Err(err) => log::warn!("could not seed tab for private workspace: {err}"),
        }
        if let Ok(next) = healed.with_active_workspace(private_ws.id) {
            healed = next;
        }
    }

    Ok((healed, origin))
}

/// Disable the window shadow so the liquid-glass chrome does not briefly flash a
/// solid backing during navigation. Per-window, so any new OS window can reuse it.
#[cfg(target_os = "macos")]
pub(crate) fn disable_chrome_window_shadow<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) {
    window.set_shadow(false).ok();
}

/// Apply the chrome transparency tweak to the startup `main` window at setup.
#[cfg(target_os = "macos")]
fn apply_transparent_chrome_webview(app: &tauri::App) {
    use tauri::Manager;

    let Some(window) = app.get_webview_window("main") else {
        log::warn!("chrome transparency: no 'main' window at setup time");
        return;
    };
    disable_chrome_window_shadow(&window);
}

#[cfg(test)]
mod profile_open_tests {
    use super::{open_profile, open_storage_resilient, set_aside, ProfileFault};
    use std::fs;
    use std::path::PathBuf;
    use wis_core::BrowserState;
    use wis_storage::{SqliteStorage, Storage};

    fn temp_data_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("wis-profile-open-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp data dir");
        dir
    }

    /// Stamp `user_version` straight into the SQLite header (bytes 60..64,
    /// big-endian), standing in for a profile written by a newer build. The
    /// header carries no checksum, so an in-place edit is safe.
    fn stamp_schema_version(db: &std::path::Path, version: u32) {
        let mut bytes = fs::read(db).expect("read DB");
        bytes[60..64].copy_from_slice(&version.to_be_bytes());
        fs::write(db, &bytes).expect("write stamped DB");
    }

    /// Set-aside database files, excluding their `-wal`/`-shm` sidecars.
    fn set_aside_files(dir: &std::path::Path) -> Vec<String> {
        fs::read_dir(dir)
            .expect("read data dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| {
                name.starts_with("wis.db.corrupt-")
                    && !name.ends_with("-wal")
                    && !name.ends_with("-shm")
            })
            .collect()
    }

    #[test]
    fn a_saved_state_that_does_not_read_refuses_the_launch_and_keeps_the_backup() {
        let dir = temp_data_dir("unreadable-state");
        let db = dir.join("wis.db");
        let backup = dir.join("wis.db.bak");
        let storage = SqliteStorage::open(&db).expect("create DB");
        storage
            .save_state(&BrowserState::new_with_defaults())
            .expect("save state");
        storage.backup_to(&backup).expect("back up");
        drop(storage);
        let backed_up = fs::read(&backup).expect("read backup");
        rusqlite::Connection::open(&db)
            .expect("open DB")
            .execute("UPDATE workspaces SET privacy_mode = 'paranoid'", [])
            .expect("write a newer build's value");

        match open_profile(&dir, &db) {
            Err(ProfileFault::StateUnreadable(err)) => {
                assert!(err.contains("privacy mode"), "{err}")
            }
            Err(other) => panic!("expected StateUnreadable, got {other:?}"),
            Ok(_) => panic!("expected the launch to be refused"),
        }
        assert_eq!(fs::read(&backup).expect("read backup"), backed_up);
        let kept: i64 = rusqlite::Connection::open(&db)
            .expect("open DB")
            .query_row(
                "SELECT COUNT(*) FROM workspaces WHERE privacy_mode = 'paranoid'",
                [],
                |row| row.get(0),
            )
            .expect("count");
        assert!(kept > 0, "the saved workspaces were replaced");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn healthy_profile_opens() {
        let dir = temp_data_dir("healthy");
        let db = dir.join("wis.db");
        drop(SqliteStorage::open(&db).expect("create DB"));

        assert!(open_storage_resilient(&dir, &db).is_ok());
        assert!(set_aside_files(&dir).is_empty());
    }

    #[test]
    fn profile_from_newer_build_is_never_set_aside() {
        let dir = temp_data_dir("too-new");
        let db = dir.join("wis.db");
        drop(SqliteStorage::open(&db).expect("create DB"));
        stamp_schema_version(&db, 9_999);
        let before = fs::read(&db).expect("read DB");

        match open_storage_resilient(&dir, &db) {
            Err(ProfileFault::TooNew { found, .. }) => assert_eq!(found, 9_999),
            Err(ProfileFault::Unreadable(err) | ProfileFault::StateUnreadable(err)) => {
                panic!("expected TooNew, got: {err}")
            }
            Ok(_) => panic!("expected the open to be refused"),
        }

        // The whole point: the profile is still there, byte for byte.
        assert!(set_aside_files(&dir).is_empty(), "profile was set aside");
        assert_eq!(fs::read(&db).expect("read DB"), before);
    }

    #[test]
    fn set_aside_moves_the_wal_sidecars_instead_of_deleting_them() {
        let dir = temp_data_dir("sidecars");
        let db = dir.join("wis.db");
        fs::write(&db, b"database").expect("write DB");
        fs::write(dir.join("wis.db-wal"), b"pending commits").expect("write WAL");
        fs::write(dir.join("wis.db-shm"), b"shared memory").expect("write SHM");

        let target = set_aside(&dir, &db);

        // A WAL can hold committed transactions the main file never received,
        // so it has to travel with the database rather than be deleted.
        assert_eq!(
            fs::read(dir.join(format!("{target}-wal"))).expect("read kept WAL"),
            b"pending commits"
        );
        assert_eq!(
            fs::read(dir.join(format!("{target}-shm"))).expect("read kept SHM"),
            b"shared memory"
        );
        assert_eq!(
            fs::read(dir.join(&target)).expect("read kept DB"),
            b"database"
        );

        assert!(!db.exists());
        assert!(!dir.join("wis.db-wal").exists());
        assert!(!dir.join("wis.db-shm").exists());
    }

    #[test]
    fn corrupt_profile_is_set_aside_and_launch_continues() {
        let dir = temp_data_dir("corrupt");
        let db = dir.join("wis.db");
        drop(SqliteStorage::open(&db).expect("create DB"));

        let mut bytes = fs::read(&db).expect("read DB");
        bytes[0..16].copy_from_slice(b"not-a-sqlite-db!");
        fs::write(&db, &bytes).expect("write garbled DB");

        assert!(
            open_storage_resilient(&dir, &db).is_ok(),
            "a corrupt profile should still start fresh"
        );
        assert_eq!(
            set_aside_files(&dir).len(),
            1,
            "the corrupt profile should be kept, not deleted"
        );
    }

    /// The recovered state may lack containers made since the backup, so
    /// their extension storage must never look left behind.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_recovered_profile_is_never_swept_for_extension_storage() {
        use wis_storage::Storage;

        let dir = temp_data_dir("recovered-sweep");
        let db = dir.join("wis.db");
        drop(SqliteStorage::open(&db).expect("create DB"));
        fs::copy(&db, dir.join("wis.db.bak")).expect("backup");
        let mut bytes = fs::read(&db).expect("read DB");
        bytes[0..16].copy_from_slice(b"not-a-sqlite-db!");
        fs::write(&db, &bytes).expect("write garbled DB");

        let Ok(storage) = open_storage_resilient(&dir, &db) else {
            panic!("the profile should recover");
        };
        let marked = storage.get_meta(crate::data::extension_storage::SWEPT_META);
        assert!(matches!(marked, Ok(Some(_))), "{marked:?}");

        let healthy = temp_data_dir("healthy-sweep");
        let db = healthy.join("wis.db");
        drop(SqliteStorage::open(&db).expect("create DB"));
        let Ok(storage) = open_storage_resilient(&healthy, &db) else {
            panic!("a healthy profile should open");
        };
        let marked = storage.get_meta(crate::data::extension_storage::SWEPT_META);
        assert!(
            matches!(marked, Ok(None)),
            "a healthy profile is still swept"
        );
    }
}

#[cfg(test)]
mod hydrate_tests {
    use super::hydrate_state;
    use wis_core::{AccentColor, BrowserState};
    use wis_storage::{SqliteStorage, Storage};

    fn saved(state: &BrowserState, layout: &[wis_core::WorkspaceId]) -> SqliteStorage {
        let storage = SqliteStorage::open_in_memory().expect("in-memory DB");
        storage.save_state(state).expect("save state");
        storage
            .save_windowed_workspaces(layout)
            .expect("save layout");
        storage
    }

    #[test]
    fn main_reopens_on_the_first_window_saved_at_quit() {
        let state = BrowserState::new_with_defaults();
        let (state, second) = state.with_new_workspace("Second".into(), AccentColor::Mint);
        let (hydrated, _) = hydrate_state(&saved(&state, &[second.id])).expect("hydrate");
        assert_eq!(hydrated.active_workspace_id, second.id);
    }

    #[test]
    fn always_private_still_opens_a_fresh_private_workspace() {
        let mut state = BrowserState::new_with_defaults();
        state.settings.always_private = true;
        let (state, second) = state.with_new_workspace("Second".into(), AccentColor::Mint);
        let (hydrated, _) = hydrate_state(&saved(&state, &[second.id])).expect("hydrate");
        assert!(matches!(
            hydrated.is_private(hydrated.active_workspace_id),
            Ok(true)
        ));
    }
}
