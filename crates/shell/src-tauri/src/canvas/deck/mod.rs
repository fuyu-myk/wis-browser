//! Decks: a PDF, PowerPoint or Word file opened as pages on a canvas. A confined child of this binary
//! draws each page and finds its lines of text (`render.rs`); the pictures go
//! to the canvas image store and the page gets back their ids and the text.

#[cfg(target_os = "macos")]
mod builds;
#[cfg(target_os = "macos")]
mod confine;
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
#[cfg(target_os = "macos")]
mod transitions;
#[cfg(target_os = "macos")]
mod word;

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
const MEMORY_CHECK: Duration = Duration::from_millis(250);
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
    Ppt,
    Docx,
    Doc,
}

impl DeckKind {
    fn child_flag(self) -> &'static str {
        match self {
            Self::Pdf => render::CHILD_FLAG,
            Self::Pptx | Self::Ppt => slides::CHILD_FLAG,
            Self::Docx | Self::Doc => slides::DOCUMENT_FLAG,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition: Option<layers::Transition>,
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
        DeckKind::Pptx | DeckKind::Ppt | DeckKind::Docx | DeckKind::Doc => {
            bytes.starts_with(b"PK\x03\x04")
                || bytes.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1")
        }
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
        return Err(refused(
            "Opening PDF, PowerPoint and Word files needs macOS for now.",
        ));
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

/// The Quick Look renderer's own tmp folder, removed with everything in it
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
        DeckKind::Pptx | DeckKind::Ppt | DeckKind::Docx | DeckKind::Doc => {
            match tokio::task::spawn_blocking(Work::create).await {
                Ok(Ok(work)) => Some(work),
                Ok(Err(err)) => {
                    log::warn!("making a deck's working folder: {err}");
                    return Ok(Outcome::Unreadable);
                }
                Err(err) => {
                    log::warn!("making a deck's working folder: {err}");
                    return Ok(Outcome::Unreadable);
                }
            }
        }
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
        () = over_memory(child.id(), MAX_FOOTPRINT, MEMORY_CHECK) => Err(Stop::Memory),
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
                return Err(refused("Wis could not keep that file's pages."));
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
    let mut text_left = render::MAX_DECK_TEXT;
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
        let (w, h, full, small, lines, notes, build, transition) = match emitted {
            Emitted::Page {
                w,
                h,
                full,
                small,
                lines,
                notes,
                build,
                transition,
            } => (w, h, full, small, lines, notes, build, transition),
            Emitted::End { total } => return Ok(Ending::End(total)),
            Emitted::Locked => return Ok(Ending::Locked),
            Emitted::Unreadable => return Ok(Ending::Unreadable),
        };
        if slides.len() == MAX_SLIDES {
            return Err(Stop::Broken("it sent more pages than a deck keeps"));
        }
        if transition.is_some_and(|t| !t.fits()) {
            return Err(Stop::Broken("it sent a transition out of bounds"));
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
        let mut made = Slide {
            transition,
            ..slide(id, w, h, lines, notes, build)
        };
        made.lines = within(std::mem::take(&mut made.lines), &mut text_left);
        slides.push(made);
    }
}

/// Resolves once a child's memory passes `limit` bytes, read `every` so often.
pub(crate) async fn over_memory(pid: Option<u32>, limit: u64, every: Duration) {
    let Some(pid) = pid else {
        return std::future::pending().await;
    };
    let mut tick = tokio::time::interval(every);
    loop {
        tick.tick().await;
        if footprint(pid).is_some_and(|bytes| bytes > limit) {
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

/// `lines` while their text fits in what is `left` of the deck's, which
/// they use up; the first that does not fit ends them and the deck's text.
fn within(lines: Vec<Line>, left: &mut usize) -> Vec<Line> {
    let mut kept = Vec::with_capacity(lines.len());
    for line in lines {
        let chars = line.4.chars().count();
        if chars > *left {
            *left = 0;
            break;
        }
        *left -= chars;
        kept.push(line);
    }
    kept
}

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
        lines: render::keep_lines(placed, render::MAX_SLIDE_CHARS),
        notes: notes.and_then(kept_notes),
        build,
        transition: None,
    }
}

#[cfg(test)]
mod tests;
