//! Extension actions: what the toolbar lists, running one with its popup
//! anchored to the button that ran it, and options pages in a window of
//! their own. Main thread only.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use base64::Engine;
use block2_06::RcBlock;
use objc2_06::rc::Retained;
use objc2_06::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_06::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSBackingStoreType,
    NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSPopover, NSPopoverDidCloseNotification,
    NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    NSDictionary, NSNotification, NSNotificationCenter, NSPoint, NSRect, NSRectEdge, NSSize,
    NSString, NSURLRequest, NSURL,
};
use objc2_web_kit::{
    WKWebExtensionAction, WKWebExtensionContext, WKWebExtensionContextPermissionStatus, WKWebView,
};
use wis_core::{ContainerId, WorkspaceId};

use super::{grants, host, ExtensionAction, SiteState};

/// The button rectangle, in window points from the top left.
pub(crate) type Rect = (f64, f64, f64, f64);

/// Where the next popup anchors: a window's content view and the button,
/// and whether Wis is dark (`None` follows the system).
struct Anchor {
    view: Retained<NSView>,
    rect: Rect,
    dark: Option<bool>,
}

/// The popup on screen, and its close observer.
struct Shown {
    id: String,
    popover: Retained<NSPopover>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

const ICON_POINTS: f64 = 32.0;
const CACHED_ICONS: usize = 32;
const OPTIONS_SIZE: (f64, f64) = (820.0, 620.0);

/// A popup that closed this recently was closed by the click now asking to
/// toggle it: AppKit closes it on mouse-down, before the click arrives.
const CLOSING_CLICK: Duration = Duration::from_millis(600);

thread_local! {
    static ANCHOR: RefCell<Option<Anchor>> = const { RefCell::new(None) };
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    static CLOSED: RefCell<Option<(Instant, String)>> = const { RefCell::new(None) };
    static OPTIONS: RefCell<HashMap<String, Retained<NSWindow>>> = RefCell::new(HashMap::new());
    /// Icons already encoded, by image.
    static ICONS: RefCell<Vec<(Retained<NSImage>, String)>> = const { RefCell::new(Vec::new()) };
}

fn png_data_url(image: &NSImage) -> Option<String> {
    let tiff = image.TIFFRepresentation()?;
    let rep = NSBitmapImageRep::imageRepWithData(&tiff)?;
    // SAFETY: an empty property dictionary is valid for PNG.
    let png = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png.to_vec())
    ))
}

fn icon_url(image: Retained<NSImage>) -> Option<String> {
    let known = ICONS.with_borrow(|icons| {
        icons
            .iter()
            .find(|(cached, _)| Retained::as_ptr(cached) == Retained::as_ptr(&image))
            .map(|(_, url)| url.clone())
    });
    if known.is_some() {
        return known;
    }

    let url = png_data_url(&image)?;
    ICONS.with_borrow_mut(|icons| {
        if icons.len() >= CACHED_ICONS {
            icons.remove(0);
        }
        icons.push((image, url.clone()));
    });

    Some(url)
}

/// Whether an extension that runs only on allowed sites wants the page at
/// `url`, and is allowed there.
fn site_state(context: &WKWebExtensionContext, id: &str, url: &NSURL) -> Option<SiteState> {
    if grants::access_of(id)?.all_sites {
        return None;
    }
    let host = wis_core::extensions::access::plain_host(&url.host()?.to_string())?;
    // SAFETY: property reads on the main thread.
    let (wants, status) = unsafe {
        let wants = context.hasInjectedContentForURL(url)
            || context
                .webExtension()
                .allRequestedMatchPatterns()
                .iter()
                .any(|p| p.matchesURL(Some(url)));
        (wants, context.permissionStatusForURL(url))
    };
    wants.then_some(SiteState {
        host,
        allowed: status.0 >= WKWebExtensionContextPermissionStatus::GrantedImplicitly.0,
    })
}

/// The actions of `ids` running in `container`, for the workspace's active tab.
pub(super) fn list(
    container: ContainerId,
    workspace: WorkspaceId,
    ids: &[String],
) -> Vec<ExtensionAction> {
    let tab = host::selected_tab(container, workspace);
    let url = tab.as_ref().and_then(|t| t.page_url()).filter(|u| {
        u.scheme()
            .is_some_and(|s| s.to_string().starts_with("http"))
    });
    let tab = tab.as_deref().map(ProtocolObject::from_ref);
    let size = NSSize::new(ICON_POINTS, ICON_POINTS);
    ids.iter()
        .filter_map(|id| {
            let context = host::context_of(container, id)?;
            // SAFETY: property reads on the main thread.
            unsafe {
                let extension = context.webExtension();
                let action = context.actionForTab(tab);
                let icon = action
                    .as_ref()
                    .and_then(|a| a.iconForSize(size))
                    .or_else(|| extension.iconForSize(size));
                Some(ExtensionAction {
                    id: id.clone(),
                    name: extension
                        .displayName()
                        .map(|n| n.to_string())
                        .unwrap_or_default(),
                    label: action
                        .as_ref()
                        .map(|a| a.label().to_string())
                        .unwrap_or_default(),
                    badge: action
                        .as_ref()
                        .map(|a| a.badgeText().to_string())
                        .unwrap_or_default(),
                    enabled: action.as_ref().is_some_and(|a| a.isEnabled()),
                    has_options: extension.hasOptionsPage(),
                    icon: icon.and_then(icon_url),
                    site: url.as_deref().and_then(|u| site_state(&context, id, u)),
                })
            }
        })
        .collect()
}

