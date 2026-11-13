//! Clearing what extensions stored in a container's extension storage. Main
//! thread only.

use std::collections::HashSet;
use std::ptr::NonNull;

use block2_06::RcBlock;
use objc2_06::rc::Retained;
use objc2_06::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSArray, NSSet};
use objc2_web_kit::{WKWebExtensionController, WKWebExtensionDataRecord, WKWebExtensionDataType};
use wis_core::ContainerId;

use super::host;

/// Whether a stored data record belongs to an extension no longer kept.
fn is_stale(id: &str, size: usize, keep: &HashSet<String>) -> bool {
    size > 0 && !keep.contains(id)
}

/// Clears the stored data of every extension not in `keep` from each listed
/// saved container's extension storage, whether a window shows it or not.
pub(super) fn clear_data(containers: Vec<ContainerId>, keep: HashSet<String>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: a class property, on the main thread.
    let types = unsafe { WKWebExtensionController::allExtensionDataTypes(mtm) };
    for container in containers {
        let controller = host::saved_controller(container).unwrap_or_else(|| {
            // SAFETY: main thread; a controller on the container's storage, alive until the clearing ends.
            unsafe {
                WKWebExtensionController::initWithConfiguration(
                    WKWebExtensionController::alloc(mtm),
                    &super::configuration::persistent_configuration(container, mtm),
                )
            }
        });
        clear_records(controller, types.clone(), keep.clone());
    }
}

fn clear_records(
    controller: Retained<WKWebExtensionController>,
    types: Retained<NSSet<WKWebExtensionDataType>>,
    keep: HashSet<String>,
) {
    let held = controller.clone();
    let removing = types.clone();
    let fetched = RcBlock::new(move |records: NonNull<NSArray<WKWebExtensionDataRecord>>| {
        // SAFETY: WebKit hands over a live array for the length of the call.
        let records = unsafe { records.as_ref() };
        let stale: Vec<Retained<WKWebExtensionDataRecord>> = records
            .iter()
            // SAFETY: property reads on the main thread.
            .filter(|r| unsafe {
                is_stale(
                    &r.uniqueIdentifier().to_string(),
                    r.totalSizeInBytes(),
                    &keep,
                )
            })
            .collect();
        if stale.is_empty() {
            return;
        }

        let stale = NSArray::from_retained_slice(&stale);
        let until_done = held.clone();
        let done = RcBlock::new(move || {
            let _ = &until_done;
        });
        // SAFETY: main thread; the records came from this controller.
        unsafe {
            held.removeDataOfTypes_fromDataRecords_completionHandler(&removing, &stale, &done)
        };
    });
    // SAFETY: main thread; the block keeps the controller alive until it runs.
    unsafe { controller.fetchDataRecordsOfTypes_completionHandler(&types, &fetched) };
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::is_stale;

    #[test]
    fn data_is_cleared_only_for_extensions_no_longer_kept() {
        let keep: HashSet<String> = ["kept".to_string()].into();
        assert!(is_stale("removed", 7, &keep));
        assert!(!is_stale("kept", 7, &keep));
        assert!(!is_stale("removed", 0, &keep));
    }
}
