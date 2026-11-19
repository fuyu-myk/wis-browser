//! Word files: how large their pages are, which Quick Look's page of the
//! document leaves out, so the renderer can lay the text out in pages, and
//! what else it drops: headers and footers in their place, page breaks
//! before paragraphs, table alignment and sections that run on.

mod body;
mod drawn;
mod furniture;
mod marks;
mod styles;

use serde::Serialize;

use super::notes::{attribute, part, starts, Archive};
use super::pptx::{relations, tree};

/// Elements Quick Look drops that the renderer needs to put back: the body's
/// blocks in the order Quick Look writes them, each section's header and
/// footer, and those parts once each.
#[derive(Debug, PartialEq, Serialize)]
pub(super) struct Layout {
    blocks: Vec<body::Block>,
    sections: Vec<furniture::Section>,
    parts: Vec<furniture::Furniture>,
    /// Whether the blocks stop short of the body's end.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cut: bool,
    /// Whether even pages have headers and footers of their own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    even_odd: bool,
}

/// The layout of the Word file `bytes`, or `None` when it is no .docx.
pub(super) fn layout(bytes: &[u8]) -> Option<Layout> {
    let mut file: Archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let document = tree(&part(&mut file, "word/document.xml")?)?;
    let styles = part(&mut file, "word/styles.xml").and_then(|xml| tree(&xml));
    let styles = styles::Styles::of(styles.as_ref());
    let read = body::body(&document, &styles)?;
    let even_odd = even_odd(&mut file);
    let links = relations(&mut file, "word/document.xml");
    let (sections, parts) = furniture::sections(
        &read.sections,
        &styles,
        even_odd,
        |id| links.get(id).cloned(),
        |path| tree(&part(&mut file, path)?),
    );
    Some(Layout {
        blocks: read.blocks,
        sections,
        parts,
        cut: read.cut,
        even_odd,
    })
}

/// Whether the Word file's even pages have headers and footers of their own.
fn even_odd(file: &mut Archive) -> bool {
    use quick_xml::events::Event;

    let Some(xml) = part(file, "word/settings.xml") else {
        return false;
    };
    let said = starts(&xml)
        .find_map(|event| match event {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "evenAndOddHeaders" => {
                Some(attribute(&e, "val", true).is_none_or(|value| styles::on(&value)))
            }
            _ => None,
        })
        .unwrap_or(false);
    said
}

/// Points a page's side may measure: two inches to two hundred.
const PAGE_SIDE: std::ops::RangeInclusive<f64> = 144.0..=14_400.0;

