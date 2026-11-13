//! The tabs in each workspace's window: which ones WebKit knows of, where they
//! are, and which is active.

use std::ffi::c_void;

use objc2_06::rc::Retained;
use objc2_06::runtime::{AnyObject, ProtocolObject};
use objc2_06::MainThreadMarker;
use objc2_web_kit::{
    WKWebExtensionController, WKWebExtensionTab, WKWebExtensionTabChangedProperties, WKWebView,
};
use wis_core::{ContainerId, WorkspaceId};

use super::super::adapters::{new_tab, HostTab};
use super::super::TabChange;
use super::{open_window, with_host, Shown, HOSTS};

/// The tab to report as active: the wanted one once registered, else the
/// first registered tab.
fn selected<'a>(active: Option<&'a str>, labels: &[&'a str]) -> Option<&'a str> {
    active
        .filter(|a| labels.contains(a))
        .or_else(|| labels.first().copied())
}

impl Shown {
    /// Adds a tab. When it is the one the state names active, it becomes the
    /// active one, and the tab it replaces is returned.
    fn add(&mut self, tab: Retained<HostTab>) -> Option<Option<Retained<HostTab>>> {
        let label = tab.label().to_owned();
        self.tabs.push(tab);
        if self.wanted_active.as_deref() != Some(label.as_str()) {
            return None;
        }
        let previous = self.active.replace(label);
        Some(previous.and_then(|p| self.tabs.iter().find(|t| t.label() == p).cloned()))
    }
}

fn announce_active(
    controller: &WKWebExtensionController,
    tab: &HostTab,
    previous: Option<Retained<HostTab>>,
) {
    // SAFETY: main thread; both tabs are alive for the call.
    unsafe {
        controller.didActivateTab_previousActiveTab(
            ProtocolObject::from_ref(tab),
            previous.as_deref().map(ProtocolObject::from_ref),
        );
    }
}

pub(in crate::extensions) fn selected_tab(
    container: ContainerId,
    workspace: WorkspaceId,
) -> Option<Retained<HostTab>> {
    with_host(container, |host| {
        let shown = host.windows.get(&workspace)?;
        let labels: Vec<&str> = shown.tabs.iter().map(|t| t.label()).collect();
        let label = selected(shown.active.as_deref(), &labels)?;
        shown.tabs.iter().find(|t| t.label() == label).cloned()
    })
}

/// The container and workspace whose window holds the tab.
fn window_with_tab(label: &str) -> Option<(ContainerId, WorkspaceId)> {
    HOSTS.with_borrow(|hosts| {
        hosts.iter().find_map(|(container, host)| {
            host.windows
                .iter()
                .find(|(_, shown)| shown.tabs.iter().any(|t| t.label() == label))
                .map(|(workspace, _)| (*container, *workspace))
        })
    })
}

/// Tells the container's controller about a new tab's webview in the
/// workspace's window.
pub(in crate::extensions) fn open_tab(
    container: ContainerId,
    workspace: WorkspaceId,
    label: String,
    webview: *mut c_void,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: wry's live WKWebView for this tab, on the main thread.
    let Some(webview) = (unsafe { Retained::retain(webview.cast::<WKWebView>()) }) else {
        return;
    };
    let tab = new_tab(container, workspace, label, &webview, mtm);

    let known = HOSTS.with_borrow_mut(|hosts| {
        let host = hosts.get_mut(&container)?;
        let activated = host.windows.get_mut(&workspace)?.add(tab.clone());
        Some((host.controller.clone(), activated))
    });
    let Some((controller, activated)) = known else {
        return;
    };
    // SAFETY: main thread; the host keeps the tab alive.
    unsafe { controller.didOpenTab(ProtocolObject::from_ref(&*tab)) };
    if let Some(previous) = activated {
        announce_active(&controller, &tab, previous);
    }
}

/// Moves a tab to the workspace's window in its container's host.
pub(in crate::extensions) fn move_tab(label: &str, workspace: WorkspaceId) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some((container, from)) = window_with_tab(label) else {
        return;
    };
    if from == workspace {
        return;
    }
    open_window(container, workspace, Some(label.to_owned()), mtm);

    let moved = HOSTS.with_borrow_mut(|hosts| {
        let host = hosts.get_mut(&container)?;
        if !host.windows.contains_key(&workspace) {
            return None;
        }
        let source = host.windows.get_mut(&from)?;
        let index = source.tabs.iter().position(|t| t.label() == label)?;
        let tab = source.tabs.remove(index);
        if source.active.as_deref() == Some(label) {
            source.active = None;
        }
        let old_window = source.window.clone();
        tab.set_workspace(workspace);
        let activated = host.windows.get_mut(&workspace)?.add(tab.clone());
        Some((host.controller.clone(), tab, index, old_window, activated))
    });
    let Some((controller, tab, index, old_window, activated)) = moved else {
        return;
    };
    // SAFETY: main thread; the host keeps the tab and both windows alive.
    unsafe {
        controller.didMoveTab_fromIndex_inWindow(
            ProtocolObject::from_ref(&*tab),
            index,
            Some(ProtocolObject::from_ref(&*old_window)),
        );
    }
    if let Some(previous) = activated {
        announce_active(&controller, &tab, previous);
    }
}

