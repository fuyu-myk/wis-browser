//! Slide pictures written beside the page. The renderer points each picture
//! at the copy written here instead of Quick Look's.

use std::collections::HashMap;

use super::notes::Archive;
use super::pptx::Node;

/// Bytes of one picture.
const MAX_PICTURE: u64 = 64 * 1024 * 1024;
/// Bytes of pictures one deck writes.
const DECK_PICTURES: u64 = 256 * 1024 * 1024;
/// Picture parts whose copy is remembered for the slides sharing them.
const MAX_KNOWN: usize = 1_000;

/// A picture's copy beside the page: its name, and its size in pixels when
/// its header gives one.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Written {
    pub name: String,
    pub size: Option<[u32; 2]>,
}

/// Writes a file beside the page by name.
pub(super) type Put<'a> = &'a mut dyn FnMut(&str, &[u8]) -> bool;

/// A deck's pictures as copies beside the page, by part name.
pub(super) struct Pictures<'a> {
    known: HashMap<String, Option<Written>>,
    most_known: usize,
    written: usize,
    room: u64,
    put: Put<'a>,
}

impl<'a> Pictures<'a> {
    pub fn new(put: Put<'a>) -> Self {
        Self::with_limits(put, DECK_PICTURES, MAX_KNOWN)
    }

    #[cfg(test)]
    fn with_room(put: Put<'a>, room: u64) -> Self {
        Self::with_limits(put, room, MAX_KNOWN)
    }

    fn with_limits(put: Put<'a>, room: u64, most_known: usize) -> Self {
        Self {
            known: HashMap::new(),
            most_known,
            written: 0,
            room,
            put,
        }
    }

    /// The name of the copy of the picture a `p:pic` shows or a shape is
    /// filled with, through the part's relationships `rels`. `None` for a
    /// picture with effects on it, or is not a PNG, JPEG or GIF.
    pub fn of(
        &mut self,
        file: &mut Archive,
        shape: &Node,
        rels: &HashMap<String, String>,
    ) -> Option<Written> {
        let part = rels.get(plain_picture(shape)?)?;
        if let Some(known) = self.known.get(part) {
            return known.clone();
        }
        if self.known.len() >= self.most_known {
            return None;
        }
        let name = self.copy(file, part);
        self.known.insert(part.clone(), name.clone());
        name
    }

    /// Tells a picture by its first bytes, then reads the rest within what
    /// is left of the deck's room, whatever size the archive claims for the
    /// part, and writes it.
    fn copy(&mut self, file: &mut Archive, part: &str) -> Option<Written> {
        use std::io::Read;

        let most = MAX_PICTURE.min(self.room);
        let mut entry = file.by_name(part).ok()?;
        let mut bytes = Vec::new();
        (&mut entry).take(8).read_to_end(&mut bytes).ok()?;

        let head = bytes.len() as u64;
        self.room = self.room.saturating_sub(head);
        let kind = kind(&bytes)?;
        entry
            .take(most.saturating_sub(head) + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        let size = bytes.len() as u64;
        self.room = self.room.saturating_sub(size - head);
        if size > most {
            return None;
        }

        self.written += 1;
        let name = format!("w{}.{kind}", self.written);
        let size = match kind {
            "png" => super::layers::png_size(&bytes),
            "jpg" => super::jpeg_size(&bytes),
            _ => gif_size(&bytes),
        };

        (self.put)(&name, &bytes).then(|| Written {
            name,
            size: size.map(|(w, h)| [w, h]),
        })
    }
}

/// The relationship id of the picture a `p:pic` shows or a shape is filled
/// with, when nothing changes how it looks and no drawing stands behind it.
fn plain_picture(shape: &Node) -> Option<&str> {
    let fill = match shape.name.as_str() {
        "pic" => shape.kid("blipFill"),
        "sp" => shape.kid("spPr").and_then(|p| p.kid("blipFill")),
        _ => None,
    }?;
    let blip = fill.kid("blip")?;
    let plain = blip.kids.iter().all(|k| k.name == "extLst")
        && blip.first(&|n| n.name == "svgBlip").is_none();
    plain.then(|| blip.attr("embed"))?
}

fn gif_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let w = u16::from_le_bytes(bytes.get(6..8)?.try_into().ok()?);
    let h = u16::from_le_bytes(bytes.get(8..10)?.try_into().ok()?);
    Some((u32::from(w), u32::from(h)))
}

