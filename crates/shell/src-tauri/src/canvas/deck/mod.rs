//! Decks: a PDF opened as slides on a canvas. A confined child of this binary
//! draws each page and finds its lines of text (`render.rs`); the pictures go
//! to the canvas image store and the page gets back their ids and the text.

#[cfg(target_os = "macos")]
mod builds;
#[cfg(target_os = "macos")]
mod diagrams;
#[cfg(target_os = "macos")]
mod drawn;
#[cfg(target_os = "macos")]
mod fills;
mod layers;
#[cfg(target_os = "macos")]
mod notes;
#[cfg(target_os = "macos")]
mod outline;
#[cfg(target_os = "macos")]
mod pictures;
#[cfg(target_os = "macos")]
mod pptx;
mod render;
#[cfg(target_os = "macos")]
mod shapes;
mod slides;
#[cfg(target_os = "macos")]
mod theme;
#[cfg(target_os = "macos")]
mod timing;

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wis_core::canvas::image::{ImageBytes, ImageType};
use wis_core::{WisError, WisResult};

use crate::canvas::images;
use crate::canvas::store::CanvasTab;
use render::Emitted;

/// Runs this process as a deck renderer when it was started as one, and
/// never returns then.
pub fn serve_child() {
    render::serve_child();
    slides::serve_child();
}

pub const MAX_BYTES: usize = 40 * 1024 * 1024;
pub const MAX_MESSAGE: usize = MAX_BYTES.div_ceil(3) * 4 + 4096;
pub const MAX_SLIDES: usize = 120;
pub const MAX_NOTE_CHARS: usize = 10_000;
/// The longest side of a slide's picture, and of its preview.
const FULL_SIDE: u32 = 2048;
const SMALL_SIDE: u32 = 400;
const TIME_LIMIT: Duration = Duration::from_secs(120);
/// The largest pictures a 2048 px slide and its preview come to as JPEGs.
const MAX_FULL_BYTES: usize = 8 * 1024 * 1024;
const MAX_SMALL_BYTES: usize = 1024 * 1024;
/// What the line buffer keeps between lines.
const LINE_KEPT: usize = 4 * 1024 * 1024;
/// The longest line the renderer may write: two pictures, a slide's builds and the text.
const MAX_EMITTED: u64 = ((MAX_FULL_BYTES + MAX_SMALL_BYTES + layers::MAX_BUILD_BYTES).div_ceil(3)
    * 4
    + 256 * 1024) as u64;
const MAX_TOTAL: usize = 100_000;
const MAX_STORED: usize = 256 * 1024 * 1024;
/// The renderer's memory before it is stopped.
const MAX_FOOTPRINT: u64 = 1536 * 1024 * 1024;
/// One deck opens at a time, across every canvas tab.
static RENDERERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// A line of a slide's text: left, top, width and height as fractions of the
/// slide, then the text.
pub type Line = (f64, f64, f64, f64, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeckKind {
    Pdf,
    Pptx,
}

impl DeckKind {
    fn child_flag(self) -> &'static str {
        match self {
            Self::Pdf => render::CHILD_FLAG,
            Self::Pptx => slides::CHILD_FLAG,
        }
    }
}

