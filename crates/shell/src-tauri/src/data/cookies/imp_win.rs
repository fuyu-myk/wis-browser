use super::{AppState, Jar, SiteDataKind};

use std::sync::{mpsc, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Cookie, ICoreWebView2CookieManager, ICoreWebView2Profile2, ICoreWebView2_13,
    ICoreWebView2_2, COREWEBVIEW2_BROWSING_DATA_KINDS,
    COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE, COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES,
    COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE, COREWEBVIEW2_BROWSING_DATA_KINDS_FILE_SYSTEMS,
    COREWEBVIEW2_BROWSING_DATA_KINDS_INDEXED_DB, COREWEBVIEW2_BROWSING_DATA_KINDS_LOCAL_STORAGE,
    COREWEBVIEW2_BROWSING_DATA_KINDS_SERVICE_WORKERS, COREWEBVIEW2_BROWSING_DATA_KINDS_WEB_SQL,
};
use webview2_com::{ClearBrowsingDataCompletedHandler, CoTaskMemPWSTR, GetCookiesCompletedHandler};
use windows::core::{Interface, PCWSTR, PWSTR};
use wis_core::ContainerId;

/// A webview reaching a container's data; one opened for it closes when
/// dropped.
struct Reach {
    webview: tauri::webview::Webview<tauri::Wry>,
    opened: bool,
}

impl Drop for Reach {
    fn drop(&mut self) {
        if self.opened {
            close(&self.webview);
        }
    }
}

/// The webview reaching `jar`'s data on its current route: a live tab, else
/// for a saved container a hidden one opened on its folder. `None` when
/// there is nothing to reach.
async fn current(app: &AppHandle, jar: Jar) -> Result<Option<Reach>, String> {
    let (Jar::Saved(container) | Jar::Private(container)) = jar;
    let labels = super::tab_labels(
        &app.state::<AppState>()
            .webview_containers
            .read()
            .unwrap_or_else(PoisonError::into_inner),
        container,
        crate::canvas::page::is_canvas_tab,
    );
    let live = labels.iter().find_map(|label| app.get_webview(label));
    if let Some(webview) = live {
        return Ok(Some(Reach {
            webview,
            opened: false,
        }));
    }
    match jar {
        Jar::Private(_) => Ok(None),
        Jar::Saved(id) => {
            let proxied = proxied(app, id).await?;
            folder_webview(app, id, proxied).await
        }
    }
}

/// The saved container's other route's folder: Tor and SOCKS keep theirs
/// apart on Windows (`proxied_folder`).
async fn other_route(app: &AppHandle, jar: Jar) -> Result<Option<Reach>, String> {
    let Jar::Saved(id) = jar else {
        return Ok(None);
    };
    let proxied = proxied(app, id).await?;
    folder_webview(app, id, !proxied).await
}

async fn proxied(app: &AppHandle, container: ContainerId) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let browser = state.browser.lock().await;
    browser
        .container(container)
        .map(|c| c.upstream_proxy.is_some())
        .map_err(|_| "the container is gone".to_string())
}

/// Await a UI-thread completion sent over `rx`, off the async runtime.
async fn recv<T: Send + 'static>(rx: mpsc::Receiver<T>, timeout: Duration) -> Option<T> {
    tokio::task::spawn_blocking(move || rx.recv_timeout(timeout).ok())
        .await
        .ok()
        .flatten()
}

/// A cookie's domain, normalized (leading dot stripped, lowercased).
fn read_domain(cookie: &ICoreWebView2Cookie) -> Option<String> {
    let mut d = PWSTR::null();
    // SAFETY: `Domain` writes a COM-allocated string that `CoTaskMemPWSTR`
    // then owns and frees; runs on the UI thread inside the handler.
    if unsafe { cookie.Domain(&mut d) }.is_err() {
        return None;
    }

    let s = CoTaskMemPWSTR::from(d).to_string();
    let s = s.trim_start_matches('.').trim().to_ascii_lowercase();

    (!s.is_empty()).then_some(s)
}

