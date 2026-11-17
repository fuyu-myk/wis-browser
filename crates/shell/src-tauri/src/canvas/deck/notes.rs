//! Speaker notes from a PowerPoint file, one entry per slide Quick Look
//! shows: in the presentation's order, hidden slides left out.

use std::collections::{HashMap, HashSet};

use super::{kept_notes, MAX_SLIDES};

/// Slides a presentation may list; longer lists are not read for notes.
pub(super) const MAX_ORDER: usize = 1000;
/// Characters of notes a whole deck keeps.
const MAX_DECK_NOTES: usize = 2 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub(super) struct Notes {
    /// Slides the file shows, which must match what Quick Look drew.
    pub shown: usize,
    /// The notes of the first `MAX_SLIDES` of them.
    pub notes: Vec<Option<String>>,
}

/// The notes of the shown slides, or None when the file cannot be read as a
/// presentation or lists its slides oddly.
pub(super) fn speaker_notes(bytes: &[u8]) -> Option<Notes> {
    let mut file = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let order = slide_order(&part(&mut file, "ppt/presentation.xml")?);
    let mut seen = HashSet::new();
    if order.len() > MAX_ORDER || !order.iter().all(|id| seen.insert(id.as_str())) {
        return None;
    }

    let links: HashMap<String, String> =
        relationships(&part(&mut file, "ppt/_rels/presentation.xml.rels")?)
            .into_iter()
            .collect();
    let mut read = Notes {
        shown: 0,
        notes: Vec::new(),
    };
    let mut kept = 0;
    for id in order {
        let Some(target) = links.get(&id) else {
            continue;
        };
        let slide = resolve("ppt/", target);
        if part(&mut file, &slide).is_some_and(|xml| hidden(&xml)) {
            continue;
        }

        read.shown += 1;
        if read.notes.len() < MAX_SLIDES {
            let notes =
                notes_of(&mut file, &slide).filter(|notes| kept + notes.len() <= MAX_DECK_NOTES);
            kept += notes.as_ref().map_or(0, String::len);
            read.notes.push(notes);
        }
    }

    Some(read)
}

const MAX_PART: u64 = 4 * 1024 * 1024;
const NOTES_LINK: &str = "/notesSlide";

pub(super) type Archive<'a> = zip::ZipArchive<std::io::Cursor<&'a [u8]>>;

pub(super) fn part(file: &mut Archive, name: &str) -> Option<String> {
    use std::io::Read;

    let entry = file.by_name(name).ok()?;
    if entry.size() > MAX_PART {
        return None;
    }
    let mut text = String::new();
    entry.take(MAX_PART).read_to_string(&mut text).ok()?;
    Some(text)
}

/// `target` from a part in `dir` (ending in `/`), as a name in the archive.
pub(super) fn resolve(dir: &str, target: &str) -> String {
    let joined = match target.strip_prefix('/') {
        Some(absolute) => absolute.to_owned(),
        None => format!("{dir}{target}"),
    };
    let mut parts: Vec<&str> = Vec::new();
    for piece in joined.split('/') {
        match piece {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            piece => parts.push(piece),
        }
    }
    parts.join("/")
}

pub(super) fn dir_of(name: &str) -> &str {
    name.rfind('/').map_or("", |at| &name[..=at])
}

/// The value of the attribute named `name` (local name), with or without a prefix as asked.
pub(super) fn attribute(
    element: &quick_xml::events::BytesStart,
    name: &str,
    prefixed: bool,
) -> Option<String> {
    element
        .attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.local_name().as_ref() == name && a.key.prefix().is_some() == prefixed)?
        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
        .ok()
        .map(|value| value.into_owned())
}

pub(super) fn starts(xml: &str) -> impl Iterator<Item = quick_xml::events::Event<'_>> {
    let mut reader = quick_xml::Reader::from_str(xml);
    std::iter::from_fn(move || match reader.read_event() {
        Ok(quick_xml::events::Event::Eof) | Err(_) => None,
        Ok(event) => Some(event),
    })
}

pub(super) fn slide_order(xml: &str) -> Vec<String> {
    use quick_xml::events::Event;

    starts(xml)
        .filter_map(|event| match event {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "sldId" => {
                attribute(&e, "id", true)
            }
            _ => None,
        })
        .collect()
}

/// Each relationship's id and target, kept only for slides and notes.
fn relationships(xml: &str) -> Vec<(String, String)> {
    use quick_xml::events::Event;

    starts(xml)
        .filter_map(|event| match event {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "Relationship" => {
                let kind = attribute(&e, "Type", false)?;
                let wanted = kind.ends_with("/slide") || kind.ends_with(NOTES_LINK);
                let id = attribute(&e, "Id", false)?;
                let target = attribute(&e, "Target", false)?;
                wanted.then(|| {
                    (
                        if kind.ends_with(NOTES_LINK) {
                            NOTES_LINK.to_owned()
                        } else {
                            id
                        },
                        target,
                    )
                })
            }
            _ => None,
        })
        .collect()
}