#[derive(Deserialize)]
struct Envelope<'a> {
    kind: DeckKind,
    #[serde(borrow)]
    data: Cow<'a, str>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct SlideImage {
    pub id: String,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Slide {
    pub image: SlideImage,
    pub lines: Vec<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<layers::Build>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Outcome {
    Opened {
        slides: Vec<Slide>,
        total: usize,
        /// Why the rest of the file did not open, when it stopped short.
        #[serde(skip_serializing_if = "Option::is_none")]
        stopped: Option<String>,
    },
    Locked,
    Unreadable,
}

/// The page writes `{"id":...,"op":...}` first, so a deck is told apart
/// without parsing the file it carries.
pub fn is_deck_request(text: &str) -> bool {
    crate::canvas::agent::op_of(text).is_some_and(|op| op.starts_with(r#"openDeck""#))
}

fn refused(message: &str) -> WisError {
    WisError::InvalidInput {
        message: message.into(),
    }
}

pub fn receive(label: String, tab: CanvasTab, text: String) {
    let Some(app) = crate::canvas::agent::app() else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        let id = crate::canvas::page::head_id(&text).map_or(Value::Null, Value::from);
        let reply = match answer(&label, tab, text).await {
            Ok(opened) => json!({ "id": id, "ok": true, "value": opened }),
            Err(WisError::InvalidInput { message }) => {
                json!({ "id": id, "ok": false, "error": message })
            }
            Err(err) => {
                log::warn!("opening a deck: {err}");
                json!({ "id": id, "ok": false, "error": "Wis could not open that file." })
            }
        };
        crate::canvas::page::deliver(app, &label, &reply.to_string());
    });
}

/// Claims the renderer before decoding, and lets the request go once the
/// file is out of it.
async fn answer(label: &str, tab: CanvasTab, text: String) -> WisResult<Outcome> {
    let Ok(_renderer) = RENDERERS.try_acquire() else {
        return Err(refused(
            "Wis is opening another file. Try again once it is open.",
        ));
    };
    let (kind, bytes) = {
        let envelope = serde_json::from_str::<Envelope>(&text)
            .map_err(|_| refused("Wis could not read that request."))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(envelope.data.as_bytes())
            .map_err(|_| refused("Wis could not read that file."))?;
        (envelope.kind, bytes)
    };
    drop(text);
    open(tab, label, kind, bytes).await
}

fn fits(kind: DeckKind, bytes: &[u8]) -> bool {
    match kind {
        DeckKind::Pdf => bytes[..bytes.len().min(1024)]
            .windows(5)
            .any(|w| w == b"%PDF-"),
        DeckKind::Pptx => bytes.starts_with(b"PK\x03\x04"),
    }
}

/// Opens `bytes` as slides in a child process, keeping each slide's pictures.
pub async fn open(
    tab: CanvasTab,
    label: &str,
    kind: DeckKind,
    bytes: Vec<u8>,
) -> WisResult<Outcome> {
    if bytes.len() > MAX_BYTES {
        return Err(refused(
            "That file is over 40 MB, too large to open on a canvas.",
        ));
    }
    if !fits(kind, &bytes) {
        return Ok(Outcome::Unreadable);
    }
    if !cfg!(target_os = "macos") {
        return Err(refused("Opening slides needs macOS for now."));
    }
    rendered(keeper(tab, label.to_owned()), kind, bytes).await
}

/// Keeps a slide's pictures, with a preview when it has one, for the tab's
/// workspace while the tab is still open, for private workspaces.
type Keeper = Arc<dyn Fn(ImageBytes, Option<ImageBytes>) -> WisResult<String> + Send + Sync>;

fn keeper(tab: CanvasTab, label: String) -> Keeper {
    Arc::new(move |full, small| {
        if crate::canvas::page::tab_for(&label) != Some(tab) {
            return Err(refused("The canvas closed."));
        }
        match small {
            Some(small) => images::put_pair(tab, full, small),
            None => images::put_bytes(tab, full),
        }
    })
}

/// How the renderer finished, when it did.
#[derive(Debug, PartialEq)]
enum Ending {
    End(usize),
    Locked,
    Unreadable,
}

/// Why reading the renderer stopped short.
#[derive(Debug)]
enum Stop {
    /// It broke off, or wrote what it never writes.
    Broken(&'static str),
    /// Keeping a picture failed.
    Kept(WisError),
    Slow,
    Memory,
}

/// The PowerPoint renderer's own tmp folder, removed with everything in it
/// once the render is over, even when the renderer was killed.
struct Work(std::path::PathBuf);

const WORK_PREFIX: &str = "wis-slides-";
const STALE_WORK: Duration = Duration::from_secs(10 * 60);

impl Work {
    fn create() -> std::io::Result<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos());
        let temp = std::env::temp_dir();
        sweep(&temp);

        let path = temp.join(format!(
            "{WORK_PREFIX}{}-{next}-{nanos:09}",
            std::process::id()
        ));

        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
            .create(&path)?;

        #[cfg(not(unix))]
        std::fs::DirBuilder::new().create(&path)?;

        Ok(Self(path))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let path = std::mem::take(&mut self.0);
        let remove = move || {
            if let Err(err) = std::fs::remove_dir_all(&path) {
                log::warn!("removing a deck's working folder: {err}");
            }
        };
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => drop(runtime.spawn_blocking(remove)),
            Err(_) => remove(),
        }
    }
}

