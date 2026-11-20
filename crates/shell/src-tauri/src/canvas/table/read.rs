//! The table reader: this binary started with `--wis-read-table <kind>
//! <whole|partial>` reads a spreadsheet from stdin, confines itself for good,
//! and writes the table to stdout as JSON.

use wis_core::canvas::table::{csv, Outcome};

use super::{TableKind, CHILD_FLAG, MAX_BYTES, PARTIAL, TIME_LIMIT};

/// Runs this process as the table reader when it was started as one, and
/// never returns then.
pub fn serve_child() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(CHILD_FLAG)) {
        return;
    }
    let kind = args
        .next()
        .and_then(|arg| TableKind::from_arg(arg.to_str()?));
    let partial = args.next().as_deref() == Some(std::ffi::OsStr::new(PARTIAL));
    std::process::exit(kind.map_or(2, |kind| child(kind, partial)));
}

fn child(kind: TableKind, partial: bool) -> i32 {
    use std::io::Read;

    use crate::canvas::document_text::{close_inherited, limit_cpu, seal};

    close_inherited();
    limit_cpu(TIME_LIMIT.as_secs() + 10);
    let mut bytes = Vec::new();
    let read = std::io::stdin()
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > MAX_BYTES {
        return 2;
    }
    if !seal() {
        return 3;
    }

    let outcome = table(kind, &bytes, partial);
    match serde_json::to_writer(std::io::stdout().lock(), &outcome) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

pub(super) fn table(kind: TableKind, bytes: &[u8], partial: bool) -> Outcome {
    match kind {
        TableKind::Csv => csv::read(bytes, partial),
        #[cfg(target_os = "macos")]
        kind => super::workbook::read(kind, bytes),
        #[cfg(not(target_os = "macos"))]
        _ => Outcome::Unreadable,
    }
}