pub(super) fn hidden(slide: &str) -> bool {
    use quick_xml::events::Event;

    starts(slide)
        .find_map(|event| match event {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "sld" => Some(
                attribute(&e, "show", false).is_some_and(|show| show == "0" || show == "false"),
            ),
            _ => None,
        })
        .unwrap_or(false)
}

fn notes_of(file: &mut Archive, slide: &str) -> Option<String> {
    let name = slide.rsplit('/').next()?;
    let links = relationships(&part(file, &format!("{}_rels/{name}.rels", dir_of(slide)))?);
    let (_, target) = links.iter().find(|(link, _)| link == NOTES_LINK)?;
    kept_notes(body_text(&part(file, &resolve(dir_of(slide), target))?))
}

/// The text of the notes' body placeholder.
fn body_text(xml: &str) -> String {
    use quick_xml::events::Event;

    let mut out: Vec<String> = Vec::new();
    let (mut body, mut in_text) = (false, false);
    let (mut paragraphs, mut line) = (Vec::new(), String::new());
    for event in starts(xml) {
        match event {
            Event::Start(e) if e.local_name().as_ref() == "sp" => {
                body = false;
                paragraphs.clear();
            }
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "ph" => {
                body = attribute(&e, "type", false).is_some_and(|kind| kind == "body");
            }
            Event::Start(e) if e.local_name().as_ref() == "t" => in_text = true,
            Event::End(e) if e.local_name().as_ref() == "t" => in_text = false,
            Event::Empty(e) if e.local_name().as_ref() == "br" => line.push('\n'),
            Event::Text(text) if in_text => line.push_str(&text.xml10_content()),
            Event::CData(text) if in_text => line.push_str(&text.xml10_content()),
            Event::GeneralRef(entity) if in_text => {
                let resolved = match entity.resolve_char_ref() {
                    Ok(Some(c)) => Some(c.to_string()),
                    _ => quick_xml::escape::resolve_predefined_entity(&entity).map(str::to_owned),
                };
                line.push_str(&resolved.unwrap_or_default());
            }
            Event::End(e) if e.local_name().as_ref() == "p" => {
                paragraphs.push(std::mem::take(&mut line))
            }
            Event::End(e) if e.local_name().as_ref() == "sp" => {
                if body {
                    out.push(paragraphs.join("\n"));
                }
                body = false;
            }
            _ => {}
        }
    }

    out.join("\n")
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;
    use crate::canvas::deck::MAX_NOTE_CHARS;

    const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
    const SLIDE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
    const NOTES: &str =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide";

    fn zip(parts: &[(&str, String)]) -> Vec<u8> {
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in parts {
            out.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(body.as_bytes()).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    fn rels(links: &[(&str, &str, &str)]) -> String {
        let links: String = links
            .iter()
            .map(|(id, kind, target)| {
                format!(r#"<Relationship Id="{id}" Type="{kind}" Target="{target}"/>"#)
            })
            .collect();
        format!(
            r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{links}</Relationships>"#
        )
    }

    fn presentation(ids: &[&str]) -> String {
        let list: String = ids
            .iter()
            .enumerate()
            .map(|(i, id)| format!(r#"<p:sldId id="{}" r:id="{id}"/>"#, 256 + i))
            .collect();
        format!(r#"<p:presentation {NS}><p:sldIdLst>{list}</p:sldIdLst></p:presentation>"#)
    }

    fn slide(hidden: bool) -> String {
        let show = if hidden { r#" show="0""# } else { "" };
        format!(r#"<p:sld {NS}{show}><p:cSld/></p:sld>"#)
    }

    fn notes(paragraphs: &[&str]) -> String {
        let run = |text: &str| format!("<a:r><a:t>{text}</a:t></a:r>");
        let body: String = paragraphs
            .iter()
            .map(|p| {
                let runs: Vec<String> = p.split("<br>").map(run).collect();
                format!("<a:p>{}</a:p>", runs.join("<a:br/>"))
            })
            .collect();
        format!(
            r#"<p:notes {NS}><p:cSld><p:spTree>
            <p:sp><p:nvSpPr><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr></p:sp>
            <p:sp><p:nvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:txBody>{body}</p:txBody></p:sp>
            <p:sp><p:nvSpPr><p:nvPr><p:ph type="sldNum" idx="5"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>7</a:t></a:r></a:p></p:txBody></p:sp>
            </p:spTree></p:cSld></p:notes>"#
        )
    }

    fn deck() -> Vec<u8> {
        zip(&[
            (
                "ppt/presentation.xml",
                presentation(&["rId7", "rId5", "rId6"]),
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                rels(&[
                    ("rId5", SLIDE, "slides/slide2.xml"),
                    ("rId6", SLIDE, "/ppt/slides/slide3.xml"),
                    ("rId7", SLIDE, "slides/slide1.xml"),
                ]),
            ),
            ("ppt/slides/slide1.xml", slide(false)),
            ("ppt/slides/slide2.xml", slide(true)),
            ("ppt/slides/slide3.xml", slide(false)),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                rels(&[("rId1", NOTES, "../notesSlides/notesSlide1.xml")]),
            ),
            (
                "ppt/slides/_rels/slide2.xml.rels",
                rels(&[("rId1", NOTES, "../notesSlides/notesSlide2.xml")]),
            ),
            (
                "ppt/notesSlides/notesSlide1.xml",
                notes(&["First &amp; foremost", "Then <br>a break"]),
            ),
            ("ppt/notesSlides/notesSlide2.xml", notes(&["Hidden talk"])),
        ])
    }

    #[test]
    fn notes_follow_the_shown_slides_in_order() {
        assert_eq!(
            speaker_notes(&deck()),
            Some(Notes {
                shown: 2,
                notes: vec![Some("First & foremost\nThen \na break".to_string()), None],
            })
        );
    }

    #[test]
    fn long_notes_are_cut_and_blank_ones_dropped() {
        let long = "n".repeat(MAX_NOTE_CHARS + 50);
        let file = zip(&[
            ("ppt/presentation.xml", presentation(&["rId1", "rId2"])),
            (
                "ppt/_rels/presentation.xml.rels",
                rels(&[
                    ("rId1", SLIDE, "slides/slide1.xml"),
                    ("rId2", SLIDE, "slides/slide2.xml"),
                ]),
            ),
            ("ppt/slides/slide1.xml", slide(false)),
            ("ppt/slides/slide2.xml", slide(false)),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                rels(&[("rId1", NOTES, "../notesSlides/notesSlide1.xml")]),
            ),
            (
                "ppt/slides/_rels/slide2.xml.rels",
                rels(&[("rId1", NOTES, "../notesSlides/notesSlide2.xml")]),
            ),
            ("ppt/notesSlides/notesSlide1.xml", notes(&[&long])),
            ("ppt/notesSlides/notesSlide2.xml", notes(&["  "])),
        ]);
        let read = speaker_notes(&file).unwrap().notes;
        assert_eq!(read[0].as_ref().unwrap().chars().count(), MAX_NOTE_CHARS);
        assert_eq!(read[1], None);
    }

    fn slides(count: usize, repeat: bool) -> Vec<u8> {
        let ids: Vec<String> = (0..count)
            .map(|i| format!("rId{}", if repeat { 0 } else { i }))
            .collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let links: Vec<(String, String)> = (0..count)
            .map(|i| (format!("rId{i}"), format!("slides/slide{i}.xml")))
            .collect();
        let links: Vec<(&str, &str, &str)> = links
            .iter()
            .map(|(id, target)| (id.as_str(), SLIDE, target.as_str()))
            .collect();
        let mut parts = vec![
            ("ppt/presentation.xml".to_owned(), presentation(&ids)),
            ("ppt/_rels/presentation.xml.rels".to_owned(), rels(&links)),
        ];
        parts.extend((0..count).map(|i| (format!("ppt/slides/slide{i}.xml"), slide(false))));
        let parts: Vec<(&str, String)> =
            parts.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
        zip(&parts)
    }

    #[test]
    fn long_decks_count_every_shown_slide_but_keep_notes_for_the_first() {
        let read = speaker_notes(&slides(crate::canvas::deck::MAX_SLIDES + 5, false)).unwrap();
        assert_eq!(read.shown, crate::canvas::deck::MAX_SLIDES + 5);
        assert_eq!(read.notes.len(), crate::canvas::deck::MAX_SLIDES);
    }

    #[test]
    fn odd_slide_lists_have_no_notes() {
        assert_eq!(speaker_notes(&slides(MAX_ORDER + 1, false)), None);
        assert_eq!(speaker_notes(&slides(3, true)), None);
    }

    #[test]
    fn files_that_are_not_presentations_have_no_notes() {
        assert_eq!(speaker_notes(b"not a zip"), None);
        assert_eq!(
            speaker_notes(&zip(&[("word/document.xml", "<w/>".into())])),
            None
        );
    }
}