pub(super) async fn list(app: &AppHandle, jar: Jar) -> Result<Vec<String>, String> {
    let Some(reach) = current(app, jar).await? else {
        return Ok(Vec::new());
    };
    let (tx, rx) = mpsc::channel::<Vec<String>>();
    crate::platform::win_webview2::with_core_webview2(&reach.webview, move |core| {
        let started = (|| -> windows::core::Result<()> {
            let core2: ICoreWebView2_2 = core.cast()?;
            // SAFETY: on the UI thread via `with_core_webview2`.
            let manager: ICoreWebView2CookieManager = unsafe { core2.CookieManager() }?;
            let tx_ok = tx.clone();
            let handler = GetCookiesCompletedHandler::create(Box::new(move |hr, list| {
                let mut domains: Vec<String> = Vec::new();
                if hr.is_ok() {
                    if let Some(list) = list {
                        let mut count: u32 = 0;
                        let _ = unsafe { list.Count(&mut count) };

                        for i in 0..count {
                            if let Ok(cookie) = unsafe { list.GetValueAtIndex(i) } {
                                if let Some(d) = read_domain(&cookie) {
                                    domains.push(d);
                                }
                            }
                        }
                    }
                }

                let _ = tx_ok.send(domains);
                Ok(())
            }));

            unsafe { manager.GetCookies(PCWSTR::null(), &handler) }
        })();

        if started.is_err() {
            let _ = tx.send(Vec::new());
        }
    });

    let mut domains = recv(rx, Duration::from_secs(10)).await.unwrap_or_default();
    drop(reach);
    domains.sort();
    domains.dedup();

    Ok(domains)
}

pub(super) async fn delete(app: &AppHandle, jar: Jar, domain: String) -> Result<(), String> {
    let target = domain.trim_start_matches('.').trim().to_ascii_lowercase();
    if let Some(reach) = current(app, jar).await? {
        delete_cookies(&reach.webview, target.clone()).await;
    }
    if let Some(other) = other_route(app, jar).await? {
        delete_cookies(&other.webview, target).await;
    }
    Ok(())
}

/// Deletes the cookies `webview`'s profile holds for `target`.
async fn delete_cookies(webview: &tauri::webview::Webview<tauri::Wry>, target: String) {
    let (tx, rx) = mpsc::channel::<()>();
    crate::platform::win_webview2::with_core_webview2(webview, move |core| {
        let started = (|| -> windows::core::Result<()> {
            let core2: ICoreWebView2_2 = core.cast()?;
            let manager: ICoreWebView2CookieManager = unsafe { core2.CookieManager() }?;
            let manager_del = manager.clone();
            let tx_done = tx.clone();
            let handler = GetCookiesCompletedHandler::create(Box::new(move |hr, list| {
                if hr.is_ok() {
                    if let Some(list) = list {
                        let mut count: u32 = 0;
                        let _ = unsafe { list.Count(&mut count) };

                        for i in 0..count {
                            if let Ok(cookie) = unsafe { list.GetValueAtIndex(i) } {
                                if read_domain(&cookie).as_deref() == Some(target.as_str()) {
                                    // SAFETY: UI thread; cookie is from this list.
                                    let _ = unsafe { manager_del.DeleteCookie(&cookie) };
                                }
                            }
                        }
                    }
                }

                let tx_applied = tx_done.clone();
                let applied = GetCookiesCompletedHandler::create(Box::new(move |_, _| {
                    let _ = tx_applied.send(());
                    Ok(())
                }));
                // SAFETY: UI thread, inside the first read's completion.
                if unsafe { manager_del.GetCookies(PCWSTR::null(), &applied) }.is_err() {
                    let _ = tx_done.send(());
                }
                Ok(())
            }));

            unsafe { manager.GetCookies(PCWSTR::null(), &handler) }
        })();

        if started.is_err() {
            let _ = tx.send(());
        }
    });

    let _ = recv(rx, Duration::from_secs(10)).await;
}

/// Reaches a little past now so a record changed while the call is in
/// flight, or under a clock slightly behind the caller's, still goes.
const RANGE_END_SLACK_SECS: f64 = 60.0;

/// The WebView2 data kinds covered by `kinds`.
fn browsing_data_kinds(kinds: &[SiteDataKind]) -> COREWEBVIEW2_BROWSING_DATA_KINDS {
    let mut flags = COREWEBVIEW2_BROWSING_DATA_KINDS(0);
    if kinds.contains(&SiteDataKind::Cookies) {
        flags |= COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES;
    }
    if kinds.contains(&SiteDataKind::Cache) {
        flags |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE
            | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE;
    }
    if kinds.contains(&SiteDataKind::Storage) {
        flags |= COREWEBVIEW2_BROWSING_DATA_KINDS_LOCAL_STORAGE
            | COREWEBVIEW2_BROWSING_DATA_KINDS_INDEXED_DB
            | COREWEBVIEW2_BROWSING_DATA_KINDS_WEB_SQL
            | COREWEBVIEW2_BROWSING_DATA_KINDS_FILE_SYSTEMS
            | COREWEBVIEW2_BROWSING_DATA_KINDS_SERVICE_WORKERS;
    }

    flags
}