/// Removes working folders a crash or a power cut left behind.
fn sweep(temp: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        let stale = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > STALE_WORK));
        if stale && entry.file_name().to_string_lossy().starts_with(WORK_PREFIX) {
            if let Err(err) = std::fs::remove_dir_all(entry.path()) {
                log::warn!("sweeping an old deck folder: {err}");
            }
        }
    }
}

async fn rendered(keep: Keeper, kind: DeckKind, bytes: Vec<u8>) -> WisResult<Outcome> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;

    let work = match kind {
        DeckKind::Pptx => match tokio::task::spawn_blocking(Work::create).await {
            Ok(Ok(work)) => Some(work),
            Ok(Err(err)) => {
                log::warn!("making a deck's working folder: {err}");
                return Ok(Outcome::Unreadable);
            }
            Err(err) => {
                log::warn!("making a deck's working folder: {err}");
                return Ok(Outcome::Unreadable);
            }
        },
        DeckKind::Pdf => None,
    };
    let spawned = std::env::current_exe().and_then(|exe| {
        tokio::process::Command::new(exe)
            .arg(kind.child_flag())
            .args(work.iter().map(|work| &work.0))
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
            log::warn!("starting the deck renderer: {err}");
            return Ok(Outcome::Unreadable);
        }
    };
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Ok(Outcome::Unreadable);
    };
    if stdin.write_all(&bytes).await.is_err() {
        return Ok(Outcome::Unreadable);
    }
    drop((stdin, bytes));

    let mut slides = Vec::new();
    let ended = tokio::select! {
        ended = tokio::time::timeout(TIME_LIMIT, gather(stdout, &mut slides, keep)) => {
            ended.unwrap_or(Err(Stop::Slow))
        }
        () = over_memory(child.id()) => Err(Stop::Memory),
    };
    if let Err(Stop::Broken(why)) = &ended {
        let status = tokio::time::timeout(Duration::from_millis(500), child.wait()).await;
        log::warn!("deck renderer: {why} ({status:?})");
    }
    if let Err(err) = child.kill().await {
        log::debug!("deck renderer was already gone: {err}");
    }
    outcome(slides, ended)
}

/// What the page is told: the slides kept, even when the rest stopped short.
fn outcome(slides: Vec<Slide>, ended: Result<Ending, Stop>) -> WisResult<Outcome> {
    let reason = match ended {
        Ok(Ending::End(total)) if !slides.is_empty() => {
            let total = total.clamp(slides.len(), MAX_TOTAL);
            return Ok(Outcome::Opened {
                slides,
                total,
                stopped: None,
            });
        }
        Ok(Ending::Locked) if slides.is_empty() => return Ok(Outcome::Locked),
        Ok(_) | Err(Stop::Broken(_)) if slides.is_empty() => return Ok(Outcome::Unreadable),
        Ok(_) | Err(Stop::Broken(_)) => "Wis could not read the rest of the file.".to_owned(),
        Err(Stop::Slow) if slides.is_empty() => {
            return Err(refused("That file took too long to open."))
        }
        Err(Stop::Slow) => "The rest took too long to open.".to_owned(),
        Err(Stop::Memory) => {
            log::warn!("deck renderer: passed its memory limit");
            if slides.is_empty() {
                return Err(refused("That file needs too much memory to open."));
            }
            "The rest needed too much memory.".to_owned()
        }
        Err(Stop::Kept(WisError::InvalidInput { message })) if slides.is_empty() => {
            return Err(refused(&message))
        }
        Err(Stop::Kept(WisError::InvalidInput { message })) => message,
        Err(Stop::Kept(err)) => {
            log::warn!("keeping a deck's pictures: {err}");
            if slides.is_empty() {
                return Err(refused("Wis could not keep that file's slides."));
            }
            "Wis could not keep the rest.".to_owned()
        }
    };
    let total = slides.len();
    Ok(Outcome::Opened {
        slides,
        total,
        stopped: Some(reason),
    })
}

