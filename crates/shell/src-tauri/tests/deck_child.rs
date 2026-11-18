//! The browser binary started as the deck renderer (`canvas/deck/render.rs`).
#![cfg(target_os = "macos")]

use std::io::Write;
use std::process::{Command, Stdio};

use base64::Engine;
use serde_json::Value;

struct Page<'a> {
    text: &'a str,
    rotate: u32,
    crop: Option<[u32; 4]>,
}

const fn page(text: &str) -> Page<'_> {
    Page {
        text,
        rotate: 0,
        crop: None,
    }
}

/// Letter pages, each with a line of Helvetica near the top left and a black
/// square in the top left corner of what is shown.
fn pdf(pages: &[Page]) -> Vec<u8> {
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", 4 + i * 2))
        .collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    for (i, page) in pages.iter().enumerate() {
        let crop = page.crop.map_or(String::new(), |[a, b, c, d]| {
            format!(" /CropBox [{a} {b} {c} {d}]")
        });
        let [left, _, _, top] = page.crop.unwrap_or([0, 0, 612, 792]);
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792]{crop} /Rotate {} \
             /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            page.rotate,
            5 + i * 2
        ));

        let stream = format!(
            "0 g {left} {} 60 60 re f BT /F1 12 Tf {} {} Td ({}) Tj ET",
            top - 60,
            left + 72,
            top - 100,
            page.text
        );
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ));
    }

    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }

    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").as_bytes());
    }

    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn render(input: &[u8]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_wis-browser"))
        .arg("--wis-render-pages")
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the renderer");
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "renderer failed: {:?}", out.status);
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect()
}

fn jpeg(page: &Value, field: &str) -> Vec<u8> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(page[field].as_str().unwrap())
        .unwrap();
    assert_eq!(&bytes[..3], &[0xFF, 0xD8, 0xFF], "{field} is a JPEG");
    bytes
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

/// How light the decoded picture is at `fx`, `fy` (fractions from the top
/// left): 0 is black, 1 white.
fn lightness(jpeg: &[u8], fx: f64, fy: f64) -> f64 {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    // SAFETY: AppKit decoding a JPEG and reading one pixel back; every
    // object is checked before use.
    unsafe {
        let data: *mut AnyObject = msg_send![
            class!(NSData),
            dataWithBytes: jpeg.as_ptr() as *const std::ffi::c_void,
            length: jpeg.len()
        ];
        let rep: *mut AnyObject = msg_send![class!(NSBitmapImageRep), imageRepWithData: data];
        assert!(!rep.is_null(), "the JPEG decodes");

        let w: isize = msg_send![rep, pixelsWide];
        let h: isize = msg_send![rep, pixelsHigh];
        let (x, y) = ((w as f64 * fx) as isize, (h as f64 * fy) as isize);
        let color: *mut AnyObject = msg_send![rep, colorAtX: x, y: y];
        let gray_space: *mut AnyObject = msg_send![class!(NSColorSpace), genericGrayColorSpace];
        let gray: *mut AnyObject = msg_send![color, colorUsingColorSpace: gray_space];
        assert!(!gray.is_null(), "the pixel reads as grey");

        msg_send![gray, whiteComponent]
    }
}

/// The black square sits in the corner given, and the middle is white, in
/// both sizes.
fn square_at(page: &Value, fx: f64, fy: f64) {
    for field in ["full", "small"] {
        let picture = jpeg(page, field);
        assert!(
            lightness(&picture, fx, fy) < 0.2,
            "{field} square at {fx},{fy}"
        );
        assert!(lightness(&picture, 0.5, 0.5) > 0.9, "{field} white middle");
    }
}

/// With `WIS_DECK_DUMP` set to a folder, the pictures land there to look at.
fn dump(name: &str, bytes: &[u8]) {
    if let Some(dir) = std::env::var_os("WIS_DECK_DUMP") {
        std::fs::write(std::path::Path::new(&dir).join(name), bytes).unwrap();
    }
}

fn near(value: &Value, want: f64, by: f64) -> bool {
    value.as_f64().is_some_and(|v| (v - want).abs() <= by)
}

#[test]
fn pages_come_out_as_pictures_with_their_lines() {
    let out = render(&pdf(&[page("First page"), page("Second page")]));
    assert_eq!(out.len(), 3);
    assert_eq!(out[2], serde_json::json!({ "kind": "end", "total": 2 }));

    let first = &out[0];
    assert_eq!(first["kind"], "page");
    assert_eq!(
        (first["w"].as_u64(), first["h"].as_u64()),
        (Some(1583), Some(2048))
    );
    let full = jpeg(first, "full");
    let small = jpeg(first, "small");
    assert!(small.len() < full.len());
    dump("upright.jpg", &full);
    square_at(first, 0.02, 0.02);

    let line = &first["lines"][0];
    assert_eq!(line[4], "First page");
    assert!(near(&line[0], 72.0 / 612.0, 0.02), "left {line}");
    assert!(near(&line[1], 92.0 / 792.0, 0.03), "top {line}");
    assert_eq!(out[1]["lines"][0][4], "Second page");
}