pub(super) async fn clear(
    app: &AppHandle,
    jar: Jar,
    kinds: &[SiteDataKind],
    since_unix: Option<i64>,
) -> Result<(), String> {
    let data_kinds = browsing_data_kinds(kinds);
    let range = since_unix.map(|secs| {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        (secs as f64, now + RANGE_END_SLACK_SECS)
    });

    if let Some(reach) = current(app, jar).await? {
        clear_profile(&reach.webview, data_kinds, range).await?;
    }
    if let Some(other) = other_route(app, jar).await? {
        clear_profile(&other.webview, data_kinds, range).await?;
    }
    Ok(())
}

/// Clears `data_kinds` (within `range`, in seconds) from `webview`'s profile.
async fn clear_profile(
    webview: &tauri::webview::Webview<tauri::Wry>,
    data_kinds: COREWEBVIEW2_BROWSING_DATA_KINDS,
    range: Option<(f64, f64)>,
) -> Result<(), String> {
    let (tx, rx) = mpsc::channel::<bool>();
    crate::platform::win_webview2::with_core_webview2(webview, move |core| {
        let started = (|| -> windows::core::Result<()> {
            let core13: ICoreWebView2_13 = core.cast()?;
            // SAFETY: on the UI thread via `with_core_webview2`.
            let profile = unsafe { core13.Profile() }?;
            let profile2: ICoreWebView2Profile2 = profile.cast()?;
            let tx_ok = tx.clone();
            let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |hr| {
                let _ = tx_ok.send(hr.is_ok());
                Ok(())
            }));

            match range {
                None => unsafe { profile2.ClearBrowsingData(data_kinds, &handler) },
                Some((start, end)) => unsafe {
                    profile2.ClearBrowsingDataInTimeRange(data_kinds, start, end, &handler)
                },
            }
        })();

        if started.is_err() {
            let _ = tx.send(false);
        }
    });

    match recv(rx, Duration::from_secs(15)).await {
        Some(true) => Ok(()),
        _ => Err("clearing site data failed".to_string()),
    }
}

/// A hidden webview on the container's folder for a route, to reach its
/// data with no tab open. `None` for a folder never made.
async fn folder_webview(
    app: &AppHandle,
    container: ContainerId,
    proxied: bool,
) -> Result<Option<Reach>, String> {
    let dir = crate::commands::container_webview_data_dir(app, container, proxied);
    if !tokio::fs::try_exists(&dir).await.unwrap_or(false) {
        return Ok(None);
    }

    let state = app.state::<AppState>();
    let port = state
        .ensure_container_proxy(container)
        .await
        .map_err(|err| {
            log::warn!("site data: proxy for {container} unavailable: {err:?}");
            "the container's data could not be reached".to_string()
        })?;
    let window_labels: Vec<String> = state
        .window_workspaces
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .keys()
        .cloned()
        .collect();
    let window = window_labels
        .iter()
        .find_map(|label| app.get_window(label))
        .or_else(|| app.windows().into_values().next())
        .ok_or("no window to reach the data from")?;

    let label = format!("wis-clear-{}", uuid::Uuid::new_v4());
    let blank = "about:blank".parse().expect("about:blank is a valid URL");
    let proxy = format!("http://127.0.0.1:{port}")
        .parse()
        .expect("loopback proxy URL is valid");
    let builder = tauri::webview::WebviewBuilder::new(&label, tauri::WebviewUrl::External(blank))
        .data_directory(dir)
        .focused(false)
        .proxy_url(proxy)
        .scroll_bar_style(tauri::webview::ScrollBarStyle::FluentOverlay);
    let webview = window
        .add_child(
            builder,
            tauri::LogicalPosition::new(-10_000.0, 0.0),
            tauri::LogicalSize::new(1.0, 1.0),
        )
        .map_err(|err| {
            log::warn!("site data: {container}'s folder would not open: {err}");
            "the container's data could not be reached".to_string()
        })?;
    let _ = webview.hide();
    Ok(Some(Reach {
        webview,
        opened: true,
    }))
}

fn close(webview: &tauri::webview::Webview<tauri::Wry>) {
    if let Err(err) = webview.close() {
        log::warn!("site data: a clearing webview stayed open: {err}");
    }
}
