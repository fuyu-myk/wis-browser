//! Canvas images in a backup: one record per image, its preview beside it,
//! written after the payload and read back into each restored workspace whose
//! canvases name it.

use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};

use wis_core::canvas::image::{
    is_image_id, ImageBytes, IMAGE_ID_LEN, MAX_IMAGE_BYTES, MAX_PREVIEW_BYTES,
};
use wis_core::library::backup::WorkspaceCanvases;
use wis_core::{WisResult, WorkspaceId};

use crate::canvas::images::{image_id, named_ids};
use crate::data::backup::file::{Kind, Reader, Writer};

const HEAD: usize = IMAGE_ID_LEN + 4;
pub const MAX_RECORD: usize = HEAD + MAX_IMAGE_BYTES + MAX_PREVIEW_BYTES;

type Stored = (ImageBytes, Option<ImageBytes>);

/// Each image the canvases name, with the workspaces whose canvases name it.
pub fn named_by(sets: &[WorkspaceCanvases]) -> BTreeMap<String, Vec<WorkspaceId>> {
    let mut named: BTreeMap<String, Vec<WorkspaceId>> = BTreeMap::new();
    for set in sets {
        let mut ids = HashSet::new();
        for canvas in &set.canvases {
            named_ids(&canvas.doc, &mut ids);
        }
        for id in ids {
            named.entry(id).or_default().push(set.workspace);
        }
    }
    named
}

/// The id, the image's length, the image, then its preview.
pub fn encode(id: &str, full: &[u8], preview: Option<&[u8]>) -> Vec<u8> {
    let preview = preview.unwrap_or_default();
    let len = u32::try_from(full.len()).unwrap_or(u32::MAX);
    let mut record = Vec::with_capacity(id.len() + 4 + full.len() + preview.len());
    record.extend_from_slice(id.as_bytes());
    record.extend_from_slice(&len.to_le_bytes());
    record.extend_from_slice(full);
    record.extend_from_slice(preview);
    record
}

/// A record's image, only when its bytes are what its id names.
pub fn decode(mut record: Vec<u8>) -> Option<(String, ImageBytes, Option<ImageBytes>)> {
    if record.len() < HEAD {
        return None;
    }

    let id = std::str::from_utf8(&record[..IMAGE_ID_LEN])
        .ok()
        .filter(|id| is_image_id(id))?
        .to_owned();
    let len = u32::from_le_bytes(record[IMAGE_ID_LEN..HEAD].try_into().ok()?) as usize;
    let end = HEAD.checked_add(len).filter(|end| *end <= record.len())?;
    let preview = record.split_off(end);
    record.drain(..HEAD);

    let full =
        ImageBytes::read(record, MAX_IMAGE_BYTES).filter(|full| image_id(&full.bytes) == id)?;
    let preview = (!preview.is_empty())
        .then(|| ImageBytes::read(preview, MAX_PREVIEW_BYTES))
        .flatten();

    Some((id, full, preview))
}

