//! Spreadsheets opened as canvas tables. A short lived child of this binary
//! reads the file (`read.rs`), confined like the document reader: no network,
//! no services, no writes. What it sends is bounded and tidied again here.

mod read;
#[cfg(target_os = "macos")]
mod workbook;

use std::borrow::Cow;
use std::time::Duration;

use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use wis_core::canvas::table::{checked, Outcome, MAX_TABLE_BYTES};
use wis_core::{WisError, WisResult};

pub use read::serve_child;

const CHILD_FLAG: &str = "--wis-read-table";
const PARTIAL: &str = "partial";
pub const MAX_BYTES: usize = 40 * 1024 * 1024;
pub const MAX_MESSAGE: usize = MAX_BYTES.div_ceil(3) * 4 + 4096;
const TIME_LIMIT: Duration = Duration::from_secs(60);
const MAX_FOOTPRINT: u64 = 1024 * 1024 * 1024;
const MEMORY_CHECK: Duration = Duration::from_millis(50);
const MAX_WRITTEN: usize = MAX_TABLE_BYTES + 64 * 1024;
const OLE: &[u8] = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1";
static READERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TableKind {
    Xlsx,
    Xlsb,
    Xls,
    Ods,
    Csv,
}

impl TableKind {
    const ALL: [Self; 5] = [Self::Xlsx, Self::Xlsb, Self::Xls, Self::Ods, Self::Csv];

    fn arg(self) -> &'static str {
        match self {
            Self::Xlsx => "xlsx",
            Self::Xlsb => "xlsb",
            Self::Xls => "xls",
            Self::Ods => "ods",
            Self::Csv => "csv",
        }
    }

    fn from_arg(arg: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.arg() == arg)
    }

    /// Whether `bytes` open as a workbook does: a zip, or an Office compound
    /// file (old Excel, or a workbook locked with a password). Text is checked as it is read.
    fn fits(self, bytes: &[u8]) -> bool {
        self == Self::Csv || bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(OLE)
    }
}

#[derive(Deserialize)]
struct Envelope<'a> {
    kind: TableKind,
    #[serde(default)]
    partial: bool,
    #[serde(borrow)]
    data: Cow<'a, str>,
}

pub fn is_table_request(text: &str) -> bool {
    crate::canvas::agent::op_of(text).is_some_and(|op| op.starts_with(r#"openTable""#))
}

fn refused(message: &str) -> WisError {
    WisError::InvalidInput {
        message: message.into(),
    }
}

pub fn receive(label: String, text: String) {
    let Some(app) = crate::canvas::agent::app() else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        let id = crate::canvas::page::head_id(&text).map_or(Value::Null, Value::from);
        let reply = match answer(text).await {
            Ok(opened) => json!({ "id": id, "ok": true, "value": opened }),
            Err(WisError::InvalidInput { message }) => {
                json!({ "id": id, "ok": false, "error": message })
            }
            Err(err) => {
                log::warn!("opening a table: {err}");
                json!({ "id": id, "ok": false, "error": "Wis could not open that file." })
            }
        };
        crate::canvas::page::deliver(app, &label, &reply.to_string());
    });
}

/// Claims the reader before decoding, and lets the request go once the file
/// is out of it.
async fn answer(text: String) -> WisResult<Outcome> {
    let Ok(_reader) = READERS.try_acquire() else {
        return Err(refused(
            "Wis is opening another file. Try again once it is open.",
        ));
    };
    let (kind, partial, bytes) = {
        let envelope = serde_json::from_str::<Envelope>(&text)
            .map_err(|_| refused("Wis could not read that request."))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(envelope.data.as_bytes())
            .map_err(|_| refused("Wis could not read that file."))?;
        (envelope.kind, envelope.partial, bytes)
    };
    drop(text);
    open(kind, partial, bytes).await
}

/// Reads `bytes` as a `kind` table in a child process.
pub async fn open(kind: TableKind, partial: bool, bytes: Vec<u8>) -> WisResult<Outcome> {
    if bytes.len() > MAX_BYTES {
        return Err(refused(
            "That file is over 40 MB, too large to open on a canvas.",
        ));
    }
    if !kind.fits(&bytes) {
        return Ok(Outcome::Unreadable);
    }
    if !cfg!(target_os = "macos") {
        return Err(refused("Opening spreadsheets needs macOS for now."));
    }
    let written = run_child(kind, partial, bytes).await?;
    if written.is_empty() {
        return Ok(Outcome::Unreadable);
    }
    Ok(match serde_json::from_slice::<Outcome>(&written) {
        Ok(outcome) => checked(outcome),
        Err(err) => {
            log::warn!("table reader: it wrote what it never writes ({err})");
            Outcome::Unreadable
        }
    })
}

/// What the reader wrote, once it has exited successfully.
async fn run_child(kind: TableKind, partial: bool, bytes: Vec<u8>) -> WisResult<Vec<u8>> {
    use std::process::Stdio;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let spawned = std::env::current_exe().and_then(|exe| {
        tokio::process::Command::new(exe)
            .args([
                CHILD_FLAG,
                kind.arg(),
                if partial { PARTIAL } else { "whole" },
            ])
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
    });
    let mut child = match spawned {
        Ok(child) => child,
        Err(err) => {
            log::warn!("starting the table reader: {err}");
            return Ok(Vec::new());
        }
    };
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Ok(Vec::new());
    };

    let pid = child.id();
    let read = async move {
        stdin.write_all(&bytes).await?;
        drop((stdin, bytes));
        let mut written = Vec::new();
        stdout
            .take(MAX_WRITTEN as u64 + 1)
            .read_to_end(&mut written)
            .await?;
        Ok::<_, std::io::Error>(written)
    };
    let written = tokio::select! {
        read = tokio::time::timeout(TIME_LIMIT, read) => match read {
            Ok(Ok(written)) => written,
            Ok(Err(err)) => {
                log::warn!("table reader: {err}");
                Vec::new()
            }
            Err(_) => return Err(refused("That file took too long to open.")),
        },
        () = crate::canvas::deck::over_memory(pid, MAX_FOOTPRINT, MEMORY_CHECK) => {
            return Err(refused("That file needs too much memory to open."));
        }
    };
    let status = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    if written.len() > MAX_WRITTEN || !matches!(status, Ok(Ok(status)) if status.success()) {
        log::warn!(
            "table reader: wrote {} bytes, ended {status:?}",
            written.len()
        );
        return Ok(Vec::new());
    }

    Ok(written)
}

#[cfg(test)]
mod tests;
