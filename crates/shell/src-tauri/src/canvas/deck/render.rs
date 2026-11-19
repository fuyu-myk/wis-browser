//! The deck renderer: this binary started with `--wis-render-pages` reads a
//! PDF from stdin, confines itself as the document reader does
//! (`document_text.rs`), then writes one JSON line per page: its picture in
//! two sizes and its lines of text, placed as fractions of the page.

use serde::{Deserialize, Serialize};

use super::{Line, MAX_BYTES, TIME_LIMIT};

pub(super) const CHILD_FLAG: &str = "--wis-render-pages";
#[cfg(any(target_os = "macos", test))]
const FULL_SIDE: f64 = super::FULL_SIDE as f64;
#[cfg(any(target_os = "macos", test))]
const SMALL_SIDE: f64 = super::SMALL_SIDE as f64;
pub(super) const MAX_LINES: usize = 100;
const MAX_LINE_CHARS: usize = 240;
const MIN_SLIDE_CHARS: usize = 2000;
pub(super) const MAX_SLIDE_CHARS: usize = 6000;
/// 120 slides of 2000 characters each.
pub(super) const MAX_DECK_TEXT: usize = 240_000;

/// Characters each slide keeps in a file of `slides`.
pub(super) fn slide_chars(slides: usize) -> usize {
    (MAX_DECK_TEXT / slides.clamp(1, super::MAX_SLIDES)).clamp(MIN_SLIDE_CHARS, MAX_SLIDE_CHARS)
}

/// What the renderer writes, one per line.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum Emitted {
    Page {
        w: u32,
        h: u32,
        full: String,
        small: String,
        lines: Vec<Line>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notes: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        build: Option<super::layers::PageBuild>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transition: Option<super::layers::Transition>,
    },
    End {
        total: usize,
    },
    Locked,
    Unreadable,
}

/// A rectangle in page space: origin at the bottom left, y up.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Pixels for a `w` by `h` page whose longer side becomes `side`.
#[cfg(any(target_os = "macos", test))]
pub(super) fn pixels(w: f64, h: f64, side: f64) -> (u32, u32) {
    let k = side / w.max(h);
    let px = |v: f64| (v * k).round().clamp(1.0, side) as u32;
    (px(w), px(h))
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Where `rect` sits on the page as shown, turned by `rotation` degrees
/// clockwise: left, top, width and height as fractions, y down.
#[cfg(any(target_os = "macos", test))]
pub(super) fn place(rect: Rect, page: Rect, rotation: i64) -> [f64; 4] {
    let u = (rect.x - page.x) / page.w;
    let v = 1.0 - (rect.y + rect.h - page.y) / page.h;
    let (uw, vh) = (rect.w / page.w, rect.h / page.h);
    let shown = match rotation.rem_euclid(360) {
        90 => [1.0 - v - vh, u, vh, uw],
        180 => [1.0 - u - uw, 1.0 - v - vh, uw, vh],
        270 => [v, 1.0 - u - uw, vh, uw],
        _ => [u, v, uw, vh],
    };
    shown.map(round3)
}

fn tidy(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The page's lines worth keeping: tidied, in order, within the caps and
/// `chars` characters in all.
pub(super) fn keep_lines(
    raw: impl IntoIterator<Item = ([f64; 4], String)>,
    chars: usize,
) -> Vec<Line> {
    let inside = |v: f64| {
        if v.is_finite() {
            round3(v.clamp(0.0, 1.0))
        } else {
            0.0
        }
    };
    let mut kept = Vec::new();
    let mut used = 0;
    for ([x, y, w, h], text) in raw {
        let room = MAX_LINE_CHARS.min(chars.min(MAX_SLIDE_CHARS).saturating_sub(used));
        if kept.len() == MAX_LINES || room == 0 {
            break;
        }

        let text: String = tidy(&text).chars().take(room).collect();
        if text.is_empty() {
            continue;
        }

        used += text.chars().count();
        kept.push((inside(x), inside(y), inside(w), inside(h), text));
    }

    kept
}

/// Runs this process as the deck renderer when it was started as one, and
/// never returns then.
pub fn serve_child() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(CHILD_FLAG)) {
        return;
    }
    std::process::exit(child());
}

