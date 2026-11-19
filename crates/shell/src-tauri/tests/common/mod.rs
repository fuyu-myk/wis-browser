//! Helpers the renderer's integration tests share.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

/// The pages and closing line the renderer gives for the Word file `bytes`.
pub fn document_pages(bytes: &[u8]) -> (Vec<Value>, Value) {
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    let work = std::env::temp_dir().join(format!(
        "wis-slides-word-test-{}-{}",
        std::process::id(),
        RUNS.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&work).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_wis-browser"))
        .arg("--wis-render-document")
        .arg(&work)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the renderer");
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let out = child.wait_with_output().unwrap();
    std::fs::remove_dir_all(&work).unwrap();
    let mut lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let end = lines.pop().unwrap();
    (lines, end)
}

/// Each page's lines as `(top, text)`.
pub fn page_lines(page: &Value) -> Vec<(f64, String)> {
    page["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| (l[1].as_f64().unwrap(), l[4].as_str().unwrap().to_owned()))
        .collect()
}
