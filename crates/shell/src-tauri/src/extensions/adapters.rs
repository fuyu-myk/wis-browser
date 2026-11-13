//! The objects WebKit asks about a container's windows and their tabs.

use std::cell::Cell;

use block2_06::DynBlock;
use objc2_06::rc::{Retained, Weak};
use objc2_06::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2_06::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSArray, NSError, NSSet, NSString, NSURL};
use objc2_web_kit::{
    WKWebExtensionAction, WKWebExtensionContext, WKWebExtensionController,
    WKWebExtensionControllerDelegate, WKWebExtensionMatchPattern, WKWebExtensionTab,
    WKWebExtensionWindow, WKWebView,
};
use wis_core::{ContainerId, WorkspaceId};

use super::host::{selected_tab, tabs_of, window_of, windows_of, workspace_of_tab};
use super::prompts::{ask, Asked, Done};

pub(super) struct TabIvars {
    container: ContainerId,
    workspace: Cell<WorkspaceId>,
    label: String,
    webview: Weak<WKWebView>,
}

pub(super) struct WindowIvars {
    container: ContainerId,
    workspace: WorkspaceId,
}

pub(super) struct DelegateIvars {
    container: ContainerId,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WisExtensionTab"]
    #[ivars = TabIvars]
    pub(super) struct HostTab;

    unsafe impl NSObjectProtocol for HostTab {}

    unsafe impl WKWebExtensionTab for HostTab {
        #[unsafe(method_id(webViewForWebExtensionContext:))]
        fn web_view(&self, _context: &WKWebExtensionContext) -> Option<Retained<WKWebView>> {
            self.ivars().webview.load()
        }

        #[unsafe(method_id(windowForWebExtensionContext:))]
        fn window(
            &self,
            _context: &WKWebExtensionContext,
        ) -> Option<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> {
            let ivars = self.ivars();
            window_of(ivars.container, ivars.workspace.get())
        }

        #[unsafe(method(isSelectedForWebExtensionContext:))]
        fn is_selected(&self, _context: &WKWebExtensionContext) -> bool {
            let ivars = self.ivars();
            selected_tab(ivars.container, ivars.workspace.get())
                .is_some_and(|tab| tab.label() == self.label())
        }

        #[unsafe(method_id(urlForWebExtensionContext:))]
        fn url(&self, _context: &WKWebExtensionContext) -> Option<Retained<NSURL>> {
            self.page_url()
        }

        #[unsafe(method_id(titleForWebExtensionContext:))]
        fn title(&self, _context: &WKWebExtensionContext) -> Option<Retained<NSString>> {
            // SAFETY: a property read on the main thread.
            self.ivars()
                .webview
                .load()
                .and_then(|w| unsafe { w.title() })
        }
    }
);

impl HostTab {
    pub(super) fn page_url(&self) -> Option<Retained<NSURL>> {
        // SAFETY: a property read on the main thread.
        self.ivars().webview.load().and_then(|w| unsafe { w.URL() })
    }

    pub(super) fn label(&self) -> &str {
        &self.ivars().label
    }