/// The width and height in points of the pages of the Word file `bytes`,
/// from the size its first section gives; `None` when it gives none.
pub(super) fn page_size(bytes: &[u8]) -> Option<[f64; 2]> {
    use quick_xml::events::Event;

    let mut file: Archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let xml = part(&mut file, "word/document.xml")?;
    let mut changed = 0usize;
    let first = starts(&xml).find_map(|event| match event {
        Event::Start(e) if e.local_name().as_ref() == "sectPrChange" => {
            changed += 1;
            None
        }
        Event::End(e) if e.local_name().as_ref() == "sectPrChange" => {
            changed = changed.saturating_sub(1);
            None
        }
        Event::Start(e) | Event::Empty(e) if changed == 0 && e.local_name().as_ref() == "pgSz" => {
            Some(e)
        }
        _ => None,
    })?;
    let side = |name| {
        let points = attribute(&first, name, true)?.parse::<f64>().ok()? / 20.0;
        PAGE_SIDE.contains(&points).then_some(points)
    };
    Some([side("w")?, side("h")?])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docx(body: &str) -> Vec<u8> {
        use std::io::Write;

        let document = format!(
            r#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body>{body}</w:body></w:document>"#
        );
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        out.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        out.write_all(document.as_bytes()).unwrap();
        out.finish().unwrap().into_inner()
    }

    fn section(w: u32, h: u32) -> String {
        format!(r#"<w:sectPr><w:pgSz w:w="{w}" w:h="{h}"/></w:sectPr>"#)
    }

    #[test]
    fn a_page_is_as_wide_and_tall_as_its_section_says() {
        assert_eq!(
            page_size(&docx(&section(11906, 16838))),
            Some([595.3, 841.9])
        );
        assert_eq!(
            page_size(&docx(&section(12240, 15840))),
            Some([612.0, 792.0])
        );
        let landscape =
            r#"<w:sectPr><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/></w:sectPr>"#;
        assert_eq!(page_size(&docx(landscape)), Some([841.9, 595.3]));
    }

    #[test]
    fn the_first_section_counts_as_quick_look_lays_the_whole_file_out_by_it() {
        let first = format!(r#"<w:p><w:pPr>{}</w:pPr></w:p>"#, section(12240, 15840));
        let body = first + &section(16838, 11906);
        assert_eq!(page_size(&docx(&body)), Some([612.0, 792.0]));
    }

    #[test]
    fn a_size_from_before_a_tracked_change_is_passed_over() {
        let changed = r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:sectPrChange w:id="1"><w:sectPr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr></w:sectPrChange></w:sectPr>"#;
        assert_eq!(page_size(&docx(changed)), Some([595.3, 841.9]));
        let changed_first = r#"<w:sectPr><w:sectPrChange w:id="1"><w:sectPr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr></w:sectPrChange><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>"#;
        assert_eq!(page_size(&docx(changed_first)), Some([595.3, 841.9]));
    }

    #[test]
    fn no_size_a_strange_one_or_not_a_word_file_gives_none() {
        assert_eq!(page_size(&docx("<w:p/>")), None);
        assert_eq!(page_size(&docx(&section(11906, 100))), None);
        assert_eq!(page_size(&docx(&section(100, 16838))), None);
        assert_eq!(page_size(&docx(&section(11906, 10_000_000))), None);
        assert_eq!(
            page_size(&docx(
                r#"<w:sectPr><w:pgSz w:w="11906" w:h="tall"/></w:sectPr>"#
            )),
            None
        );
        assert_eq!(page_size(b"\xD0\xCF\x11\xE0 an old Word file"), None);
    }

    /// A .docx of `parts`, each a name and its text.
    fn file(parts: &[(&str, String)]) -> Vec<u8> {
        use std::io::Write;

        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in parts {
            out.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(text.as_bytes()).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn a_layout_holds_the_blocks_and_each_section_s_header_and_footer() {
        let document = r#"<w:document xmlns:w="w" xmlns:r="r"><w:body>
            <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Title</w:t></w:r></w:p>
            <w:tbl><w:tblPr><w:jc w:val="center"/></w:tblPr></w:tbl>
            <w:sectPr><w:headerReference w:type="default" r:id="rH"/><w:footerReference w:type="default" r:id="rF"/><w:pgMar w:top="1440" w:header="708" w:footer="720"/></w:sectPr>
            </w:body></w:document>"#;
        let styles = r#"<w:styles xmlns:w="w"><w:style w:type="paragraph" w:styleId="Heading1"><w:pPr><w:pageBreakBefore/></w:pPr></w:style></w:styles>"#;
        let rels = r#"<Relationships><Relationship Id="rH" Type="x/header" Target="header1.xml"/><Relationship Id="rF" Type="x/footer" Target="footer1.xml"/></Relationships>"#;
        let header = r#"<w:hdr xmlns:w="w"><w:p><w:r><w:t>Running head</w:t></w:r></w:p></w:hdr>"#;
        let footer = r#"<w:ftr xmlns:w="w"><w:p><w:fldSimple w:instr="PAGE"><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p></w:ftr>"#;
        let bytes = file(&[
            ("word/document.xml", document.to_owned()),
            ("word/styles.xml", styles.to_owned()),
            ("word/_rels/document.xml.rels", rels.to_owned()),
            ("word/header1.xml", header.to_owned()),
            ("word/footer1.xml", footer.to_owned()),
        ]);
        let made = layout(&bytes).expect("a layout");
        let json = serde_json::to_value(&made).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "blocks": [
                    { "text": "Title", "before": true, "section": 0 },
                    { "text": "", "table": true, "align": "center", "section": 0 }
                ],
                "sections": [{
                    "header": 0,
                    "footer": 1,
                    "headers": { "default": 0 },
                    "footers": { "default": 1 },
                    "header_at": 35.4,
                    "footer_at": 36.0,
                    "top": 72.0
                }],
                "parts": [
                    { "keys": ["Runninghead"], "drawn": [{ "bits": ["Running head"] }] },
                    {
                        "keys": ["1"],
                        "fields": [{ "kind": "page", "shown": "1" }],
                        "drawn": [{ "bits": [{ "field": "page" }] }]
                    }
                ]
            })
        );
        assert_eq!(layout(b"\xD0\xCF\x11\xE0 an old Word file"), None);
    }

    #[test]
    fn even_pages_differ_only_when_the_settings_say_so() {
        let with = |settings: Option<&str>| {
            let mut parts = vec![(
                "word/document.xml",
                r#"<w:document xmlns:w="w"><w:body><w:p/></w:body></w:document>"#.to_owned(),
            )];
            if let Some(xml) = settings {
                parts.push((
                    "word/settings.xml",
                    format!(
                        r#"<w:settings xmlns:w="w"><w:zoom w:percent="100"/>{xml}</w:settings>"#
                    ),
                ));
            }
            layout(&file(&parts)).expect("a layout").even_odd
        };
        assert!(with(Some("<w:evenAndOddHeaders/>")));
        assert!(with(Some(r#"<w:evenAndOddHeaders w:val="true"/>"#)));
        assert!(!with(Some(r#"<w:evenAndOddHeaders w:val="0"/>"#)));
        assert!(!with(Some("")));
        assert!(!with(None));
    }
}