/// Tells the controller a tab's webview is gone. Returns the workspace window
/// it leaves empty, if any.
pub(in crate::extensions) fn close_tab(label: &str) -> Option<(ContainerId, WorkspaceId)> {
    let found = HOSTS.with_borrow_mut(|hosts| {
        hosts.iter_mut().find_map(|(container, host)| {
            let (workspace, shown) = host
                .windows
                .iter_mut()
                .find(|(_, shown)| shown.tabs.iter().any(|t| t.label() == label))?;
            let at = shown.tabs.iter().position(|t| t.label() == label)?;
            let tab = shown.tabs.remove(at);
            if shown.active.as_deref() == Some(label) {
                shown.active = None;
            }
            let emptied = shown.tabs.is_empty().then_some((*container, *workspace));
            Some((host.controller.clone(), tab, emptied))
        })
    });
    let (controller, tab, emptied) = found?;
    // SAFETY: main thread; `tab` is alive for the call.
    unsafe { controller.didCloseTab_windowIsClosing(ProtocolObject::from_ref(&*tab), false) };
    emptied
}

/// The workspace whose window holds `tab`.
pub(in crate::extensions) fn workspace_of_tab(
    container: ContainerId,
    tab: &ProtocolObject<dyn WKWebExtensionTab>,
) -> Option<WorkspaceId> {
    let tab: *const AnyObject = (tab as *const ProtocolObject<dyn WKWebExtensionTab>).cast();
    with_host(container, |host| {
        host.windows
            .iter()
            .find(|(_, shown)| {
                shown
                    .tabs
                    .iter()
                    .any(|t| std::ptr::eq(Retained::as_ptr(t).cast::<AnyObject>(), tab))
            })
            .map(|(workspace, _)| *workspace)
    })
}

/// Tells the controller what changed about a tab, for `tabs.onUpdated`.
pub(in crate::extensions) fn tab_changed(label: &str, change: TabChange) {
    let properties = match change {
        TabChange::Title => WKWebExtensionTabChangedProperties::Title,
        TabChange::Started => {
            WKWebExtensionTabChangedProperties::Loading | WKWebExtensionTabChangedProperties::URL
        }
        TabChange::Finished => WKWebExtensionTabChangedProperties::Loading,
    };
    let found = HOSTS.with_borrow(|hosts| {
        hosts.values().find_map(|host| {
            let tab = host
                .windows
                .values()
                .find_map(|shown| shown.tabs.iter().find(|t| t.label() == label))?;
            Some((host.controller.clone(), tab.clone()))
        })
    });
    let Some((controller, tab)) = found else {
        return;
    };
    // SAFETY: main thread; the tab is alive for the call.
    unsafe {
        controller.didChangeTabProperties_forTab(properties, ProtocolObject::from_ref(&*tab))
    };
}

/// Records each workspace's active tab and tells its controller once that
/// tab is registered.
pub(in crate::extensions) fn set_active(actives: Vec<(WorkspaceId, Option<String>)>) {
    for (workspace, label) in actives {
        let change = HOSTS.with_borrow_mut(|hosts| {
            let host = hosts
                .values_mut()
                .find(|host| host.windows.contains_key(&workspace))?;
            let controller = host.controller.clone();
            let shown = host.windows.get_mut(&workspace)?;
            shown.wanted_active.clone_from(&label);
            let label = label?;
            let tab = shown.tabs.iter().find(|t| t.label() == label).cloned()?;
            if shown.active.as_deref() == Some(label.as_str()) {
                return None;
            }
            let previous = shown
                .active
                .replace(label)
                .and_then(|p| shown.tabs.iter().find(|t| t.label() == p).cloned());
            Some((controller, tab, previous))
        });
        if let Some((controller, tab, previous)) = change {
            announce_active(&controller, &tab, previous);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::selected;

    #[test]
    fn the_wanted_tab_is_active_once_registered() {
        assert_eq!(selected(Some("tab-b"), &["tab-a", "tab-b"]), Some("tab-b"));
    }

    #[test]
    fn an_unregistered_active_tab_falls_back_to_the_first() {
        assert_eq!(selected(Some("tab-c"), &["tab-a", "tab-b"]), Some("tab-a"));
        assert_eq!(selected(None, &["tab-a"]), Some("tab-a"));
        assert_eq!(selected(Some("tab-a"), &[]), None);
    }
}