fn child() -> i32 {
    use std::io::{Read, Write};

    use crate::canvas::document_text::{close_inherited, confine, limit_cpu};

    close_inherited();
    limit_cpu(TIME_LIMIT.as_secs() + 10);
    let mut bytes = Vec::new();
    let read = std::io::stdin()
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > MAX_BYTES {
        return 2;
    }
    if !confine() {
        return 3;
    }

    let mut out = std::io::stdout().lock();
    let mut failed = false;
    native::render(&bytes, &mut |emitted| {
        let sent = serde_json::to_writer(&mut out, &emitted).is_ok()
            && out.write_all(b"\n").is_ok()
            && out.flush().is_ok();
        failed |= !sent;
        sent
    });
    i32::from(failed)
}

#[cfg(target_os = "macos")]
mod native {
    use std::ffi::c_void;

    use base64::Engine;
    use objc2::encode::{Encode, Encoding};
    use objc2::rc::autoreleasepool;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    use super::{
        keep_lines, pixels, place, slide_chars, Emitted, Rect, FULL_SIDE, MAX_LINES, SMALL_SIDE,
    };
    use crate::canvas::deck::{Line, MAX_SLIDES};
    use crate::canvas::document_text::string;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct CGPoint {
        pub x: f64,
        pub y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct CGSize {
        pub width: f64,
        pub height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct CGRect {
        pub origin: CGPoint,
        pub size: CGSize,
    }

    #[repr(transparent)]
    #[derive(Clone, Copy)]
    pub struct CGContextRef(*mut c_void);

    #[repr(transparent)]
    #[derive(Clone, Copy)]
    pub struct CGImageRef(*mut c_void);

    // SAFETY: each matches CoreGraphics' own layout and Objective-C encoding.
    unsafe impl Encode for CGPoint {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }
    unsafe impl Encode for CGSize {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }
    unsafe impl Encode for CGRect {
        const ENCODING: Encoding =
            Encoding::Struct("CGRect", &[CGPoint::ENCODING, CGSize::ENCODING]);
    }
    unsafe impl Encode for CGContextRef {
        const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGContext", &[]));
    }
    unsafe impl Encode for CGImageRef {
        const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
    }

    impl From<CGRect> for Rect {
        fn from(r: CGRect) -> Self {
            Rect {
                x: r.origin.x,
                y: r.origin.y,
                w: r.size.width,
                h: r.size.height,
            }
        }
    }

    #[link(name = "PDFKit", kind = "framework")]
    extern "C" {}

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        static kCGColorSpaceSRGB: *const c_void;
        fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
        fn CGColorSpaceRelease(space: *mut c_void);
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *mut c_void,
            bitmap_info: u32,
        ) -> CGContextRef;
        fn CGBitmapContextCreateImage(context: CGContextRef) -> CGImageRef;
        fn CGContextRelease(context: CGContextRef);
        fn CGImageRelease(image: CGImageRef);
        fn CGContextSetRGBFillColor(context: CGContextRef, r: f64, g: f64, b: f64, a: f64);
        fn CGContextFillRect(context: CGContextRef, rect: CGRect);
        fn CGContextScaleCTM(context: CGContextRef, sx: f64, sy: f64);
        fn CGContextSetInterpolationQuality(context: CGContextRef, quality: i32);
        fn CGContextDrawImage(context: CGContextRef, rect: CGRect, image: CGImageRef);
    }

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {
        static NSImageCompressionFactor: *const AnyObject;
    }

    /// `kPDFDisplayBoxCropBox`: the part of a page a viewer shows.
    const CROP_BOX: isize = 1;
    /// `NSBitmapImageFileTypeJPEG`.
    const JPEG: usize = 3;
    /// `kCGImageAlphaNoneSkipLast`: opaque RGB.
    const OPAQUE: u32 = 5;
    /// `kCGInterpolationHigh`.
    const SMOOTH: i32 = 3;