/// A picture's kind by its first bytes.
fn kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::pptx::tree;
    use super::*;

    fn archive(parts: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;

        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in parts {
            out.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(body).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    fn shape(xml: &str) -> Node {
        tree(&format!(
            r#"<w xmlns:p="p" xmlns:a="a" xmlns:r="r">{xml}</w>"#
        ))
        .unwrap()
        .kids
        .remove(0)
        .kids
        .remove(0)
    }

    const PIC: &str = r#"<p:pic><p:nvPicPr><p:cNvPr id="2" name="P"/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"><a:extLst><a:ext uri="x"/></a:extLst></a:blip><a:stretch/></p:blipFill><p:spPr/></p:pic>"#;
    const FILLED: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="S"/></p:nvSpPr><p:spPr><a:blipFill><a:blip r:embed="rId3"/></a:blipFill></p:spPr></p:sp>"#;
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";
    const JPEG: &[u8] = b"\xff\xd8\xffrest";

    fn rels() -> HashMap<String, String> {
        HashMap::from([
            ("rId2".to_owned(), "ppt/media/image1.png".to_owned()),
            ("rId3".to_owned(), "ppt/media/image2.jpeg".to_owned()),
        ])
    }

    #[test]
    fn a_picture_and_a_picture_filled_shape_are_written_once_each() {
        let bytes = archive(&[
            ("ppt/media/image1.png", PNG),
            ("ppt/media/image2.jpeg", JPEG),
        ]);
        let mut file = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
        let mut written: Vec<(String, Vec<u8>)> = Vec::new();
        let mut put = |name: &str, body: &[u8]| {
            written.push((name.to_owned(), body.to_vec()));
            true
        };
        let mut pictures = Pictures::new(&mut put);
        assert_eq!(
            pictures.of(&mut file, &shape(PIC), &rels()).map(|w| w.name),
            Some("w1.png".to_owned())
        );
        assert_eq!(
            pictures
                .of(&mut file, &shape(FILLED), &rels())
                .map(|w| w.name),
            Some("w2.jpg".to_owned())
        );
        assert_eq!(
            pictures.of(&mut file, &shape(PIC), &rels()).map(|w| w.name),
            Some("w1.png".to_owned())
        );
        let plain = r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name="S"/></p:nvSpPr><p:spPr/></p:sp>"#;
        assert_eq!(pictures.of(&mut file, &shape(plain), &rels()), None);
        drop(pictures);
        assert_eq!(
            written,
            vec![
                ("w1.png".to_owned(), PNG.to_vec()),
                ("w2.jpg".to_owned(), JPEG.to_vec())
            ]
        );
    }

    #[test]
    fn what_the_page_cannot_show_as_it_is_is_left_to_quick_look() {
        let bytes = archive(&[
            ("ppt/media/image1.png", b"<svg/>"),
            ("ppt/media/image2.jpeg", JPEG),
        ]);
        let mut file = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
        let mut put = |_: &str, _: &[u8]| true;
        let mut pictures = Pictures::new(&mut put);
        assert_eq!(
            pictures.of(&mut file, &shape(PIC), &rels()),
            None,
            "not a PNG inside"
        );
        let recoloured = FILLED.replace(
            r#"r:embed="rId3"/>"#,
            r#"r:embed="rId3"><a:grayscl/></a:blip>"#,
        );
        assert_eq!(pictures.of(&mut file, &shape(&recoloured), &rels()), None);
        assert_eq!(pictures.of(&mut file, &shape(PIC), &HashMap::new()), None);
        let mut refused = |_: &str, _: &[u8]| false;
        let mut failing = Pictures::new(&mut refused);
        assert_eq!(failing.of(&mut file, &shape(FILLED), &rels()), None);
    }

    #[test]
    fn a_deck_writes_only_so_many_bytes_of_pictures() {
        let bytes = archive(&[
            ("ppt/media/image1.png", PNG),
            ("ppt/media/image2.jpeg", JPEG),
        ]);
        let mut file = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
        let mut put = |_: &str, _: &[u8]| true;
        let mut pictures = Pictures::with_room(&mut put, PNG.len() as u64 + 2);
        assert!(pictures.of(&mut file, &shape(PIC), &rels()).is_some());
        assert_eq!(pictures.of(&mut file, &shape(FILLED), &rels()), None);

        let odd = archive(&[
            ("ppt/media/image1.png", b"not a picture"),
            ("ppt/media/image2.jpeg", JPEG),
        ]);
        let mut file = zip::ZipArchive::new(std::io::Cursor::new(&odd[..])).unwrap();
        let mut put = |_: &str, _: &[u8]| true;
        // Telling a part is no picture reads only its first bytes, and those count.
        let mut pictures = Pictures::with_room(&mut put, 8 + JPEG.len() as u64);
        assert_eq!(pictures.of(&mut file, &shape(PIC), &rels()), None);
        assert!(pictures.of(&mut file, &shape(FILLED), &rels()).is_some());
        let mut file = zip::ZipArchive::new(std::io::Cursor::new(&odd[..])).unwrap();
        let mut put = |_: &str, _: &[u8]| true;
        let mut pictures = Pictures::with_room(&mut put, 7 + JPEG.len() as u64);
        assert_eq!(pictures.of(&mut file, &shape(PIC), &rels()), None);
        assert_eq!(pictures.of(&mut file, &shape(FILLED), &rels()), None);
    }

    #[test]
    fn a_copy_knows_its_size_from_its_header() {
        let png = [
            &b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR"[..],
            &640u32.to_be_bytes(),
            &480u32.to_be_bytes(),
        ]
        .concat();
        let gif = [&b"GIF89a"[..], &32u16.to_le_bytes(), &16u16.to_le_bytes()].concat();
        let bytes = archive(&[
            ("ppt/media/image1.png", &png),
            ("ppt/media/image2.jpeg", &gif),
        ]);
        let mut file = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
        let mut put = |_: &str, _: &[u8]| true;
        let mut pictures = Pictures::new(&mut put);
        assert_eq!(
            pictures
                .of(&mut file, &shape(PIC), &rels())
                .and_then(|w| w.size),
            Some([640, 480])
        );
        let gif_copy = pictures.of(&mut file, &shape(FILLED), &rels()).unwrap();
        assert_eq!(
            (gif_copy.name.as_str(), gif_copy.size),
            ("w2.gif", Some([32, 16]))
        );
    }

    #[test]
    fn an_icon_drawn_from_svg_is_left_to_quick_look() {
        let bytes = archive(&[("ppt/media/image1.png", PNG)]);
        let mut file = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
        let mut put = |_: &str, _: &[u8]| true;
        let mut pictures = Pictures::new(&mut put);
        let icon = PIC.replace(
            r#"<a:ext uri="x"/>"#,
            r#"<a:ext uri="y"><asvg:svgBlip xmlns:asvg="s" r:embed="rId9"/></a:ext>"#,
        );
        assert_eq!(pictures.of(&mut file, &shape(&icon), &rels()), None);
    }

    #[test]
    fn past_so_many_parts_no_more_are_copied() {
        let bytes = archive(&[
            ("ppt/media/image1.png", PNG),
            ("ppt/media/image2.jpeg", JPEG),
        ]);
        let mut file = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
        let mut put = |_: &str, _: &[u8]| true;
        let mut pictures = Pictures::with_limits(&mut put, DECK_PICTURES, 1);
        assert_eq!(
            pictures.of(&mut file, &shape(PIC), &rels()).map(|w| w.name),
            Some("w1.png".to_owned())
        );
        assert_eq!(
            pictures.of(&mut file, &shape(PIC), &rels()).map(|w| w.name),
            Some("w1.png".to_owned())
        );
        assert_eq!(pictures.of(&mut file, &shape(FILLED), &rels()), None);
    }
}
