//! Each saved or private container's WebKit extension controller: its store
//! and proxy, the installed extensions loaded into it, and a window with its
//! tabs for each workspace in the container. Main thread only; no borrow of
//! the host table is held across a call into WebKit.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use objc2_06::rc::Retained;
use objc2_06::runtime::{AnyClass, ProtocolObject};
use objc2_06::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::NSString;
use objc2_web_kit::{
    WKWebExtension, WKWebExtensionContext, WKWebExtensionContextPermissionStatus,
    WKWebExtensionController, WKWebExtensionControllerConfiguration, WKWebExtensionWindow,
    WKWebViewConfiguration, WKWebsiteDataStore,
};
use tokio::sync::oneshot;
use wis_core::{ContainerId, WorkspaceId};

use super::adapters::{new_delegate, new_window, HostDelegate, HostTab, HostWindow};
use super::configuration::{persistent_configuration, route_through_proxy};
use super::reading::load_extension;
use super::window_order::WindowOrder;
use crate::data::site_store::container_store;

mod tabs;

pub(super) use tabs::{
    close_tab, move_tab, open_tab, selected_tab, set_active, tab_changed, workspace_of_tab,
};

/// Public from macOS 15.4; before that the class is missing.
pub(super) fn supported() -> bool {
    AnyClass::get(c"WKWebExtensionController").is_some()
}

/// A workspace's window in its container's host.
struct Shown {
    window: Retained<HostWindow>,
    tabs: Vec<Retained<HostTab>>,
    /// The workspace's active tab as the state names it, registered or not.
    wanted_active: Option<String>,
    /// The active tab WebKit is told about, always a registered one.
    active: Option<String>,
}

struct Host {
    generation: u64,
    private: bool,
    controller: Retained<WKWebExtensionController>,
    _delegate: Retained<HostDelegate>,
    store: Retained<WKWebsiteDataStore>,
    windows: HashMap<WorkspaceId, Shown>,
    order: WindowOrder,
    contexts: HashMap<String, Retained<WKWebExtensionContext>>,
    wanted: HashSet<String>,
    loading: HashSet<String>,
    waiters: Vec<oneshot::Sender<bool>>,
}

thread_local! {
    static HOSTS: RefCell<HashMap<ContainerId, Host>> = RefCell::new(HashMap::new());
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    /// Each container's extensions as the last change left them.
    static LATEST: RefCell<Option<HashMap<ContainerId, Vec<String>>>> = const { RefCell::new(None) };
}

/// Whether any host is running, readable off the main thread.
pub(super) static LIVE: AtomicBool = AtomicBool::new(false);

/// The workspace of the OS window last focused, hosts or not.
static FRONT: Mutex<Option<WorkspaceId>> = Mutex::new(None);

pub(super) fn note_front(workspace: WorkspaceId) {
    *FRONT.lock().unwrap_or_else(PoisonError::into_inner) = Some(workspace);
}

fn refresh_live(hosts: &HashMap<ContainerId, Host>) {
    LIVE.store(!hosts.is_empty(), Ordering::Relaxed);
}

/// Reads a host while no borrow is held.
fn with_host<T>(container: ContainerId, read: impl FnOnce(&Host) -> Option<T>) -> Option<T> {
    HOSTS.with(|hosts| read(hosts.try_borrow().ok()?.get(&container)?))
}

pub(super) fn tabs_of(container: ContainerId, workspace: WorkspaceId) -> Vec<Retained<HostTab>> {
    with_host(container, |host| {
        Some(host.windows.get(&workspace)?.tabs.clone())
    })
    .unwrap_or_default()
}

pub(super) fn window_of(
    container: ContainerId,
    workspace: WorkspaceId,
) -> Option<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> {
    with_host(container, |host| {
        let window = host.windows.get(&workspace)?.window.clone();
        Some(ProtocolObject::from_retained(window))
    })
}

/// The container's windows, front to back.
pub(super) fn windows_of(
    container: ContainerId,
) -> Vec<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> {
    workspaces_of(container)
        .into_iter()
        .filter_map(|workspace| window_of(container, workspace))
        .collect()
}

/// The workspaces with a window in the container's host, front to back.
pub(super) fn workspaces_of(container: ContainerId) -> Vec<WorkspaceId> {
    with_host(container, |host| Some(host.order.front_to_back().to_vec())).unwrap_or_default()
}

pub(super) fn context_of(
    container: ContainerId,
    id: &str,
) -> Option<Retained<WKWebExtensionContext>> {
    with_host(container, |host| host.contexts.get(id).cloned())
}

pub(super) fn is_private(container: ContainerId) -> bool {
    with_host(container, |host| Some(host.private)).unwrap_or(true)
}

