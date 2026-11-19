//! Word layout Quick Look leaves out, put in by the document renderer:
//! headers and footers (a first page of its own with no footer, odd and even
//! pages, page numbers that start again) and the pages Word last laid out.
//! Opt in with `WIS_DOCUMENTS_LIVE`.
#![cfg(target_os = "macos")]

use std::io::Write;

use serde_json::Value;

mod common;

use common::{document_pages, page_lines};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";

fn live() -> bool {
    let on = std::env::var_os("WIS_DOCUMENTS_LIVE").is_some();
    if !on {
        println!("documents: skipped (set WIS_DOCUMENTS_LIVE to run)");
    }
    on
}

/// A header or footer part: `(file name, relation id, inner XML)`.
type Part<'a> = (&'a str, &'a str, String);

/// A .docx of `body` and its header and footer `parts`, with a Footer style
/// of 9 point text and centre and right tab stops, and `settings`.
fn word_file(body: &str, parts: &[Part], settings: &str) -> Vec<u8> {
    let kind = |name: &str| {
        if name.starts_with("header") {
            "header"
        } else {
            "footer"
        }
    };
    let overrides: String = parts
        .iter()
        .map(|(name, _, _)| {
            format!(
                r#"<Override PartName="/word/{name}" ContentType="{TYPE}.{}+xml"/>"#,
                kind(name)
            )
        })
        .collect();
    let links: String = parts
        .iter()
        .map(|(name, id, _)| {
            format!(
                r#"<Relationship Id="{id}" Type="{REL}/{}" Target="{name}"/>"#,
                kind(name)
            )
        })
        .collect();
    let mut files = vec![
        (
            "[Content_Types].xml".to_owned(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="{TYPE}.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="{TYPE}.styles+xml"/><Override PartName="/word/settings.xml" ContentType="{TYPE}.settings+xml"/>{overrides}</Types>"#
            ),
        ),
        (
            "_rels/.rels".to_owned(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#
            ),
        ),
        (
            "word/_rels/document.xml.rels".to_owned(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdS" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rIdT" Type="{REL}/settings" Target="settings.xml"/>{links}</Relationships>"#
            ),
        ),
        (
            "word/styles.xml".to_owned(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="24"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Footer"><w:name w:val="footer"/><w:basedOn w:val="Normal"/><w:pPr><w:tabs><w:tab w:val="center" w:pos="4513"/><w:tab w:val="right" w:pos="9026"/></w:tabs></w:pPr><w:rPr><w:sz w:val="18"/></w:rPr></w:style></w:styles>"#
            ),
        ),
        (
            "word/settings.xml".to_owned(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><w:settings xmlns:w="{W}">{settings}</w:settings>"#
            ),
        ),
        (
            "word/document.xml".to_owned(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="{W}" xmlns:r="{REL}"><w:body>{body}</w:body></w:document>"#
            ),
        ),
    ];
    for (name, _, inner) in parts {
        let tag = if kind(name) == "header" { "hdr" } else { "ftr" };
        files.push((
            format!("word/{name}"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><w:{tag} xmlns:w="{W}">{inner}</w:{tag}>"#
            ),
        ));
    }

    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in files {
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(text.as_bytes()).unwrap();
    }

    out.finish().unwrap().into_inner()
}

/// Paragraphs of `texts`, each after the first starting a page.
fn pages_of(texts: &[&str], ends: &str) -> String {
    texts
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let before = if i > 0 { "<w:pageBreakBefore/>" } else { "" };
            let last = if i == texts.len() - 1 { ends } else { "" };
            format!(r#"<w:p><w:pPr>{before}{last}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#)
        })
        .collect()
}

fn sect(refs: &str, extra: &str) -> String {
    format!(
        r#"<w:sectPr>{refs}<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708"/>{extra}</w:sectPr>"#
    )
}

fn page_field(cached: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{cached}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    )
}

fn footer_line(inner: &str, jc: &str) -> String {
    format!(r#"<w:p><w:pPr><w:pStyle w:val="Footer"/>{jc}</w:pPr>{inner}</w:p>"#)
}

fn text(t: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{t}</w:t></w:r>"#)
}

/// Each page's lines as `(left, top, width, text)`.
fn spans(page: &Value) -> Vec<(f64, f64, f64, String)> {
    page["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            let at = |i: usize| l[i].as_f64().unwrap();
            (at(0), at(1), at(2), l[4].as_str().unwrap().to_owned())
        })
        .collect()
}

fn foot(page: &Value) -> Vec<String> {
    page_lines(page)
        .into_iter()
        .filter(|(y, _)| *y > 0.9)
        .map(|(_, t)| t)
        .collect()
}