/// Reads the renderer's lines into `slides`, keeping each picture pair.
async fn gather<R>(stdout: R, slides: &mut Vec<Slide>, keep: Keeper) -> Result<Ending, Stop>
where
    R: tokio::io::AsyncRead + Unpin,
{
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

    let mut reader = BufReader::new(stdout.take(MAX_EMITTED));
    let mut line = Vec::new();
    let mut budget = Budget::default();
    loop {
        line.clear();
        line.shrink_to(LINE_KEPT);
        reader.get_mut().set_limit(MAX_EMITTED);
        let read = reader.read_until(b'\n', &mut line).await;
        if read.map_or(true, |n| n == 0) || line.last() != Some(&b'\n') {
            return Err(Stop::Broken("it ended early"));
        }

        let emitted = serde_json::from_slice::<Emitted>(&line)
            .map_err(|_| Stop::Broken("it wrote a line it never writes"))?;
        let (w, h, full, small, lines, notes, build) = match emitted {
            Emitted::Page {
                w,
                h,
                full,
                small,
                lines,
                notes,
                build,
            } => (w, h, full, small, lines, notes, build),
            Emitted::End { total } => return Ok(Ending::End(total)),
            Emitted::Locked => return Ok(Ending::Locked),
            Emitted::Unreadable => return Ok(Ending::Unreadable),
        };
        if slides.len() == MAX_SLIDES {
            return Err(Stop::Broken("it sent more pages than a deck keeps"));
        }

        let (Some(full), Some(small)) = (
            picture(&full, MAX_FULL_BYTES),
            picture(&small, MAX_SMALL_BYTES),
        ) else {
            return Err(Stop::Broken("it wrote a picture that is not a JPEG"));
        };
        if !checked_sizes(&full, &small, w, h) {
            return Err(Stop::Broken("its pictures are not the size it said"));
        }

        let build = build
            .map(|build| layers::checked(build, w, h))
            .transpose()
            .map_err(Stop::Broken)?
            .flatten();
        let pictures = full.bytes.len() + small.bytes.len();
        let build = build.filter(|build| budget.fits(pictures + build.bytes()));
        if !budget.take(pictures + build.as_ref().map_or(0, layers::Checked::bytes)) {
            return Err(Stop::Broken("its pictures passed the deck's limit"));
        }

        let keep = Arc::clone(&keep);
        let (id, build) = tokio::task::spawn_blocking(move || {
            let id = keep(full, Some(small))?;
            let build =
                build.and_then(|build| layers::kept(build, w, h, |image| keep(image, None)).ok());
            Ok((id, build))
        })
        .await
        .map_err(|_| Stop::Broken("keeping a picture failed"))?
        .map_err(Stop::Kept)?;
        slides.push(slide(id, w, h, lines, notes, build));
    }
}

/// Resolves once the renderer's memory passes `MAX_FOOTPRINT`.
async fn over_memory(pid: Option<u32>) {
    let Some(pid) = pid else {
        return std::future::pending().await;
    };
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    loop {
        tick.tick().await;
        if footprint(pid).is_some_and(|bytes| bytes > MAX_FOOTPRINT) {
            return;
        }
    }
}

#[cfg(target_os = "macos")]
fn footprint(pid: u32) -> Option<u64> {
    let pid = libc::c_int::try_from(pid).ok()?;
    // SAFETY: all zeroes is a valid `rusage_info_v2`, which flavour 2 fills;
    // the child is not reaped while its `Child` is held, so the pid is its own.
    unsafe {
        let mut info: libc::rusage_info_v2 = std::mem::zeroed();
        let read = libc::proc_pid_rusage(
            pid,
            libc::RUSAGE_INFO_V2,
            std::ptr::from_mut(&mut info).cast(),
        );
        (read == 0).then_some(info.ri_phys_footprint)
    }
}