/// A saved container's live controller.
pub(super) fn saved_controller(
    container: ContainerId,
) -> Option<Retained<WKWebExtensionController>> {
    HOSTS.with_borrow(|hosts| {
        let host = hosts.get(&container).filter(|h| !h.private)?;
        Some(host.controller.clone())
    })
}

/// Every loaded context, with its extension's id.
pub(super) fn contexts() -> Vec<(String, Retained<WKWebExtensionContext>)> {
    HOSTS.with_borrow(|hosts| {
        hosts
            .values()
            .flat_map(|host| host.contexts.iter().map(|(id, c)| (id.clone(), c.clone())))
            .collect()
    })
}

/// How a container's extension pages are configured.
#[derive(Clone, Copy)]
pub(super) struct Pages {
    pub container: ContainerId,
    pub private: bool,
    /// `true` when behind Tor or SOCKS.
    pub no_webrtc: bool,
}

fn new_host(
    Pages {
        container,
        private,
        no_webrtc,
    }: Pages,
    port: u16,
    mtm: MainThreadMarker,
) -> Option<Host> {
    let store = if private {
        crate::protection::private_store::store_for(container, mtm)
    } else {
        container_store(container, mtm)
    };
    // SAFETY: main thread; the store is live.
    if !unsafe { route_through_proxy(&store, port) } {
        log::error!("extensions stay off in {container}: its proxy could not be set");
        return None;
    }

    // SAFETY: main thread; each object is configured before the controller is built from it.
    let controller = unsafe {
        let config = if private {
            WKWebExtensionControllerConfiguration::nonPersistentConfiguration(mtm)
        } else {
            persistent_configuration(container, mtm)
        };
        config.setDefaultWebsiteDataStore(Some(&store));
        let pages = config.webViewConfiguration();
        pages.setWebsiteDataStore(&store);
        if no_webrtc {
            use crate::platform::webkit_features::{disable, PEER_CONNECTIONS};

            if !disable(&pages.preferences(), &[PEER_CONNECTIONS]).is_empty() {
                log::error!("WebKit feature {PEER_CONNECTIONS} is gone; extensions keep WebRTC");
            }
        }
        config.setWebViewConfiguration(Some(&pages));
        WKWebExtensionController::initWithConfiguration(
            WKWebExtensionController::alloc(mtm),
            &config,
        )
    };
    let delegate = new_delegate(container, mtm);
    // SAFETY: the host keeps the delegate alive as long as the controller.
    unsafe { controller.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };

    let generation = GENERATION.get() + 1;
    GENERATION.set(generation);
    Some(Host {
        generation,
        private,
        controller,
        _delegate: delegate,
        store,
        windows: HashMap::new(),
        order: WindowOrder::default(),
        contexts: HashMap::new(),
        wanted: HashSet::new(),
        loading: HashSet::new(),
        waiters: Vec::new(),
    })
}

/// A configuration for a tab in `container`: its store and controller.
pub(super) fn tab_configuration(
    container: ContainerId,
    mtm: MainThreadMarker,
) -> Option<Retained<WKWebViewConfiguration>> {
    let (store, controller) = HOSTS.with_borrow(|hosts| {
        let host = hosts.get(&container)?;
        Some((host.store.clone(), host.controller.clone()))
    })?;
    // SAFETY: main thread; a fresh configuration takes the live store and controller.
    unsafe {
        let config = WKWebViewConfiguration::new(mtm);
        config.setWebsiteDataStore(&store);
        config.setWebExtensionController(Some(&controller));
        Some(config)
    }
}

/// Makes sure the workspace's container has a host with a window for the
/// workspace, then answers `ready` once its extensions are in: true, or
/// false when it could not have one.
pub(super) fn ensure(
    workspace: WorkspaceId,
    pages: Pages,
    port: u16,
    dir: PathBuf,
    wanted: Vec<String>,
    active: Option<String>,
    ready: oneshot::Sender<bool>,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        let _ = ready.send(false);
        return;
    };
    let container = pages.container;
    if container_of(workspace).is_some_and(|c| c != container) {
        release_workspace(workspace);
    }

    if !HOSTS.with_borrow(|hosts| hosts.contains_key(&container)) {
        let Some(host) = new_host(pages, port, mtm) else {
            let _ = ready.send(false);
            return;
        };
        HOSTS.with_borrow_mut(|hosts| {
            hosts.insert(container, host);
            refresh_live(hosts);
        });
        open_window(container, workspace, active, mtm);
        let wanted = LATEST
            .with_borrow(|latest| latest.as_ref()?.get(&container).cloned())
            .unwrap_or(wanted);
        sync_host(container, &dir, &wanted, mtm);
    } else {
        open_window(container, workspace, active, mtm);
    }
    wait_for_loads(container, ready);
}