fn head(page: &Value) -> Vec<String> {
    page_lines(page)
        .into_iter()
        .filter(|(y, _)| *y < 0.07)
        .map(|(_, t)| t)
        .collect()
}

#[test]
fn a_first_page_of_its_own_with_no_footer_shows_none_and_the_rest_count_from_its_start() {
    if !live() {
        return;
    }
    let framed = |cached: &str| {
        format!(
            r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Page Numbers (Bottom of Page)"/></w:docPartObj></w:sdtPr><w:sdtContent><w:p><w:pPr><w:pStyle w:val="Footer"/><w:framePr w:wrap="none" w:vAnchor="text" w:hAnchor="margin" w:xAlign="center" w:y="1"/></w:pPr>{}</w:p></w:sdtContent></w:sdt><w:p><w:pPr><w:pStyle w:val="Footer"/></w:pPr></w:p>"#,
            page_field(cached)
        )
    };
    let refs = r#"<w:footerReference w:type="even" r:id="rE"/><w:footerReference w:type="default" r:id="rD"/>"#;
    let body = pages_of(&["Cover", "Second", "Third"], "")
        + &sect(refs, r#"<w:pgNumType w:start="0"/><w:titlePg/>"#);
    let parts = [
        ("footer1.xml", "rE", framed("")),
        ("footer2.xml", "rD", framed(&text("2"))),
    ];
    let (pages, _) = document_pages(&word_file(&body, &parts, ""));
    assert_eq!(pages.len(), 3);
    assert_eq!(
        foot(&pages[0]),
        Vec::<String>::new(),
        "the cover shows none"
    );
    for (at, wanted) in [(1, "1"), (2, "2")] {
        let lines = spans(&pages[at]);
        let number = lines
            .iter()
            .find(|(_, y, _, t)| *y > 0.9 && t == wanted)
            .unwrap_or_else(|| panic!("page {at} shows {wanted}: {lines:?}"));
        let middle = number.0 + number.2 / 2.0;
        assert!(
            (middle - 0.5).abs() < 0.02,
            "its frame centres it: {number:?}"
        );
        let last_line = (841.9 - 35.4 - 15.0) / 841.9;
        assert!(
            number.1 > last_line,
            "its frame floats it over the footer's last line, half an inch from the edge: {number:?}"
        );
    }
    let stray = pages
        .iter()
        .flat_map(page_lines)
        .filter(|(y, t)| *y <= 0.9 && t == "2")
        .count();
    assert_eq!(stray, 0, "Quick Look's own copy is gone from the text");
}

/// A file with a first page footer, odd and even headers and footers,
/// `settings`, and `extra` in its section.
fn odd_and_even(settings: &str, extra: &str) -> Vec<Value> {
    let refs = r#"<w:headerReference w:type="default" r:id="rHD"/><w:headerReference w:type="even" r:id="rHE"/><w:footerReference w:type="first" r:id="rFF"/><w:footerReference w:type="default" r:id="rFD"/><w:footerReference w:type="even" r:id="rFE"/>"#;
    let body = pages_of(&["One", "Two", "Three", "Four"], "") + &sect(refs, extra);
    let centre = r#"<w:jc w:val="center"/>"#;
    let parts = [
        (
            "header1.xml",
            "rHD",
            footer_line(&text("Odd head"), r#"<w:jc w:val="right"/>"#),
        ),
        ("header2.xml", "rHE", footer_line(&text("Even head"), "")),
        (
            "footer1.xml",
            "rFF",
            footer_line(&text("First foot"), centre),
        ),
        (
            "footer2.xml",
            "rFD",
            footer_line(
                &format!(
                    "{}<w:r><w:tab/></w:r>{}",
                    text("Odd"),
                    page_field(&text("3"))
                ),
                "",
            ),
        ),
        (
            "footer3.xml",
            "rFE",
            footer_line(
                &format!(
                    "{}<w:r><w:tab/></w:r><w:r><w:tab/></w:r>{}",
                    page_field(&text("2")),
                    text("Even")
                ),
                "",
            ),
        ),
    ];
    document_pages(&word_file(&body, &parts, settings)).0
}

#[test]
fn odd_and_even_pages_show_their_own_only_when_the_file_says_they_differ() {
    if !live() {
        return;
    }
    let pages = odd_and_even("<w:evenAndOddHeaders/>", "<w:titlePg/>");
    assert_eq!(pages.len(), 4);
    assert_eq!(
        (head(&pages[0]), foot(&pages[0])),
        (vec![], vec!["First foot".to_owned()])
    );
    assert_eq!(
        (head(&pages[1]), foot(&pages[1])),
        (
            vec!["Even head".to_owned()],
            vec!["2".to_owned(), "Even".to_owned()]
        )
    );
    assert_eq!(
        (head(&pages[2]), foot(&pages[2])),
        (
            vec!["Odd head".to_owned()],
            vec!["Odd".to_owned(), "3".to_owned()]
        )
    );
    assert_eq!(foot(&pages[3]), ["4", "Even"]);
    let lines = spans(&pages[2]);
    let three = lines.iter().find(|l| l.3 == "3").unwrap();
    assert!(
        (three.0 + three.2 / 2.0 - 0.5).abs() < 0.02,
        "the Footer style's centre stop: {three:?}"
    );
    let even = spans(&pages[1]);
    let word = even.iter().find(|l| l.3 == "Even").unwrap();
    assert!(
        (word.0 + word.2 - (72.0 + 451.3) / 595.3).abs() < 0.02,
        "its right stop: {word:?}"
    );

    let same = odd_and_even("", "<w:titlePg/>");
    assert_eq!(head(&same[1]), ["Odd head"]);
    assert_eq!(foot(&same[1]), ["Odd", "2"]);
}

#[test]
fn a_page_is_odd_or_even_by_its_number_not_its_place() {
    if !live() {
        return;
    }
    let pages = odd_and_even("<w:evenAndOddHeaders/>", r#"<w:pgNumType w:start="2"/>"#);
    assert_eq!(
        (head(&pages[0]), foot(&pages[0])),
        (
            vec!["Even head".to_owned()],
            vec!["2".to_owned(), "Even".to_owned()]
        )
    );
    assert_eq!(
        (head(&pages[1]), foot(&pages[1])),
        (
            vec!["Odd head".to_owned()],
            vec!["Odd".to_owned(), "3".to_owned()]
        )
    );
}

#[test]
fn page_numbers_start_again_written_as_each_section_says() {
    if !live() {
        return;
    }
    let number = footer_line(&page_field(&text("i")), r#"<w:jc w:val="center"/>"#);
    let front = sect(
        r#"<w:footerReference w:type="default" r:id="rF"/>"#,
        r#"<w:pgNumType w:fmt="lowerRoman" w:start="1"/>"#,
    );
    let body = pages_of(&["Front one", "Front two"], &front)
        + &pages_of(&["Main one", "Main two"], "")
        + &sect("", r#"<w:pgNumType w:start="1"/>"#);
    let (pages, _) = document_pages(&word_file(&body, &[("footer1.xml", "rF", number)], ""));
    let numbers: Vec<Vec<String>> = pages.iter().map(foot).collect();
    assert_eq!(numbers, [["i"], ["ii"], ["1"], ["2"]]);
}

#[test]
fn a_header_or_footer_too_big_to_copy_onto_every_page_stays_in_the_text() {
    if !live() {
        return;
    }
    let long = "word ".repeat(1200);
    let footer = footer_line(&format!("{}{}", text(&long), page_field(&text("1"))), "");
    let body = pages_of(&["One", "Two", "Three"], "")
        + &sect(r#"<w:footerReference w:type="default" r:id="rF"/>"#, "");
    let (pages, _) = document_pages(&word_file(&body, &[("footer1.xml", "rF", footer)], ""));
    assert!(pages.len() >= 3);
    for page in &pages[..2] {
        let copied: Vec<String> = page_lines(page)
            .into_iter()
            .filter(|(_, t)| t.contains("word"))
            .map(|(_, t)| t)
            .collect();
        assert!(copied.is_empty(), "no copy on the page: {copied:?}");
    }
}

const MARK: &str = "<w:r><w:lastRenderedPageBreak/></w:r>";

/// Whether the installed WebKit reports zoomed text where it is drawn, so
/// the renderer shrinks pages: not the builds before 7624 (Safari 17 to 26.2,
/// whose versions end 600 to 623).
fn shrinks() -> bool {
    let read = std::process::Command::new("/usr/bin/plutil")
        .args([
            "-extract",
            "CFBundleVersion",
            "raw",
            "-o",
            "-",
            "/System/Library/Frameworks/WebKit.framework/Resources/Info.plist",
        ])
        .output();
    let build = read
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|v| v.split('.').next()?.trim().parse::<u32>().ok());
    !build.is_some_and(|b| (600..624).contains(&(b % 1000)))
}

fn first_body_line(page: &Value) -> String {
    page_lines(page)
        .into_iter()
        .find(|(y, _)| (0.07..0.9).contains(y))
        .map(|(_, t)| t)
        .unwrap_or_default()
}

#[test]
fn pages_start_where_word_last_began_them_mid_paragraph_and_at_a_table_row() {
    if !live() {
        return;
    }
    let cell = |t: &str| {
        format!("<w:tc><w:tcPr><w:tcW w:w=\"3000\" w:type=\"dxa\"/></w:tcPr><w:p>{t}</w:p></w:tc>")
    };
    let table = format!(
        "<w:tbl><w:tblGrid><w:gridCol w:w=\"3000\"/></w:tblGrid><w:tr>{}</w:tr><w:tr>{}</w:tr><w:tr>{}</w:tr></w:tbl>",
        cell(&text("Row one")),
        cell(&format!("{MARK}{}", text("Delta row"))),
        cell(&text("Row three"))
    );
    let body = format!(
        "<w:p>{}</w:p><w:p>{}{MARK}{}</w:p>{table}<w:p>{}</w:p>{}",
        text("Alpha"),
        text("Bravo first half "),
        text("Charlie second half"),
        text("Echo"),
        sect("", "")
    );
    let (pages, _) = document_pages(&word_file(&body, &[], ""));
    let firsts: Vec<String> = pages.iter().map(first_body_line).collect();
    assert_eq!(pages.len(), 3, "{firsts:?}");
    assert_eq!(firsts[0], "Alpha");
    assert!(firsts[1].starts_with("Charlie"), "{firsts:?}");
    assert!(firsts[2].starts_with("Delta"), "{firsts:?}");
}

#[test]
fn a_page_quick_look_writes_longer_than_word_shrinks_to_fit() {
    if !live() {
        return;
    }
    let lines: String = (0..60)
        .map(|i| format!("<w:p>{}</w:p>", text(&format!("Line {i}"))))
        .collect();
    let body = format!(
        "{lines}<w:p>{MARK}{}</w:p>{}",
        text("Second page"),
        sect("", "")
    );
    let (pages, _) = document_pages(&word_file(&body, &[], ""));
    let firsts: Vec<String> = pages.iter().map(first_body_line).collect();
    if !shrinks() {
        assert_eq!(pages.len(), 3, "an older engine leaves it: {firsts:?}");
        return;
    }
    assert_eq!(pages.len(), 2, "{firsts:?}");
    assert_eq!(firsts[1], "Second page");
    assert_eq!(page_lines(&pages[0]).len(), 60, "Word's first page whole");
}

/// Each line's height on a page, as a fraction of the page.
fn heights(page: &Value) -> Vec<f64> {
    page["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l[3].as_f64().unwrap())
        .collect()
}

fn word_pages(lengths: &[usize], last: &str) -> String {
    let mut body = String::new();
    for (page, lines) in lengths.iter().enumerate() {
        for line in 0..*lines {
            let mark = if page > 0 && line == 0 { MARK } else { "" };
            body += &format!(
                "<w:p>{mark}{}</w:p>",
                text(&format!("Page {page} line {line}"))
            );
        }
    }
    body + &format!("<w:p>{MARK}{}</w:p>", text(last)) + &sect("", "")
}

#[test]
fn a_page_a_little_too_long_shrinks_only_as_much_as_it_must() {
    if !live() {
        return;
    }
    let (pages, _) = document_pages(&word_file(&word_pages(&[51], "Second page"), &[], ""));
    if !shrinks() {
        assert_eq!(pages.len(), 3, "an older engine leaves it");
        return;
    }
    assert_eq!(pages.len(), 2);
    let shrunk = heights(&pages[0]);
    let whole = heights(&pages[1])[0];
    assert_eq!(shrunk.len(), 51);
    assert!(
        shrunk.iter().all(|h| *h >= 0.9 * whole),
        "{:?} against {whole}",
        &shrunk[..3]
    );
}

#[test]
fn a_page_deep_in_shrinks_and_its_lines_stay_on_it() {
    if !live() {
        return;
    }
    let (pages, _) = document_pages(&word_file(&word_pages(&[45, 45, 45, 54], "Last"), &[], ""));
    let shrunk = shrinks();
    assert_eq!(pages.len(), if shrunk { 5 } else { 6 });
    if shrunk {
        assert_eq!(page_lines(&pages[3]).len(), 54);
    }
    for page in &pages {
        for (x, y, w, _) in spans(page) {
            assert!((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y) && x + w <= 1.0);
        }
    }
    assert_eq!(first_body_line(&pages[pages.len() - 1]), "Last");
}

#[test]
fn marks_that_no_longer_fit_the_text_are_left_alone() {
    if !live() {
        return;
    }
    let stale: String = (0..10)
        .map(|i| format!("<w:p>{MARK}{}</w:p>", text(&format!("Line {i}"))))
        .collect();
    let (pages, _) = document_pages(&word_file(&(stale + &sect("", "")), &[], ""));
    assert_eq!(pages.len(), 1, "ten lines Word once spread over ten pages");
}