/// One record per image, from the first workspace holding it whole; returns
/// how many went in.
pub fn write_images<W: Write>(
    writer: &mut Writer<W>,
    named: &BTreeMap<String, Vec<WorkspaceId>>,
    read: impl Fn(WorkspaceId, &str) -> Option<Stored>,
) -> WisResult<usize> {
    let mut written = 0;
    for (id, workspaces) in named {
        let whole = |(full, _): &Stored| image_id(&full.bytes) == *id;
        let Some((full, preview)) = workspaces
            .iter()
            .find_map(|workspace| read(*workspace, id).filter(whole))
        else {
            continue;
        };
        let preview = preview.as_ref().map(|small| small.bytes.as_slice());
        writer.record(Kind::Image, &encode(id, &full.bytes, preview))?;
        written += 1;
    }
    Ok(written)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Restored {
    pub added: usize,
    pub incomplete: bool,
}

/// Keeps each image a restored canvas names, once, for all the workspaces
/// naming it, up to the end record; a broken or cut-off record ends the
/// reading, keeping what arrived.
pub fn read_images<R: Read>(
    records: &mut Reader<R>,
    named: &BTreeMap<String, Vec<WorkspaceId>>,
    mut put: impl FnMut(&[WorkspaceId], &str, &ImageBytes, Option<&ImageBytes>) -> WisResult<()>,
) -> Restored {
    let mut restored = Restored::default();
    let mut seen = HashSet::new();
    loop {
        let record = match records.next(MAX_RECORD) {
            Ok(Some((Kind::Image, record))) => record,
            Ok(None) => return restored,
            Ok(Some((kind, _))) => {
                log::warn!("a backup holds a {kind:?} record among its images");
                restored.incomplete = true;
                return restored;
            }
            Err(err) => {
                log::warn!("reading a backup's images: {err}");
                restored.incomplete = true;
                return restored;
            }
        };
        let Some((id, workspaces)) = record
            .get(..IMAGE_ID_LEN)
            .and_then(|id| std::str::from_utf8(id).ok())
            .and_then(|id| named.get_key_value(id))
        else {
            continue;
        };
        if seen.contains(id) {
            continue;
        }

        let Some((_, full, preview)) = decode(record) else {
            restored.incomplete = true;
            continue;
        };
        seen.insert(id);

        match put(workspaces, id, &full, preview.as_ref()) {
            Ok(()) => restored.added += 1,
            Err(err) => {
                log::warn!("restoring a canvas image: {err}");
                restored.incomplete = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::images::image_id;
    use crate::data::backup::file::{Reader, Writer, MAGIC};
    use std::collections::HashMap;
    use wis_core::canvas::image::ImageType;
    use wis_core::library::backup::CanvasBackup;
    use wis_core::CanvasId;
    use wis_secrets::password_vault::Cost;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\none";
    const OTHER: &[u8] = b"\x89PNG\r\n\x1a\ntwo";
    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1];

    fn bytes(raw: &[u8]) -> ImageBytes {
        ImageBytes::read(raw.to_vec(), 100).unwrap()
    }

    fn set(workspace: WorkspaceId, ids: &[&str]) -> WorkspaceCanvases {
        let cards: Vec<String> = ids
            .iter()
            .map(|id| format!(r#"{{"image":{{"id":"{id}"}}}}"#))
            .collect();
        WorkspaceCanvases {
            workspace,
            canvases: vec![CanvasBackup {
                id: CanvasId::new(),
                name: "Plans".into(),
                doc: format!(r#"{{"cards":[{}]}}"#, cards.join(",")),
                created_at: 1,
                updated_at: 2,
            }],
        }
    }

    fn key() -> wis_secrets::MasterKey {
        zeroize::Zeroizing::new([5; 32])
    }

    fn reader(bytes: &[u8]) -> Reader<&[u8]> {
        let mut input = &bytes[MAGIC.len()..];
        let (cost, salt) = crate::data::backup::file::read_header(&mut input).unwrap();
        Reader::new(input, key(), cost, salt)
    }

    #[test]
    fn a_record_carries_an_image_and_its_preview() {
        let id = image_id(PNG);
        let record = encode(&id, PNG, Some(JPEG));
        assert_eq!(
            decode(record),
            Some((id.clone(), bytes(PNG), Some(bytes(JPEG))))
        );
        assert_eq!(decode(encode(&id, PNG, None)), Some((id, bytes(PNG), None)));
    }

    #[test]
    fn a_record_whose_image_is_not_what_its_id_names_is_dropped() {
        let id = image_id(PNG);
        assert_eq!(decode(encode(&id, OTHER, None)), None);
        assert_eq!(decode(encode(&image_id(b"<svg/>"), b"<svg/>", None)), None);
        assert_eq!(decode(encode("not an id", PNG, None)), None);
        let mut short = encode(&id, PNG, None);
        short.truncate(40);
        assert_eq!(decode(short), None);
        let preview = decode(encode(&id, PNG, Some(b"<svg/>"))).unwrap();
        assert_eq!(
            preview.2, None,
            "a bad preview is left behind, the image kept"
        );
    }

    #[test]
    fn named_images_list_the_workspaces_that_use_them() {
        let (a, b) = (WorkspaceId::new(), WorkspaceId::new());
        let (one, two) = (image_id(PNG), image_id(OTHER));
        let named = named_by(&[set(a, &[&one, &two]), set(b, &[&one])]);
        assert_eq!(named.get(&one), Some(&vec![a, b]));
        assert_eq!(named.get(&two), Some(&vec![a]));
        assert_eq!(named.len(), 2);
    }

    #[test]
    fn images_go_out_once_and_come_back_into_each_workspace_that_names_them() {
        let (old_a, old_b) = (WorkspaceId::new(), WorkspaceId::new());
        let (one, two, gone) = (image_id(PNG), image_id(OTHER), image_id(b"missing"));
        let stored = HashMap::from([
            ((old_a, one.clone()), (bytes(PNG), Some(bytes(JPEG)))),
            ((old_b, one.clone()), (bytes(PNG), Some(bytes(JPEG)))),
            ((old_b, two.clone()), (bytes(OTHER), None)),
        ]);
        let exported = named_by(&[set(old_a, &[&one, &gone]), set(old_b, &[&one, &two])]);
        let mut writer = Writer::new(Vec::new(), key(), Cost::DEFAULT, [1; 16]).unwrap();
        writer.record(Kind::Payload, b"{}").unwrap();
        let written = write_images(&mut writer, &exported, |ws, id| {
            stored.get(&(ws, id.to_owned())).cloned()
        })
        .unwrap();
        assert_eq!(written, 2, "each image once, a missing one left out");
        let file = writer.finish().unwrap();

        let (new_a, new_b) = (WorkspaceId::new(), WorkspaceId::new());
        let wanted = named_by(&[set(new_a, &[&one]), set(new_b, &[&one])]);
        let mut records = reader(&file);
        assert_eq!(records.next(64).unwrap().unwrap().0, Kind::Payload);
        let mut kept = Vec::new();
        let restored = read_images(&mut records, &wanted, |into, id, full, preview| {
            kept.push((
                into.to_vec(),
                id.to_owned(),
                full.kind,
                preview.map(|p| p.kind),
            ));
            Ok(())
        });
        assert_eq!(
            restored,
            Restored {
                added: 1,
                incomplete: false
            }
        );
        assert_eq!(
            kept,
            vec![(
                vec![new_a, new_b],
                one,
                ImageType::Png,
                Some(ImageType::Jpeg)
            )],
            "kept once for every workspace naming it; an image none names is not"
        );
    }

    #[test]
    fn an_image_sent_twice_is_kept_once() {
        let ws = WorkspaceId::new();
        let id = image_id(PNG);
        let named = named_by(&[set(ws, &[&id])]);
        let mut writer = Writer::new(Vec::new(), key(), Cost::DEFAULT, [1; 16]).unwrap();
        for _ in 0..2 {
            writer.record(Kind::Image, &encode(&id, PNG, None)).unwrap();
        }
        let file = writer.finish().unwrap();
        let mut puts = 0;
        let restored = read_images(&mut reader(&file), &named, |_, _, _, _| {
            puts += 1;
            Ok(())
        });
        assert_eq!((restored.added, puts), (1, 1));
    }

    #[test]
    fn a_cut_off_image_section_keeps_what_arrived_and_says_so() {
        let ws = WorkspaceId::new();
        let (one, two) = (image_id(PNG), image_id(OTHER));
        let named = named_by(&[set(ws, &[&one, &two])]);
        let stored = HashMap::from([(one.clone(), bytes(PNG)), (two.clone(), bytes(OTHER))]);
        let mut writer = Writer::new(Vec::new(), key(), Cost::DEFAULT, [1; 16]).unwrap();
        write_images(&mut writer, &named, |_, id| {
            Some((stored[id].clone(), None))
        })
        .unwrap();
        let file = writer.finish().unwrap();

        let mut records = reader(&file[..file.len() - 40]);
        let mut kept = 0;
        let restored = read_images(&mut records, &named, |_, _, _, _| {
            kept += 1;
            Ok(())
        });
        assert_eq!(
            restored,
            Restored {
                added: 1,
                incomplete: true
            }
        );
        assert_eq!(kept, 1);
    }
}