/// The container whose host has a window for the workspace.
fn container_of(workspace: WorkspaceId) -> Option<ContainerId> {
    HOSTS.with_borrow(|hosts| {
        hosts
            .iter()
            .find(|(_, host)| host.windows.contains_key(&workspace))
            .map(|(container, _)| *container)
    })
}

fn open_window(
    container: ContainerId,
    workspace: WorkspaceId,
    active: Option<String>,
    mtm: MainThreadMarker,
) {
    let front = *FRONT.lock().unwrap_or_else(PoisonError::into_inner);
    let opened = HOSTS.with_borrow_mut(|hosts| {
        let host = hosts.get_mut(&container)?;
        if host.windows.contains_key(&workspace) {
            return None;
        }

        let window = new_window(container, workspace, mtm);
        host.windows.insert(
            workspace,
            Shown {
                window: window.clone(),
                tabs: Vec::new(),
                wanted_active: active,
                active: None,
            },
        );

        let focused = host.order.open(workspace, front);
        Some((host.controller.clone(), window, focused))
    });
    let Some((controller, window, focused)) = opened else {
        return;
    };
    let window = ProtocolObject::from_ref(&*window);
    // SAFETY: main thread; the host keeps the window alive.
    unsafe {
        controller.didOpenWindow(window);
        if focused {
            controller.didFocusWindow(Some(window));
        }
    }
}

/// Tells the workspace's container its window is the focused one.
pub(super) fn focus(workspace: WorkspaceId) {
    let focused = HOSTS.with_borrow_mut(|hosts| {
        let host = hosts
            .values_mut()
            .find(|host| host.windows.contains_key(&workspace))?;
        if !host.order.focus(workspace) {
            return None;
        }
        let window = host.windows.get(&workspace)?.window.clone();
        Some((host.controller.clone(), window))
    });
    if let Some((controller, window)) = focused {
        // SAFETY: main thread; the host keeps the window alive.
        unsafe { controller.didFocusWindow(Some(ProtocolObject::from_ref(&*window))) };
    }
}

fn wait_for_loads(container: ContainerId, ready: oneshot::Sender<bool>) {
    let ready = HOSTS.with_borrow_mut(|hosts| match hosts.get_mut(&container) {
        Some(host) if !host.loading.is_empty() => {
            host.waiters.push(ready);
            None
        }
        Some(_) => Some((ready, true)),
        None => Some((ready, false)),
    });
    if let Some((ready, answer)) = ready {
        let _ = ready.send(answer);
    }
}

/// Loads what each container's list adds and unloads what it drops, in
/// every live host.
pub(super) fn sync_all(
    dir: PathBuf,
    wanted: HashMap<ContainerId, Vec<String>>,
    access: HashMap<String, super::grants::Access>,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    super::grants::set(access);
    let containers: Vec<ContainerId> = HOSTS.with_borrow(|hosts| hosts.keys().copied().collect());
    for container in containers {
        let list = wanted.get(&container).cloned().unwrap_or_default();
        sync_host(container, &dir, &list, mtm);
    }
    LATEST.with_borrow_mut(|latest| *latest = Some(wanted));
}

fn sync_host(container: ContainerId, dir: &Path, wanted: &[String], mtm: MainThreadMarker) {
    let plan = HOSTS.with_borrow_mut(|hosts| {
        let host = hosts.get_mut(&container)?;
        host.wanted = wanted.iter().cloned().collect();
        let dropped: Vec<String> = host
            .contexts
            .keys()
            .filter(|id| !host.wanted.contains(*id))
            .cloned()
            .collect();
        let dropped: Vec<_> = dropped
            .iter()
            .filter_map(|id| host.contexts.remove(id))
            .collect();
        let added: Vec<String> = wanted
            .iter()
            .filter(|id| !host.contexts.contains_key(*id) && !host.loading.contains(*id))
            .cloned()
            .collect();
        host.loading.extend(added.iter().cloned());
        Some((host.controller.clone(), host.generation, dropped, added))
    });
    let Some((controller, generation, dropped, added)) = plan else {
        return;
    };

    for context in dropped {
        // SAFETY: main thread; the context was loaded into this controller.
        if let Err(err) = unsafe { controller.unloadExtensionContext_error(&context) } {
            log::warn!(
                "unloading an extension failed: {}",
                err.localizedDescription()
            );
        }
    }
    for id in added {
        load_extension(&dir.join(&id), mtm, move |extension| {
            finish_load(container, generation, id, extension);
        });
    }
}