#[test]
fn turned_and_cropped_pages_are_drawn_as_shown() {
    let turned = Page {
        rotate: 90,
        ..page("Turned")
    };
    let cropped = Page {
        crop: Some([100, 100, 500, 700]),
        ..page("Cropped")
    };
    let out = render(&pdf(&[turned, cropped]));

    let turned = &out[0];
    assert_eq!(
        (turned["w"].as_u64(), turned["h"].as_u64()),
        (Some(2048), Some(1583))
    );
    dump("turned.jpg", &jpeg(turned, "full"));
    square_at(turned, 0.98, 0.02);
    let line = &turned["lines"][0];
    assert!(
        near(&line[0], 1.0 - 100.0 / 792.0, 0.05),
        "turned left {line}"
    );
    assert!(near(&line[1], 72.0 / 612.0, 0.02), "turned top {line}");

    let cropped = &out[1];
    assert_eq!(
        (cropped["w"].as_u64(), cropped["h"].as_u64()),
        (Some(1365), Some(2048))
    );
    dump("cropped.jpg", &jpeg(cropped, "full"));
    square_at(cropped, 0.02, 0.02);
    let line = &cropped["lines"][0];
    assert!(near(&line[0], 72.0 / 400.0, 0.02), "cropped left {line}");
    assert!(near(&line[1], 92.0 / 600.0, 0.03), "cropped top {line}");
}

#[test]
fn a_broken_pdf_is_unreadable() {
    assert_eq!(
        render(b"%PDF-1.4\nnot really a pdf"),
        vec![serde_json::json!({ "kind": "unreadable" })]
    );
}

#[test]
fn a_powerpoint_deck_comes_out_as_pictures_lines_and_notes() {
    let Some(deck) = std::env::var_os("WIS_SLIDES_LIVE") else {
        println!("slides: skipped (set WIS_SLIDES_LIVE to a .pptx to run)");
        return;
    };
    let work = std::env::temp_dir().join(format!("wis-slides-test-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_wis-browser"))
        .arg("--wis-render-slides")
        .arg(&work)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the renderer");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&std::fs::read(deck).unwrap())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    std::fs::remove_dir_all(&work).unwrap();
    assert!(out.status.success(), "renderer failed: {:?}", out.status);
    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let (end, pages) = lines.split_last().unwrap();
    assert_eq!(end["kind"], "end", "{end}");
    let total = end["total"].as_u64().unwrap();
    assert!(pages.len() <= 120 && total >= pages.len() as u64);
    for page in pages {
        let (w, h) = (page["w"].as_u64().unwrap(), page["h"].as_u64().unwrap());
        assert_eq!(w.max(h), 2048);
        assert!(lightness(&jpeg(page, "full"), 0.5, 0.5) >= 0.0);
        jpeg(page, "small");
    }
    let texts: usize = pages
        .iter()
        .map(|p| p["lines"].as_array().unwrap().len())
        .sum();
    let noted = pages.iter().filter(|p| p.get("notes").is_some()).count();
    println!(
        "slides: {} of {total} pages, {texts} lines, {noted} with notes",
        pages.len()
    );
    if let Some(want) = std::env::var_os("WIS_SLIDES_TEXT") {
        let lines: Vec<&str> = pages
            .iter()
            .flat_map(|p| p["lines"].as_array().unwrap())
            .filter_map(|line| line[4].as_str())
            .collect();
        for word in want.to_string_lossy().split_whitespace() {
            assert!(
                lines.iter().any(|line| line.contains(word)),
                "no line holds {word}: {lines:?}"
            );
        }
    }
    if std::env::var_os("WIS_SLIDES_NOTES").is_some_and(|set| !set.is_empty()) {
        assert!(noted > 0);
    }
    let built: Vec<(usize, &Value)> = pages
        .iter()
        .enumerate()
        .filter_map(|(i, p)| Some((i, p.get("build")?)))
        .collect();
    for (i, build) in &built {
        let parts: Vec<String> = build["layers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                format!(
                    "{} {}..{} {} {} {}",
                    l["at"],
                    l["from"],
                    l["until"],
                    base64_len(&l["png"]),
                    l["enter"],
                    l["leave"]
                )
            })
            .collect();
        println!("slide {}: {} steps, parts {parts:?}", i + 1, build["steps"]);
    }
    let transitions: Vec<String> = pages
        .iter()
        .map(|p| p.get("transition").map_or("-".into(), Value::to_string))
        .collect();
    println!("transitions: {transitions:?}");
    if let Some(want) = std::env::var_os("WIS_SLIDES_BUILDS") {
        assert_eq!(built.len().to_string(), want.to_string_lossy());
    }
    if let Some(dir) = std::env::var_os("WIS_DECK_DUMP") {
        let dir = std::path::Path::new(&dir);
        for (i, page) in pages.iter().enumerate() {
            std::fs::write(dir.join(format!("pptx-{i:02}.jpg")), jpeg(page, "full")).unwrap();
            std::fs::write(
                dir.join(format!("pptx-{i:02}.small.jpg")),
                jpeg(page, "small"),
            )
            .unwrap();
            std::fs::write(
                dir.join(format!("pptx-{i:02}.json")),
                page["lines"].to_string(),
            )
            .unwrap();
            if let Some(transition) = page.get("transition") {
                std::fs::write(
                    dir.join(format!("pptx-{i:02}.transition.json")),
                    transition.to_string(),
                )
                .unwrap();
            }
            if let Some(build) = page.get("build") {
                std::fs::write(
                    dir.join(format!("pptx-{i:02}.base.jpg")),
                    decode(&build["base"]),
                )
                .unwrap();
                for (n, layer) in build["layers"].as_array().unwrap().iter().enumerate() {
                    std::fs::write(
                        dir.join(format!("pptx-{i:02}.part{n}.png")),
                        decode(&layer["png"]),
                    )
                    .unwrap();
                }
                std::fs::write(dir.join(format!("pptx-{i:02}.build.json")), {
                    let mut kept = build.clone();
                    kept["base"] = Value::Null;
                    for layer in kept["layers"].as_array_mut().unwrap() {
                        layer["png"] = Value::Null;
                    }
                    kept.to_string()
                })
                .unwrap();
            }
        }
    }
    assert!(texts > 0, "no slide has text");
}

fn decode(value: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(value.as_str().unwrap())
        .unwrap()
}

fn base64_len(value: &Value) -> usize {
    decode(value).len()
}
