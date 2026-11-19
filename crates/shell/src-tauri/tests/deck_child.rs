//! The browser binary started as the deck renderer (`canvas/deck/render.rs`).
#![cfg(target_os = "macos")]

use std::io::Write;
use std::process::{Command, Stdio};

use base64::Engine;
use serde_json::Value;

mod common;

use common::{document_pages, page_lines};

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
fn a_deck_comes_out_as_pictures_lines_and_notes() {
    let Some(deck) = std::env::var_os("WIS_SLIDES_LIVE") else {
        println!("slides: skipped (set WIS_SLIDES_LIVE to a .pptx, .ppt, .docx or .doc to run)");
        return;
    };
    let work = std::env::temp_dir().join(format!("wis-slides-test-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let name = deck.to_string_lossy().to_lowercase();
    let word = name.ends_with(".docx") || name.ends_with(".doc");
    let mut child = Command::new(env!("CARGO_BIN_EXE_wis-browser"))
        .arg(if word {
            "--wis-render-document"
        } else {
            "--wis-render-slides"
        })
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
        if word {
            assert!((2040..=2048).contains(&w.max(h)), "{w}x{h}");
        } else {
            assert_eq!(w.max(h), 2048);
        }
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
    if word {
        let numbers: Vec<Vec<(u64, u64, &str)>> = pages
            .iter()
            .map(|p| {
                p["lines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|l| !(0.12..0.8).contains(&l[1].as_f64().unwrap()))
                    .filter(|l| {
                        let t = l[4].as_str().unwrap();
                        t.chars()
                            .all(|c| c.is_ascii_digit() || "ivxlcdm".contains(c))
                    })
                    .map(|l| {
                        let at = |i: usize| (l[i].as_f64().unwrap() * 100.0).round() as u64;
                        (at(0), at(1), l[4].as_str().unwrap())
                    })
                    .collect()
            })
            .collect();
        println!("page numbers in the margins (x%, y%, text): {numbers:?}");
    }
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

fn black_png(side: u32) -> Vec<u8> {
    fn crc(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    let chunk = |kind: &[u8], data: &[u8]| {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        let typed = [kind, data].concat();
        out.extend(&typed);
        out.extend(crc(&typed).to_be_bytes());
        out
    };
    let mut header = side.to_be_bytes().to_vec();
    header.extend(side.to_be_bytes());
    header.extend([8, 0, 0, 0, 0]);
    let rows: Vec<u8> = (0..side)
        .flat_map(|_| std::iter::once(0).chain((0..side).map(|_| 0)))
        .collect();
    let mut zipped = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    zipped.write_all(&rows).unwrap();
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(chunk(b"IHDR", &header));
    png.extend(chunk(b"IDAT", &zipped.finish().unwrap()));
    png.extend(chunk(b"IEND", &[]));
    png
}

/// A Word file of `body`, with a black picture it can show as `rId5`.
fn word_file(body: &str) -> Vec<u8> {
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{body}</w:body></w:document>"#
    );
    let parts = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/></Types>"#.as_bytes().to_vec()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.as_bytes().to_vec()),
        ("word/_rels/document.xml.rels", r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/><Relationship Id="rIdS" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rIdH" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/><Relationship Id="rIdF" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/></Relationships>"#.as_bytes().to_vec()),
        ("word/media/image1.png", black_png(16)),
        ("word/styles.xml", r#"<?xml version="1.0" encoding="UTF-8"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:pPr><w:pageBreakBefore/></w:pPr></w:style></w:styles>"#.as_bytes().to_vec()),
        ("word/header1.xml", r#"<?xml version="1.0" encoding="UTF-8"?><w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>Running head</w:t></w:r></w:p></w:hdr>"#.as_bytes().to_vec()),
        ("word/footer1.xml", r#"<?xml version="1.0" encoding="UTF-8"?><w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:fldSimple w:instr=" PAGE "><w:r><w:t>7</w:t></w:r></w:fldSimple><w:r><w:t xml:space="preserve"> of </w:t></w:r><w:fldSimple w:instr=" NUMPAGES "><w:r><w:t>9</w:t></w:r></w:fldSimple></w:p></w:ftr>"#.as_bytes().to_vec()),
        ("word/document.xml", document.into_bytes()),
    ];
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// A run of a black picture three inches square.
fn picture() -> String {
    let side = 2_743_200;
    format!(
        r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{side}" cy="{side}"/><wp:docPr id="1" name="Picture 1"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="0" name="image1.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId5"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{side}" cy="{side}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    )
}

/// A paragraph of a black picture three inches square, then a page break.
fn picture_then_break() -> String {
    format!(
        r#"<w:p>{}<w:r><w:br w:type="page"/></w:r></w:p>"#,
        picture()
    )
}

fn paragraph(text: &str, break_before: bool, break_after: bool) -> String {
    let br = |on: bool| {
        if on {
            r#"<w:r><w:br w:type="page"/></w:r>"#
        } else {
            ""
        }
    };
    format!(
        r#"<w:p>{}<w:r><w:t xml:space="preserve">{text}</w:t></w:r>{}</w:p>"#,
        br(break_before),
        br(break_after)
    )
}

fn section(w: u32, h: u32) -> String {
    format!(
        r#"<w:sectPr><w:pgSz w:w="{w}" w:h="{h}"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>"#
    )
}

fn first_line(page: &Value) -> String {
    page["lines"][0][4].as_str().unwrap_or("").to_owned()
}

#[test]
fn a_word_file_comes_out_in_pages_where_its_breaks_say() {
    if std::env::var_os("WIS_DOCUMENTS_LIVE").is_none() {
        println!("documents: skipped (set WIS_DOCUMENTS_LIVE to run)");
        return;
    }
    let a4 = section(11906, 16838);
    let breaks: String = (1..=4)
        .map(|n| paragraph(&format!("Start of part {n}"), false, n < 4))
        .collect();
    let (pages, end) = document_pages(&word_file(&(breaks + &a4)));
    assert_eq!(end, serde_json::json!({ "kind": "end", "total": 4 }));
    let firsts: Vec<String> = pages.iter().map(first_line).collect();
    assert_eq!(
        firsts,
        [
            "Start of part 1",
            "Start of part 2",
            "Start of part 3",
            "Start of part 4"
        ]
    );

    let leading = paragraph("Before", false, false) + &paragraph("Chapter two", true, false) + &a4;
    let (pages, _) = document_pages(&word_file(&leading));
    let firsts: Vec<String> = pages.iter().map(first_line).collect();
    assert_eq!(
        firsts,
        ["Before", "Chapter two"],
        "a break before a paragraph takes it along"
    );

    let picture = picture_then_break() + &paragraph("After the picture", false, false) + &a4;
    let (pages, _) = document_pages(&word_file(&picture));
    assert_eq!(pages.len(), 2, "a picture before a break stays on its page");
    assert!(lightness(&jpeg(&pages[0], "full"), 180.0 / 595.0, 180.0 / 842.0) < 0.3);
    assert_eq!(first_line(&pages[1]), "After the picture");

    let portrait_then_wide = format!(
        "{}<w:p><w:pPr>{}</w:pPr></w:p>{}{}",
        paragraph("Portrait", false, false),
        section(12240, 15840),
        paragraph("Wide", false, false),
        section(15840, 12240)
    );
    let (pages, _) = document_pages(&word_file(&portrait_then_wide));
    let (w, h) = (
        pages[0]["w"].as_u64().unwrap(),
        pages[0]["h"].as_u64().unwrap(),
    );
    assert!(
        h > w,
        "pages keep the first section's portrait shape: {w}x{h}"
    );
}

#[test]
fn a_word_file_keeps_its_headers_footers_and_layout() {
    if std::env::var_os("WIS_DOCUMENTS_LIVE").is_none() {
        println!("documents: skipped (set WIS_DOCUMENTS_LIVE to run)");
        return;
    }
    let refs = r#"<w:headerReference w:type="default" r:id="rIdH"/><w:footerReference w:type="default" r:id="rIdF"/>"#;
    let final_section = format!(
        r#"<w:sectPr>{refs}<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708"/></w:sectPr>"#
    );
    let table = r#"<w:tbl><w:tblPr><w:tblW w:w="2000" w:type="dxa"/><w:jc w:val="right"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Right cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let body = paragraph("Opening", false, false)
        + r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapter</w:t></w:r></w:p>"#
        + table
        + &final_section;
    let (pages, end) = document_pages(&word_file(&body));
    assert_eq!(
        end,
        serde_json::json!({ "kind": "end", "total": 2 }),
        "the style's page break"
    );
    for (at, page) in pages.iter().enumerate() {
        let lines = page_lines(page);
        let head = lines
            .iter()
            .find(|(_, t)| t == "Running head")
            .expect("a header");
        assert!(
            head.0 < 0.07,
            "the header sits in the top margin: {lines:?}"
        );
        let foot: Vec<&str> = lines
            .iter()
            .filter(|(y, _)| *y > 0.9)
            .map(|(_, t)| t.as_str())
            .collect();
        assert_eq!(foot.join(" "), format!("Page {} of 2", at + 1), "{lines:?}");
        let body: Vec<&(f64, String)> = lines
            .iter()
            .filter(|(y, _)| (0.07..0.9).contains(y))
            .collect();
        assert!(body[0].0 > 0.08, "the body starts at the top margin");
    }
    let second: Vec<String> = page_lines(&pages[1]).into_iter().map(|(_, t)| t).collect();
    assert_eq!(
        second[..2],
        ["Running head", "Chapter"],
        "the header reads before the body"
    );
    let cell = pages[1]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l[4] == "Right cell")
        .unwrap();
    assert!(
        cell[0].as_f64().unwrap() > 0.5,
        "the table sits right: {cell}"
    );

    let runs_on = paragraph("One", false, false)
        + r#"<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>Two</w:t></w:r></w:p>"#
        + &paragraph("Three", false, false)
        + r#"<w:sectPr><w:type w:val="continuous"/></w:sectPr>"#;
    let (pages, _) = document_pages(&word_file(&runs_on));
    assert_eq!(
        pages.len(),
        1,
        "a section that starts continuous keeps to its page"
    );
}

#[test]
fn a_picture_word_moved_to_the_next_page_starts_it() {
    if std::env::var_os("WIS_DOCUMENTS_LIVE").is_none() {
        println!("documents: skipped (set WIS_DOCUMENTS_LIVE to run)");
        return;
    }
    let body = format!(
        r#"<w:p><w:r><w:t>Text before</w:t></w:r><w:r><w:br/></w:r><w:r><w:lastRenderedPageBreak/></w:r>{}</w:p>{}{}"#,
        picture(),
        paragraph("Next", false, false),
        section(11906, 16838)
    );
    let (pages, _) = document_pages(&word_file(&body));
    assert_eq!(pages.len(), 2);
    let first: Vec<String> = page_lines(&pages[0]).into_iter().map(|(_, t)| t).collect();
    assert_eq!(first, ["Text before"]);
    let next = page_lines(&pages[1]);
    assert!(
        next.iter().any(|(y, t)| t == "Next" && *y > 0.3),
        "the picture heads the second page: {next:?}"
    );
}

#[test]
fn pictures_word_spread_over_pages_from_one_paragraph_each_start_a_page() {
    if std::env::var_os("WIS_DOCUMENTS_LIVE").is_none() {
        println!("documents: skipped (set WIS_DOCUMENTS_LIVE to run)");
        return;
    }
    let mark = "<w:r><w:lastRenderedPageBreak/></w:r>";
    let body = format!(
        "<w:p>{}{mark}{}{mark}{}</w:p>{}",
        picture(),
        picture(),
        picture(),
        section(11906, 16838)
    );
    let (pages, end) = document_pages(&word_file(&body));
    assert_eq!(end["kind"], "end", "the document renders: {end}");
    assert_eq!(pages.len(), 3);
}