fn finish_load(
    container: ContainerId,
    generation: u64,
    id: String,
    extension: Result<Retained<WKWebExtension>, String>,
) {
    let controller = HOSTS.with_borrow(|hosts| {
        let host = hosts
            .get(&container)
            .filter(|h| h.generation == generation)?;
        host.wanted
            .contains(&id)
            .then(|| (host.controller.clone(), host.private))
    });
    let context = match (controller, extension) {
        (Some((controller, private)), Ok(extension)) => {
            load_context(&controller, &extension, &id, private)
        }
        (Some(_), Err(message)) => Err(message),
        (None, _) => Err("no longer wanted".into()),
    };

    let waiters = HOSTS.with_borrow_mut(|hosts| {
        let host = hosts
            .get_mut(&container)
            .filter(|h| h.generation == generation)?;
        host.loading.remove(&id);
        match context {
            Ok(context) => {
                host.contexts.insert(id, context);
            }
            Err(message) => log::warn!("extension {id} did not load: {message}"),
        }
        host.loading
            .is_empty()
            .then(|| std::mem::take(&mut host.waiters))
    });
    for waiter in waiters.into_iter().flatten() {
        let _ = waiter.send(true);
    }
}

fn load_context(
    controller: &WKWebExtensionController,
    extension: &WKWebExtension,
    id: &str,
    private: bool,
) -> Result<Retained<WKWebExtensionContext>, String> {
    let granted = WKWebExtensionContextPermissionStatus::GrantedExplicitly;
    // SAFETY: main thread; the context is configured before it is loaded.
    unsafe {
        let context = WKWebExtensionContext::contextForExtension(extension);
        context.setUniqueIdentifier(&NSString::from_str(id));
        context.setHasAccessToPrivateData(private);
        for permission in extension.requestedPermissions().iter() {
            context.setPermissionStatus_forPermission(granted, &permission);
        }
        super::grants::apply(&context, id);
        controller
            .loadExtensionContext_error(&context)
            .map_err(|err| err.localizedDescription().to_string())?;
        Ok(context)
    }
}

/// Tells WebKit a workspace's tabs closed while the host still lists their
/// window, then that the window, by then empty, closed.
fn notify_closed(
    container: ContainerId,
    workspace: WorkspaceId,
    controller: &WKWebExtensionController,
    window: &HostWindow,
    tabs: &[Retained<HostTab>],
) {
    for tab in tabs {
        // SAFETY: main thread; the tab is alive for the call.
        unsafe { controller.didCloseTab_windowIsClosing(ProtocolObject::from_ref(&**tab), true) };
    }
    HOSTS.with_borrow_mut(|hosts| {
        let shown = hosts.get_mut(&container)?.windows.get_mut(&workspace)?;
        shown.tabs.clear();
        Some(())
    });
    // SAFETY: main thread; the window is alive for the call.
    unsafe { controller.didCloseWindow(ProtocolObject::from_ref(window)) };
}

/// Closes the workspace's window, as its OS window closed or the workspace
/// was deleted.
pub(super) fn release_workspace(workspace: WorkspaceId) {
    if let Some(container) = container_of(workspace) {
        release_from(container, workspace);
    }
}

/// Closes the workspace's window in the container's host, if it has one.
/// The host ends with its last window.
pub(super) fn release_from(container: ContainerId, workspace: WorkspaceId) {
    let closing = HOSTS.with_borrow(|hosts| {
        let host = hosts.get(&container)?;
        let shown = host.windows.get(&workspace)?;
        Some((
            host.controller.clone(),
            shown.window.clone(),
            shown.tabs.clone(),
        ))
    });
    let Some((controller, window, tabs)) = closing else {
        return;
    };
    super::prompts::forget(workspace);
    notify_closed(container, workspace, &controller, &window, &tabs);
    let ended = HOSTS.with_borrow_mut(|hosts| {
        let host = hosts.get_mut(&container)?;
        host.windows.remove(&workspace);
        host.order.close(workspace);
        let ended = host.windows.is_empty().then(|| hosts.remove(&container));
        refresh_live(hosts);
        ended.flatten()
    });
    drop(ended);
}

/// Ends the container's host, as its pages' route changed.
pub(super) fn release_container(container: ContainerId) {
    let closing = HOSTS.with_borrow(|hosts| {
        let host = hosts.get(&container)?;
        let windows: Vec<_> = host
            .windows
            .iter()
            .map(|(workspace, shown)| (*workspace, shown.window.clone(), shown.tabs.clone()))
            .collect();
        Some((host.controller.clone(), windows))
    });
    let Some((controller, windows)) = closing else {
        return;
    };
    for (workspace, window, tabs) in &windows {
        super::prompts::forget(*workspace);
        notify_closed(container, *workspace, &controller, window, tabs);
    }
    let ended = HOSTS.with_borrow_mut(|hosts| {
        let host = hosts.remove(&container);
        refresh_live(hosts);
        host
    });
    drop(ended);
}