#[cfg(not(target_os = "macos"))]
fn footprint(_pid: u32) -> Option<u64> {
    None
}

/// What a deck's pictures have taken so far.
#[derive(Default)]
struct Budget(usize);

impl Budget {
    /// Whether `bytes` more would fit in [`MAX_STORED`], taking nothing.
    fn fits(&self, bytes: usize) -> bool {
        self.0.saturating_add(bytes) <= MAX_STORED
    }

    /// Whether `bytes` more still fit in [`MAX_STORED`].
    fn take(&mut self, bytes: usize) -> bool {
        self.0 = self.0.saturating_add(bytes);
        self.0 <= MAX_STORED
    }
}

/// A JPEG the renderer wrote, checked by its bytes.
fn picture(data: &str, max: usize) -> Option<ImageBytes> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    ImageBytes::read(bytes, max).filter(|image| image.kind == ImageType::Jpeg)
}

/// The width and height a JPEG's frame header gives.
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }

    let mut at = 2;
    while let Some(&[0xFF, marker, high, low]) = bytes.get(at..at + 4) {
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let frame = bytes.get(at + 5..at + 9)?;
            let h = u16::from_be_bytes([frame[0], frame[1]]);
            let w = u16::from_be_bytes([frame[2], frame[3]]);
            return Some((u32::from(w), u32::from(h)));
        }

        let length = usize::from(u16::from_be_bytes([high, low]));
        if marker == 0xDA || length < 2 {
            return None;
        }

        at += 2 + length;
    }

    None
}

/// Both pictures must be what the renderer draws: the slide at the size it
/// said, within `FULL_SIDE`, and a preview within `SMALL_SIDE`.
fn checked_sizes(full: &ImageBytes, small: &ImageBytes, w: u32, h: u32) -> bool {
    let within = |image: &ImageBytes, side: u32| {
        jpeg_size(&image.bytes).filter(|&(w, h)| w.min(h) >= 1 && w.max(h) <= side)
    };
    matches!(
        (within(full, FULL_SIDE), within(small, SMALL_SIDE)),
        (Some(size), Some(_)) if size == (w, h)
    )
}

/// Notes as kept: controls but line breaks and tabs dropped, within the
/// cap; None when blank.
fn kept_notes(text: String) -> Option<String> {
    let kept: String = text
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(MAX_NOTE_CHARS)
        .collect();
    let kept = kept.trim();
    (!kept.is_empty()).then(|| kept.to_owned())
}