    fn whole(pw: u32, ph: u32) -> CGRect {
        CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: f64::from(pw),
                height: f64::from(ph),
            },
        }
    }

    /// Emits each page, then the end; stops once `emit` says the reader is gone.
    pub fn render(bytes: &[u8], emit: &mut dyn FnMut(Emitted) -> bool) {
        // SAFETY: every send matches its method (see tests); objects made
        // here are released here or autoreleased by the pools, and the data
        // that borrows `bytes` goes with the outer pool, before they do.
        autoreleasepool(|_| unsafe {
            let data: *mut AnyObject = msg_send![
                class!(NSData),
                dataWithBytesNoCopy: bytes.as_ptr() as *mut c_void,
                length: bytes.len(),
                freeWhenDone: false
            ];
            let doc: *mut AnyObject = if data.is_null() {
                std::ptr::null_mut()
            } else {
                let doc: *mut AnyObject = msg_send![class!(PDFDocument), alloc];
                msg_send![doc, initWithData: data]
            };
            if doc.is_null() {
                emit(Emitted::Unreadable);
                return;
            }

            let locked: bool = msg_send![doc, isLocked];
            if locked {
                emit(Emitted::Locked);
            } else {
                let total: usize = msg_send![doc, pageCount];
                let mut skipped = 0;
                for at in 0..total.min(MAX_SLIDES) {
                    let Some(page) = autoreleasepool(|_| slide(doc, at, slide_chars(total))) else {
                        skipped += 1;
                        continue;
                    };
                    if !emit(page) {
                        break;
                    }
                }
                emit(Emitted::End {
                    total: total - skipped,
                });
            }
            let _: () = msg_send![doc, release];
        });
    }

    /// # Safety
    /// `doc` is a live, unlocked `PDFDocument`.
    unsafe fn slide(doc: *mut AnyObject, at: usize, chars: usize) -> Option<Emitted> {
        let page: *mut AnyObject = msg_send![doc, pageAtIndex: at];
        if page.is_null() {
            return None;
        }

        let bounds: CGRect = msg_send![page, boundsForBox: CROP_BOX];
        let (w, h) = (bounds.size.width, bounds.size.height);
        if !(w >= 1.0 && h >= 1.0) {
            return None;
        }

        let rotation: isize = msg_send![page, rotation];
        let (w, h) = if rotation.rem_euclid(180) == 90 {
            (h, w)
        } else {
            (w, h)
        };

        let picture = drawn(page, w, h)?;
        let preview = shrunk(picture, w, h);
        let full = jpeg(picture, 0.82);
        let small = preview.and_then(|p| jpeg(p, 0.7));
        CGImageRelease(picture);

        if let Some(preview) = preview {
            CGImageRelease(preview);
        }
        let (Some(full), Some(small)) = (full, small) else {
            return None;
        };
        let (pw, ph) = pixels(w, h, FULL_SIDE);
        let encode = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);

        Some(Emitted::Page {
            w: pw,
            h: ph,
            full: encode(&full),
            small: encode(&small),
            lines: lines(page, bounds, rotation as i64, chars),
            notes: None,
            build: None,
            transition: None,
        })
    }

    /// An opaque sRGB bitmap context, which the caller releases.
    ///
    /// # Safety
    /// Only CoreGraphics calls with checked results.
    unsafe fn context(pw: u32, ph: u32) -> Option<CGContextRef> {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        if space.is_null() {
            return None;
        }
        let ctx = CGBitmapContextCreate(
            std::ptr::null_mut(),
            pw as usize,
            ph as usize,
            8,
            0,
            space,
            OPAQUE,
        );
        CGColorSpaceRelease(space);
        (!ctx.0.is_null()).then_some(ctx)
    }

    /// The page drawn on white, its longer side `FULL_SIDE` pixels; the caller
    /// releases it.
    ///
    /// # Safety
    /// `page` is a live `PDFPage` and `w` by `h` its size as shown.
    unsafe fn drawn(page: *mut AnyObject, w: f64, h: f64) -> Option<CGImageRef> {
        let (pw, ph) = pixels(w, h, FULL_SIDE);
        let ctx = context(pw, ph)?;
        CGContextSetRGBFillColor(ctx, 1.0, 1.0, 1.0, 1.0);
        CGContextFillRect(ctx, whole(pw, ph));
        CGContextScaleCTM(ctx, f64::from(pw) / w, f64::from(ph) / h);
        let _: () = msg_send![page, drawWithBox: CROP_BOX, toContext: ctx];
        let image = CGBitmapContextCreateImage(ctx);
        CGContextRelease(ctx);
        (!image.0.is_null()).then_some(image)
    }

    /// `image` scaled to `SMALL_SIDE` on its longer side; the caller releases it.
    ///
    /// # Safety
    /// `image` is a live `CGImage`.
    unsafe fn shrunk(image: CGImageRef, w: f64, h: f64) -> Option<CGImageRef> {
        let (pw, ph) = pixels(w, h, SMALL_SIDE);
        let ctx = context(pw, ph)?;
        CGContextSetInterpolationQuality(ctx, SMOOTH);
        CGContextDrawImage(ctx, whole(pw, ph), image);
        let small = CGBitmapContextCreateImage(ctx);
        CGContextRelease(ctx);
        (!small.0.is_null()).then_some(small)
    }

    /// `image` as a JPEG.
    ///
    /// # Safety
    /// `image` is a live `CGImage`; call inside an autorelease pool.
    unsafe fn jpeg(image: CGImageRef, quality: f64) -> Option<Vec<u8>> {
        let rep: *mut AnyObject = msg_send![class!(NSBitmapImageRep), alloc];
        let rep: *mut AnyObject = msg_send![rep, initWithCGImage: image];
        if rep.is_null() {
            return None;
        }
        let factor: *mut AnyObject = msg_send![class!(NSNumber), numberWithDouble: quality];
        let properties: *mut AnyObject = msg_send![
            class!(NSDictionary),
            dictionaryWithObject: factor,
            forKey: NSImageCompressionFactor
        ];
        let data: *mut AnyObject =
            msg_send![rep, representationUsingType: JPEG, properties: properties];
        let bytes = copied(data);
        let _: () = msg_send![rep, release];
        bytes
    }

    /// # Safety
    /// `data` is nil or a live `NSData`.
    unsafe fn copied(data: *mut AnyObject) -> Option<Vec<u8>> {
        if data.is_null() {
            return None;
        }
        let length: usize = msg_send![data, length];
        if length == 0 {
            return None;
        }
        let mut bytes = vec![0u8; length];
        let _: () = msg_send![data, getBytes: bytes.as_mut_ptr() as *mut c_void, length: length];
        Some(bytes)
    }

    /// # Safety
    /// `page` is a live `PDFPage` and `bounds` its crop box.
    unsafe fn lines(
        page: *mut AnyObject,
        bounds: CGRect,
        rotation: i64,
        chars: usize,
    ) -> Vec<Line> {
        let selection: *mut AnyObject = msg_send![page, selectionForRect: bounds];
        if selection.is_null() {
            return Vec::new();
        }

        let split: *mut AnyObject = msg_send![selection, selectionsByLine];
        if split.is_null() {
            return Vec::new();
        }

        let count: usize = msg_send![split, count];
        let shown = Rect::from(bounds);
        keep_lines(
            (0..count).take(MAX_LINES * 4).map(|i| {
                let line: *mut AnyObject = msg_send![split, objectAtIndex: i];
                let at: CGRect = msg_send![line, boundsForPage: page];
                (
                    place(Rect::from(at), shown, rotation),
                    string(msg_send![line, string]),
                )
            }),
            chars,
        )
    }

    #[cfg(test)]
    mod tests {
        use std::ffi::c_void;

        use objc2::runtime::{AnyObject, Bool};
        use objc2::{class, sel};

        use super::{CGContextRef, CGImageRef, CGRect};

        type Obj = *mut AnyObject;

        #[test]
        fn every_send_matches_its_method() {
            class!(NSData)
                .metaclass()
                .verify_sel::<(*mut c_void, usize, Bool), Obj>(sel!(
                    dataWithBytesNoCopy:length:freeWhenDone:
                ))
                .unwrap();
            let pdf = class!(PDFDocument);
            pdf.verify_sel::<(Obj,), Obj>(sel!(initWithData:)).unwrap();
            pdf.verify_sel::<(), Bool>(sel!(isLocked)).unwrap();
            pdf.verify_sel::<(), usize>(sel!(pageCount)).unwrap();
            pdf.verify_sel::<(usize,), Obj>(sel!(pageAtIndex:)).unwrap();
            let page = class!(PDFPage);
            page.verify_sel::<(isize,), CGRect>(sel!(boundsForBox:))
                .unwrap();
            page.verify_sel::<(), isize>(sel!(rotation)).unwrap();
            page.verify_sel::<(isize, CGContextRef), ()>(sel!(drawWithBox:toContext:))
                .unwrap();
            page.verify_sel::<(CGRect,), Obj>(sel!(selectionForRect:))
                .unwrap();
            let selection = class!(PDFSelection);
            selection
                .verify_sel::<(), Obj>(sel!(selectionsByLine))
                .unwrap();
            selection
                .verify_sel::<(Obj,), CGRect>(sel!(boundsForPage:))
                .unwrap();
            selection.verify_sel::<(), Obj>(sel!(string)).unwrap();
            let array = class!(NSArray);
            array.verify_sel::<(), usize>(sel!(count)).unwrap();
            array
                .verify_sel::<(usize,), Obj>(sel!(objectAtIndex:))
                .unwrap();
            let rep = class!(NSBitmapImageRep);
            rep.verify_sel::<(CGImageRef,), Obj>(sel!(initWithCGImage:))
                .unwrap();
            rep.verify_sel::<(usize, Obj), Obj>(sel!(representationUsingType:properties:))
                .unwrap();
            class!(NSNumber)
                .metaclass()
                .verify_sel::<(f64,), Obj>(sel!(numberWithDouble:))
                .unwrap();
            class!(NSDictionary)
                .metaclass()
                .verify_sel::<(Obj, Obj), Obj>(sel!(dictionaryWithObject:forKey:))
                .unwrap();
            let data = class!(NSData);
            data.verify_sel::<(), usize>(sel!(length)).unwrap();
            data.verify_sel::<(*mut c_void, usize), ()>(sel!(getBytes:length:))
                .unwrap();
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod native {
    use super::Emitted;

    pub fn render(_bytes: &[u8], emit: &mut dyn FnMut(Emitted) -> bool) {
        emit(Emitted::Unreadable);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LETTER: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 612.0,
        h: 792.0,
    };

    #[test]
    fn the_longer_side_becomes_the_given_side() {
        assert_eq!(pixels(960.0, 540.0, 2048.0), (2048, 1152));
        assert_eq!(pixels(612.0, 792.0, 400.0), (309, 400));
        assert_eq!(pixels(0.4, 900.0, 400.0), (1, 400));
    }

    #[test]
    fn a_box_is_placed_from_the_top_left() {
        let line = Rect {
            x: 61.2,
            y: 712.8,
            w: 306.0,
            h: 39.6,
        };
        assert_eq!(place(line, LETTER, 0), [0.1, 0.05, 0.5, 0.05]);
    }

    #[test]
    fn an_offset_crop_box_is_measured_from_its_own_corner() {
        let crop = Rect {
            x: 100.0,
            y: 50.0,
            w: 400.0,
            h: 200.0,
        };
        let line = Rect {
            x: 140.0,
            y: 210.0,
            w: 200.0,
            h: 20.0,
        };
        assert_eq!(place(line, crop, 0), [0.1, 0.1, 0.5, 0.1]);
    }

    #[test]
    fn turned_pages_turn_their_boxes() {
        let line = Rect {
            x: 61.2,
            y: 712.8,
            w: 306.0,
            h: 39.6,
        };
        assert_eq!(place(line, LETTER, 90), [0.9, 0.1, 0.05, 0.5]);
        assert_eq!(place(line, LETTER, 180), [0.4, 0.9, 0.5, 0.05]);
        assert_eq!(place(line, LETTER, 270), [0.05, 0.4, 0.05, 0.5]);
        assert_eq!(place(line, LETTER, -90), place(line, LETTER, 270));
    }

    #[test]
    fn lines_are_tidied_and_capped() {
        let at = [0.1, 0.2, 0.3, 0.04];
        let kept = keep_lines(
            [
                (at, "  Hello\u{0}   world\n".to_string()),
                (at, "   ".to_string()),
                (at, "x".repeat(MAX_LINE_CHARS + 50)),
            ],
            MAX_SLIDE_CHARS,
        );
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0], (0.1, 0.2, 0.3, 0.04, "Hello world".to_string()));
        assert_eq!(kept[1].4.chars().count(), MAX_LINE_CHARS);

        let many = keep_lines(
            (0..MAX_LINES + 10).map(|i| (at, format!("line {i}"))),
            MAX_SLIDE_CHARS,
        );
        assert_eq!(many.len(), MAX_LINES);

        let long = "y".repeat(MAX_LINE_CHARS);
        let lines = || (0..MAX_SLIDE_CHARS / MAX_LINE_CHARS + 5).map(|_| (at, long.clone()));
        let full = keep_lines(lines(), MAX_SLIDE_CHARS);
        let chars: usize = full.iter().map(|l| l.4.chars().count()).sum();
        assert!(chars <= MAX_SLIDE_CHARS);
        assert_eq!(full.len(), MAX_SLIDE_CHARS.div_ceil(MAX_LINE_CHARS));
        let shared = keep_lines(lines(), 2000);
        let chars: usize = shared.iter().map(|l| l.4.chars().count()).sum();
        assert_eq!(chars, 2000);
        assert_eq!(keep_lines(lines(), 100_000).len(), full.len());
    }

    #[test]
    fn each_slide_keeps_an_even_share_of_the_deck_s_text() {
        assert_eq!(slide_chars(0), MAX_SLIDE_CHARS);
        assert_eq!(slide_chars(1), MAX_SLIDE_CHARS);
        assert_eq!(slide_chars(40), MAX_SLIDE_CHARS);
        assert_eq!(slide_chars(60), 4000);
        assert_eq!(slide_chars(120), 2000);
        assert_eq!(slide_chars(5000), 2000);
        assert!(slide_chars(120) * 120 <= MAX_DECK_TEXT);
    }

    #[test]
    fn positions_keep_three_decimals_inside_the_page() {
        let kept = keep_lines(
            [([0.123_456, -0.2, 1.4, 0.05], "a".to_string())],
            MAX_SLIDE_CHARS,
        );
        assert_eq!(kept[0], (0.123, 0.0, 1.0, 0.05, "a".to_string()));
        let odd = keep_lines(
            [([f64::NAN, f64::INFINITY, 0.5, 0.5], "b".to_string())],
            MAX_SLIDE_CHARS,
        );
        assert_eq!(odd[0], (0.0, 0.0, 0.5, 0.5, "b".to_string()));
    }

    #[test]
    fn emitted_lines_round_trip_through_json() {
        let page = Emitted::Page {
            w: 2,
            h: 1,
            full: "Zg==".into(),
            small: "Zg==".into(),
            lines: vec![(0.5, 0.25, 0.1, 0.05, "Hi".into())],
            notes: None,
            build: None,
            transition: None,
        };
        let text = serde_json::to_string(&page).unwrap();
        assert_eq!(
            text,
            r#"{"kind":"page","w":2,"h":1,"full":"Zg==","small":"Zg==","lines":[[0.5,0.25,0.1,0.05,"Hi"]]}"#
        );
        assert_eq!(serde_json::from_str::<Emitted>(&text).unwrap(), page);
        assert_eq!(
            serde_json::to_string(&Emitted::End { total: 3 }).unwrap(),
            r#"{"kind":"end","total":3}"#
        );
    }
}