    /// Moves the tab to the workspace's window.
    pub(super) fn set_workspace(&self, workspace: WorkspaceId) {
        self.ivars().workspace.set(workspace);
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WisExtensionWindow"]
    #[ivars = WindowIvars]
    pub(super) struct HostWindow;

    unsafe impl NSObjectProtocol for HostWindow {}

    unsafe impl WKWebExtensionWindow for HostWindow {
        #[unsafe(method_id(tabsForWebExtensionContext:))]
        fn tabs(
            &self,
            _context: &WKWebExtensionContext,
        ) -> Retained<NSArray<ProtocolObject<dyn WKWebExtensionTab>>> {
            let ivars = self.ivars();
            let tabs: Vec<_> = tabs_of(ivars.container, ivars.workspace)
                .into_iter()
                .map(ProtocolObject::from_retained)
                .collect();
            NSArray::from_retained_slice(&tabs)
        }

        #[unsafe(method_id(activeTabForWebExtensionContext:))]
        fn active_tab(
            &self,
            _context: &WKWebExtensionContext,
        ) -> Option<Retained<ProtocolObject<dyn WKWebExtensionTab>>> {
            let ivars = self.ivars();
            selected_tab(ivars.container, ivars.workspace).map(ProtocolObject::from_retained)
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WisExtensionControllerDelegate"]
    #[ivars = DelegateIvars]
    pub(super) struct HostDelegate;

    unsafe impl NSObjectProtocol for HostDelegate {}

    unsafe impl WKWebExtensionControllerDelegate for HostDelegate {
        #[unsafe(method_id(webExtensionController:openWindowsForExtensionContext:))]
        fn open_windows(
            &self,
            _controller: &WKWebExtensionController,
            _context: &WKWebExtensionContext,
        ) -> Retained<NSArray<ProtocolObject<dyn WKWebExtensionWindow>>> {
            NSArray::from_retained_slice(&windows_of(self.ivars().container))
        }

        #[unsafe(method_id(webExtensionController:focusedWindowForExtensionContext:))]
        fn focused_window(
            &self,
            _controller: &WKWebExtensionController,
            _context: &WKWebExtensionContext,
        ) -> Option<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> {
            windows_of(self.ivars().container).into_iter().next()
        }

        #[unsafe(method(webExtensionController:presentPopupForAction:forExtensionContext:completionHandler:))]
        fn present_popup(
            &self,
            _controller: &WKWebExtensionController,
            action: &WKWebExtensionAction,
            context: &WKWebExtensionContext,
            done: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            // SAFETY: a property read on the main thread.
            let id = unsafe { context.uniqueIdentifier() }.to_string();
            answer(done, super::actions::present_popup(action, id));
        }

        #[unsafe(method(webExtensionController:didUpdateAction:forExtensionContext:))]
        fn did_update_action(
            &self,
            _controller: &WKWebExtensionController,
            _action: &WKWebExtensionAction,
            _context: &WKWebExtensionContext,
        ) {
            super::notify_actions_changed(self.ivars().container);
        }

        #[unsafe(method(webExtensionController:promptForPermissions:inTab:forExtensionContext:completionHandler:))]
        fn prompt_for_permissions(
            &self,
            _controller: &WKWebExtensionController,
            permissions: &NSSet<NSString>,
            tab: Option<&ProtocolObject<dyn WKWebExtensionTab>>,
            context: &WKWebExtensionContext,
            done: &Done<NSString>,
        ) {
            let asked = Asked::Permissions(done.copy(), Retained::from(permissions));
            self.ask(tab, context, asked);
        }

        #[unsafe(method(webExtensionController:promptForPermissionMatchPatterns:inTab:forExtensionContext:completionHandler:))]
        fn prompt_for_patterns(
            &self,
            _controller: &WKWebExtensionController,
            patterns: &NSSet<WKWebExtensionMatchPattern>,
            tab: Option<&ProtocolObject<dyn WKWebExtensionTab>>,
            context: &WKWebExtensionContext,
            done: &Done<WKWebExtensionMatchPattern>,
        ) {
            let asked = Asked::Patterns(done.copy(), Retained::from(patterns));
            self.ask(tab, context, asked);
        }

        #[unsafe(method(webExtensionController:promptForPermissionToAccessURLs:inTab:forExtensionContext:completionHandler:))]
        fn prompt_for_urls(
            &self,
            _controller: &WKWebExtensionController,
            urls: &NSSet<NSURL>,
            tab: Option<&ProtocolObject<dyn WKWebExtensionTab>>,
            context: &WKWebExtensionContext,
            done: &Done<NSURL>,
        ) {
            let asked = Asked::Urls(done.copy(), Retained::from(urls));
            self.ask(tab, context, asked);
        }

        #[unsafe(method(webExtensionController:openOptionsPageForExtensionContext:completionHandler:))]
        fn open_options(
            &self,
            _controller: &WKWebExtensionController,
            context: &WKWebExtensionContext,
            done: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            answer(done, super::actions::open_options(context));
        }
    }
);

impl HostDelegate {
    /// Asks in the asking tab's window, or the container's front one.
    fn ask(
        &self,
        tab: Option<&ProtocolObject<dyn WKWebExtensionTab>>,
        context: &WKWebExtensionContext,
        asked: Asked,
    ) {
        let container = self.ivars().container;
        let workspace = tab.and_then(|tab| workspace_of_tab(container, tab));
        ask(container, workspace, context, asked);
    }
}

/// Answers WebKit: no error, or one carrying `message`.
fn answer(done: &DynBlock<dyn Fn(*mut NSError)>, result: Result<(), String>) {
    match result {
        Ok(()) => done.call((std::ptr::null_mut(),)),
        Err(message) => {
            log::warn!("extension request failed: {message}");
            let error = NSError::new(1, &NSString::from_str("Wis"));
            done.call((Retained::as_ptr(&error).cast_mut(),));
        }
    }
}

pub(super) fn new_tab(
    container: ContainerId,
    workspace: WorkspaceId,
    label: String,
    webview: &Retained<WKWebView>,
    mtm: MainThreadMarker,
) -> Retained<HostTab> {
    let this = HostTab::alloc(mtm).set_ivars(TabIvars {
        container,
        workspace: Cell::new(workspace),
        label,
        webview: Weak::from_retained(webview),
    });
    // SAFETY: NSObject's init on a freshly allocated instance.
    unsafe { msg_send![super(this), init] }
}

pub(super) fn new_window(
    container: ContainerId,
    workspace: WorkspaceId,
    mtm: MainThreadMarker,
) -> Retained<HostWindow> {
    let this = HostWindow::alloc(mtm).set_ivars(WindowIvars {
        container,
        workspace,
    });
    // SAFETY: NSObject's init on a freshly allocated instance.
    unsafe { msg_send![super(this), init] }
}

pub(super) fn new_delegate(
    container: ContainerId,
    mtm: MainThreadMarker,
) -> Retained<HostDelegate> {
    let this = HostDelegate::alloc(mtm).set_ivars(DelegateIvars { container });
    // SAFETY: NSObject's init on a freshly allocated instance.
    unsafe { msg_send![super(this), init] }
}

#[cfg(test)]
mod tests {
    use objc2_06::ClassType;

    /// Registering a class checks each method against the protocol it
    /// claims, without making any WebKit object.
    #[test]
    fn the_adapters_register_against_their_protocols() {
        for class in [
            super::HostTab::class(),
            super::HostWindow::class(),
            super::HostDelegate::class(),
        ] {
            assert!(class.name().to_str().unwrap().starts_with("WisExtension"));
        }
    }
}
