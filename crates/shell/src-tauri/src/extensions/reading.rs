//! Reading an extension folder through WebKit. Main thread only.

use std::cell::RefCell;
use std::path::Path;

use block2_06::RcBlock;
use objc2_06::rc::Retained;
use objc2_06::MainThreadMarker;
use objc2_foundation::{NSError, NSString, NSURL};
use objc2_web_kit::WKWebExtension;

/// Reads the extension at `dir`; `done` gets it, or why it could not be read.
pub(super) fn load_extension(
    dir: &Path,
    mtm: MainThreadMarker,
    done: impl FnOnce(Result<Retained<WKWebExtension>, String>) + 'static,
) {
    let done = RefCell::new(Some(done));
    let block = RcBlock::new(move |extension: *mut WKWebExtension, error: *mut NSError| {
        let Some(done) = done.borrow_mut().take() else {
            return;
        };
        // SAFETY: WebKit hands over a live extension or error, or null.
        let extension = unsafe { Retained::retain(extension) };
        let error = unsafe { Retained::retain(error) };
        done(extension.ok_or_else(|| {
            error.map_or_else(
                || "the extension could not be read".to_string(),
                |e| e.localizedDescription().to_string(),
            )
        }));
    });
    let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&dir.to_string_lossy()), true);
    // SAFETY: main thread; `url` is an absolute file URL to a folder.
    unsafe { WKWebExtension::extensionWithResourceBaseURL_completionHandler(&url, &block, mtm) };
}

/// What WebKit made of an extension, for its install review.
pub(super) struct Facts {
    pub name: String,
    pub version: String,
    pub description: String,
    pub recognised: Vec<String>,
    pub patterns: Vec<String>,
}

pub(super) fn facts_of(extension: &WKWebExtension) -> Facts {
    let text = |s: Option<Retained<NSString>>| s.map(|s| s.to_string()).unwrap_or_default();
    // SAFETY: property reads on the main thread.
    unsafe {
        Facts {
            name: text(extension.displayName()),
            version: text(extension.version()),
            description: text(extension.displayDescription()),
            recognised: extension
                .requestedPermissions()
                .iter()
                .map(|p| p.to_string())
                .collect(),
            patterns: extension
                .allRequestedMatchPatterns()
                .iter()
                .map(|p| p.string().to_string())
                .collect(),
        }
    }
}