/// The renderers read untrusted files, so their text is tidied again.
fn slide(
    id: String,
    w: u32,
    h: u32,
    lines: Vec<Line>,
    notes: Option<String>,
    build: Option<layers::Build>,
) -> Slide {
    let placed = lines
        .into_iter()
        .map(|(x, y, w, h, text)| ([x, y, w, h], text));
    Slide {
        image: SlideImage { id, w, h },
        lines: render::keep_lines(placed),
        notes: notes.and_then(kept_notes),
        build,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\npixels";

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    /// A JPEG with only its start and a baseline frame header of `w` by `h`.
    fn sized(w: u16, h: u16) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46];
        bytes.extend([0xFF, 0xC0, 0x00, 0x11, 0x08]);
        bytes.extend(h.to_be_bytes());
        bytes.extend(w.to_be_bytes());
        bytes.extend([0x03; 9]);
        bytes
    }

    fn page_line(w: u16, h: u16) -> String {
        let page = Emitted::Page {
            w: w.into(),
            h: h.into(),
            full: b64(&sized(w, h)),
            small: b64(&sized(400, 225)),
            lines: vec![(0.1, 0.1, 0.5, 0.05, "Title".into())],
            notes: Some("Say \u{0}hello".into()),
            build: None,
        };
        serde_json::to_string(&page).unwrap() + "\n"
    }

    fn end_line(total: usize) -> String {
        serde_json::to_string(&Emitted::End { total }).unwrap() + "\n"
    }

    /// Keeps pictures by counting them, failing from `fail_at`-th onwards.
    fn counting(fail_at: usize) -> Keeper {
        let kept = std::sync::atomic::AtomicUsize::new(0);
        Arc::new(move |_full, _small| {
            let n = kept.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n >= fail_at {
                return Err(refused(
                    "This private workspace is holding as many images as it can.",
                ));
            }
            Ok(format!("{n:032x}"))
        })
    }

    async fn read(stream: String, keep: Keeper) -> (Vec<Slide>, Result<Ending, Stop>) {
        let mut slides = Vec::new();
        let ended = gather(stream.as_bytes(), &mut slides, keep).await;
        (slides, ended)
    }

    #[test]
    fn decks_are_told_apart_by_their_head() {
        assert!(is_deck_request(
            r#"{"id":4,"op":"openDeck","kind":"pdf","data":"JVBERi0="}"#
        ));
        assert!(!is_deck_request(r#"{"id":4,"op":"openDecks"}"#));
        assert!(!is_deck_request(r#"{"id":4,"op":"save","doc":"openDeck"}"#));
    }

    #[test]
    fn requests_name_their_kind_and_lend_their_file() {
        let envelope: Envelope =
            serde_json::from_str(r#"{"id":4,"op":"openDeck","kind":"pdf","data":"JVBERi0="}"#)
                .unwrap();
        assert_eq!(envelope.kind, DeckKind::Pdf);
        assert!(matches!(envelope.data, Cow::Borrowed("JVBERi0=")));
        assert!(serde_json::from_str::<Envelope>(
            r#"{"id":4,"op":"openDeck","kind":"exe","data":""}"#
        )
        .is_err());
    }

    #[test]
    fn a_jpeg_says_its_size_in_its_frame_header() {
        assert_eq!(jpeg_size(&sized(2048, 1152)), Some((2048, 1152)));
        let mut progressive = sized(400, 225);
        progressive[9] = 0xC2;
        assert_eq!(jpeg_size(&progressive), Some((400, 225)));
        let mut table = sized(9, 9);
        table[9] = 0xC4;
        assert_eq!(jpeg_size(&table), None);
        assert_eq!(jpeg_size(&[0xFF, 0xD8, 0xFF, 0xC0, 0x00]), None);
        assert_eq!(jpeg_size(b"not a jpeg"), None);
    }

    #[test]
    fn only_jpegs_within_their_limit_are_kept() {
        assert!(picture(&b64(&sized(4, 4)), 100).is_some());
        assert!(picture(&b64(PNG), 100).is_none());
        assert!(picture(&b64(&sized(4, 4)), 3).is_none());
        assert!(picture("not base64!", 100).is_none());
    }

    #[test]
    fn pictures_must_be_the_size_the_renderer_said() {
        let full = picture(&b64(&sized(2048, 1152)), MAX_FULL_BYTES).unwrap();
        let small = picture(&b64(&sized(400, 225)), MAX_SMALL_BYTES).unwrap();
        assert!(checked_sizes(&full, &small, 2048, 1152));
        assert!(!checked_sizes(&full, &small, 2048, 1000));
        let huge = picture(&b64(&sized(60_000, 60_000)), MAX_FULL_BYTES).unwrap();
        assert!(!checked_sizes(&huge, &small, 60_000, 60_000));
        let big_preview = picture(&b64(&sized(2048, 1152)), MAX_SMALL_BYTES).unwrap();
        assert!(!checked_sizes(&full, &big_preview, 2048, 1152));
    }

    #[test]
    fn a_deck_stores_only_so_much() {
        let mut budget = Budget::default();
        assert!(budget.take(MAX_STORED - 10));
        assert!(budget.take(10));
        assert!(!budget.take(1));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_renderer_s_memory_can_be_read() {
        let mine = footprint(std::process::id()).unwrap();
        assert!(mine > 1024 * 1024 && mine < MAX_FOOTPRINT);
    }

    #[test]
    fn the_renderer_s_text_is_tidied_again() {
        let long = "z".repeat(1000);
        let made = slide(
            "a".repeat(32),
            2048,
            1152,
            vec![
                (-1.0, 0.5, 2.0, 0.1, format!(" {long} ")),
                (0.1, 0.1, 0.1, 0.1, "\n".into()),
            ],
            Some(format!("  Say\u{7}  {}  ", "n".repeat(MAX_NOTE_CHARS))),
            None,
        );
        assert_eq!(made.lines.len(), 1);
        let notes = made.notes.unwrap();
        assert!(notes.starts_with("Say  n") && notes.chars().count() <= MAX_NOTE_CHARS);
        assert_eq!(
            slide("d".repeat(32), 2, 1, vec![], Some(" \n ".into()), None).notes,
            None
        );
        assert_eq!((made.lines[0].0, made.lines[0].2), (0.0, 1.0));
        assert!(made.lines[0].4.len() < long.len());
    }

    #[tokio::test]
    async fn a_whole_file_opens_with_its_page_count() {
        let stream = page_line(2048, 1152) + &page_line(2048, 1152) + &end_line(7);
        let (slides, ended) = read(stream, counting(usize::MAX)).await;
        assert_eq!(slides.len(), 2);
        assert_eq!(ended.unwrap(), Ending::End(7));
        let opened = outcome(slides, Ok(Ending::End(7))).unwrap();
        assert!(matches!(
            opened,
            Outcome::Opened {
                total: 7,
                stopped: None,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn a_renderer_that_breaks_off_keeps_what_came() {
        let cut = page_line(2048, 1152) + r#"{"kind":"page","w":2"#;
        let (slides, ended) = read(cut, counting(usize::MAX)).await;
        assert_eq!(slides.len(), 1);
        let opened = outcome(slides, ended).unwrap();
        assert!(matches!(
            &opened,
            Outcome::Opened {
                total: 1,
                stopped: Some(_),
                ..
            }
        ));

        let (none, ended) = read(String::new(), counting(usize::MAX)).await;
        assert_eq!(outcome(none, ended).unwrap(), Outcome::Unreadable);
    }

    fn built_line(from: usize) -> String {
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        png.extend(200u32.to_be_bytes());
        png.extend(100u32.to_be_bytes());
        let mut page: Emitted = serde_json::from_str(page_line(2048, 1152).trim()).unwrap();
        if let Emitted::Page { build, .. } = &mut page {
            *build = Some(layers::PageBuild {
                steps: 1,
                base: b64(&sized(2048, 1152)),
                layers: vec![layers::PageLayer {
                    png: b64(&png),
                    at: [0.1, 0.1, 0.5, 0.2],
                    from,
                    until: None,
                    enter: None,
                    leave: None,
                }],
            });
        }
        serde_json::to_string(&page).unwrap() + "\n"
    }

    #[tokio::test]
    async fn a_slide_s_builds_are_kept_with_it() {
        let (slides, ended) = read(built_line(1) + &end_line(1), counting(usize::MAX)).await;
        assert!(matches!(ended, Ok(Ending::End(1))));
        let build = slides[0].build.as_ref().expect("a build");
        assert_eq!(slides[0].image.id, format!("{:032x}", 0));
        assert_eq!(
            build.base,
            SlideImage {
                id: format!("{:032x}", 1),
                w: 2048,
                h: 1152
            }
        );
        assert_eq!(
            build.layers[0].image,
            SlideImage {
                id: format!("{:032x}", 2),
                w: 200,
                h: 100
            }
        );
        assert_eq!(
            (build.steps, build.layers[0].from, build.layers[0].at),
            (1, 1, [0.1, 0.1, 0.5, 0.2])
        );

        let (slides, ended) = read(built_line(5) + &end_line(1), counting(usize::MAX)).await;
        assert!(slides.is_empty() && matches!(ended, Err(Stop::Broken(_))));
    }

    #[tokio::test]
    async fn a_build_that_cannot_be_kept_leaves_its_slide() {
        let (slides, ended) = read(built_line(1) + &end_line(1), counting(1)).await;
        assert!(matches!(ended, Ok(Ending::End(1))), "{ended:?}");
        assert_eq!(slides.len(), 1);
        assert_eq!(slides[0].build, None);
    }

    #[tokio::test]
    async fn a_renderer_that_lies_is_stopped() {
        let wrong_size = page_line(2048, 1152).replace(r#""h":1152"#, r#""h":1000"#);
        let (slides, ended) = read(wrong_size + &end_line(1), counting(usize::MAX)).await;
        assert!(slides.is_empty() && matches!(ended, Err(Stop::Broken(_))));

        let png = serde_json::to_string(&Emitted::Page {
            w: 2048,
            h: 1152,
            full: b64(PNG),
            small: b64(PNG),
            lines: vec![],
            notes: None,
            build: None,
        })
        .unwrap()
            + "\n";
        let (_, ended) = read(png, counting(usize::MAX)).await;
        assert!(matches!(ended, Err(Stop::Broken(_))));

        let too_many = page_line(2048, 1152).repeat(MAX_SLIDES + 1) + &end_line(MAX_SLIDES + 1);
        let (slides, ended) = read(too_many, counting(usize::MAX)).await;
        assert_eq!(slides.len(), MAX_SLIDES);
        assert!(matches!(ended, Err(Stop::Broken(_))));
    }

    #[tokio::test]
    async fn a_store_that_fills_up_says_why_and_keeps_what_fit() {
        let stream = page_line(2048, 1152).repeat(3) + &end_line(3);
        let (slides, ended) = read(stream.clone(), counting(2)).await;
        assert_eq!(slides.len(), 2);
        match outcome(slides, ended).unwrap() {
            Outcome::Opened { stopped, .. } => {
                assert_eq!(
                    stopped.as_deref(),
                    Some("This private workspace is holding as many images as it can.")
                )
            }
            other => panic!("{other:?}"),
        }
        let (none, ended) = read(stream, counting(0)).await;
        match outcome(none, ended) {
            Err(WisError::InvalidInput { message }) => {
                assert!(message.contains("private workspace"))
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn locked_slow_and_greedy_files_say_so() {
        assert_eq!(
            outcome(vec![], Ok(Ending::Locked)).unwrap(),
            Outcome::Locked
        );
        assert!(outcome(vec![], Err(Stop::Slow)).is_err());
        assert!(outcome(vec![], Err(Stop::Memory)).is_err());
        let kept = vec![slide("c".repeat(32), 2, 1, vec![], None, None)];
        assert!(matches!(
            outcome(kept, Err(Stop::Slow)).unwrap(),
            Outcome::Opened {
                total: 1,
                stopped: Some(_),
                ..
            }
        ));
        let huge = vec![slide("c".repeat(32), 2, 1, vec![], None, None)];
        assert!(matches!(
            outcome(huge, Ok(Ending::End(usize::MAX))).unwrap(),
            Outcome::Opened {
                total: MAX_TOTAL,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn files_that_are_not_pdfs_or_too_large_never_reach_a_renderer() {
        let tab = CanvasTab {
            workspace: wis_core::WorkspaceId::new(),
            private: true,
        };
        let open = |bytes| open(tab, "tab-deck-test", DeckKind::Pdf, bytes);
        assert_eq!(
            open(b"not a pdf".to_vec()).await.unwrap(),
            Outcome::Unreadable
        );
        assert!(open(vec![0; MAX_BYTES + 1]).await.is_err());
    }

    #[test]
    fn opened_decks_reach_the_page_tagged() {
        let opened = Outcome::Opened {
            slides: vec![slide(
                "b".repeat(32),
                2,
                1,
                vec![(0.5, 0.5, 0.1, 0.1, "Hi".into())],
                Some("Say hi".into()),
                None,
            )],
            total: 3,
            stopped: None,
        };
        assert_eq!(
            serde_json::to_value(opened).unwrap(),
            json!({
                "status": "opened",
                "slides": [{ "image": { "id": "b".repeat(32), "w": 2, "h": 1 }, "lines": [[0.5, 0.5, 0.1, 0.1, "Hi"]], "notes": "Say hi" }],
                "total": 3
            })
        );
        assert_eq!(
            serde_json::to_value(Outcome::Locked).unwrap(),
            json!({ "status": "locked" })
        );
    }
}