/// Runs an extension's action on the active tab; a popup it opens anchors to
/// `rect` in the window whose content view is `view`.
pub(super) fn run(
    container: ContainerId,
    workspace: WorkspaceId,
    id: &str,
    view: *mut c_void,
    rect: Rect,
    dark: Option<bool>,
) -> bool {
    let Some(context) = host::context_of(container, id) else {
        return false;
    };
    // SAFETY: tao's live content view of the calling window, on the main thread.
    let Some(view) = (unsafe { Retained::retain(view.cast::<NSView>()) }) else {
        return false;
    };
    ANCHOR.set(Some(Anchor { view, rect, dark }));
    host::focus(workspace);
    let tab = host::selected_tab(container, workspace);
    // SAFETY: main thread; the tab is alive for the call.
    unsafe { context.performActionForTab(tab.as_deref().map(ProtocolObject::from_ref)) };
    true
}

/// Shows the action's popup at the last anchor.
pub(super) fn present_popup(action: &WKWebExtensionAction, id: String) -> Result<(), String> {
    let anchor = ANCHOR.take().ok_or("no button to anchor the popup to")?;
    // SAFETY: a property read on the main thread.
    let popover = unsafe { action.popupPopover() }.ok_or("the extension has no popup")?;
    let (x, y, width, height) = anchor.rect;
    let (y, edge) = if anchor.view.isFlipped() {
        (y, NSRectEdge::MaxY)
    } else {
        (
            anchor.view.bounds().size.height - y - height,
            NSRectEdge::MinY,
        )
    };
    let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
    let appearance = anchor.dark.and_then(|dark| {
        // SAFETY: AppKit's appearance name constants.
        NSAppearance::appearanceNamed(unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        })
    });
    popover.setAppearance(appearance.as_deref());
    dismiss_popup();
    popover.showRelativeToRect_ofView_preferredEdge(rect, &anchor.view, edge);

    let observer = observe_close(&popover);
    SHOWN.set(Some(Shown {
        id,
        popover,
        observer,
    }));
    Ok(())
}

fn forget(shown: &Shown) {
    // SAFETY: main thread; the observer was registered with the default center.
    unsafe { NSNotificationCenter::defaultCenter().removeObserver((*shown.observer).as_ref()) };
}

fn observe_close(popover: &NSPopover) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let closed = RcBlock::new(|_: NonNull<NSNotification>| {
        let shown = SHOWN.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.take()));
        if let Some(shown) = shown {
            forget(&shown);
            CLOSED.set(Some((Instant::now(), shown.id)));
        }
    });
    // SAFETY: main thread; the observer is removed when the popover closes or
    // another popup replaces it.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSPopoverDidCloseNotification),
            Some(popover),
            None,
            &closed,
        )
    }
}

/// Closes the popup on screen. Names the extension whose popup there was, or
/// whose popup closed a moment ago because of the click asking.
pub(super) fn dismiss_popup() -> Option<String> {
    let shown = SHOWN.with(|s| s.borrow_mut().take());
    if let Some(shown) = shown {
        forget(&shown);
        if shown.popover.isShown() {
            // SAFETY: main thread; closing a popover on screen.
            unsafe { shown.popover.performClose(None) };
        }
        CLOSED.set(None);
        return Some(shown.id);
    }
    CLOSED
        .take()
        .filter(|(at, _)| at.elapsed() < CLOSING_CLICK)
        .map(|(_, id)| id)
}

/// Opens an extension's options page in a window of its own, built on the
/// extension's configuration, or brings an open one forward.
pub(super) fn open_options(context: &WKWebExtensionContext) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    // SAFETY: property reads on the main thread.
    let (id, name, url, config) = unsafe {
        (
            context.uniqueIdentifier().to_string(),
            context
                .webExtension()
                .displayName()
                .map(|n| n.to_string())
                .unwrap_or_default(),
            context
                .optionsPageURL()
                .ok_or("this extension has no options page")?,
            context
                .webViewConfiguration()
                .ok_or("this extension is not running")?,
        )
    };
    let open = OPTIONS.with_borrow(|windows| windows.get(&id).cloned());
    if let Some(window) = open.filter(|w| w.isVisible()) {
        window.makeKeyAndOrderFront(None);
        return Ok(());
    }

    let frame = NSRect::new(NSPoint::ZERO, NSSize::new(OPTIONS_SIZE.0, OPTIONS_SIZE.1));
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    // SAFETY: main thread; the window owns the web view, and the table keeps
    // the window alive after it closes so it is never freed from under AppKit.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        let identifier = NSString::from_str(crate::chrome::popup::NOT_A_POPUP);
        let _: () = objc2_06::msg_send![&window, setIdentifier: &*identifier];
        window.setTitle(&NSString::from_str(&format!("{name} options")));
        let webview = WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &config);
        window.setContentView(Some(&webview));
        webview.loadRequest(&NSURLRequest::requestWithURL(&url));
        window
    };
    window.center();
    window.makeKeyAndOrderFront(None);
    OPTIONS.with_borrow_mut(|windows| windows.insert(id, window));

    Ok(())
}
