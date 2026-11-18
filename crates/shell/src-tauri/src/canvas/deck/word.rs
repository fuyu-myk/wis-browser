//! Word files: how large their pages are, which Quick Look's page of the
//! document leaves out, so the renderer can lay the text out in pages.

use super::notes::{attribute, part, starts, Archive};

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
}
