//! Writing a backup file and opening one of either format.

use std::collections::BTreeMap;
use std::io::{BufReader, BufWriter, Read as _};
use std::path::Path;

use wis_core::canvas::image::ImageBytes;
use wis_core::{WisError, WisResult, WorkspaceId};
use wis_secrets::password_vault::Cost;
use wis_secrets::{MasterKey, BACKUP_SALT_LEN};

use super::{file, images, legacy, malformed};
use crate::system::held_files;

/// Cap on the payload record.
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;

fn key_failed(_: wis_secrets::VaultError) -> WisError {
    WisError::InvalidInput {
        message: "key derivation failed".to_string(),
    }
}

/// The current format's key, at the cost its header names.
pub(super) fn costly_key(passphrase: &str, salt: &[u8], cost: Cost) -> WisResult<MasterKey> {
    wis_secrets::password_vault::derive(passphrase, salt, cost).map_err(key_failed)
}

/// The key for `cost` from a current-format header, or as the first format
/// derived it.
pub(super) fn passphrase_key(
    passphrase: &str,
    cost: Option<Cost>,
    salt: &[u8],
) -> WisResult<MasterKey> {
    match cost {
        Some(cost) => costly_key(passphrase, salt, cost),
        None => wis_secrets::derive_passphrase_key(passphrase, salt).map_err(key_failed),
    }
}

/// Blocking: the payload record, then the images it names, through a
/// temporary file beside `path` that replaces it once whole.
pub(super) fn write_backup(
    path: &Path,
    key: MasterKey,
    cost: Cost,
    salt: [u8; BACKUP_SALT_LEN],
    payload: &[u8],
    named: &BTreeMap<String, Vec<WorkspaceId>>,
    read: impl Fn(WorkspaceId, &str) -> Option<(ImageBytes, Option<ImageBytes>)>,
) -> WisResult<()> {
    let failed = |err: std::io::Error| WisError::PersistenceFailed {
        reason: format!("write {}: {err}", path.display()),
    };
    let mut name = path
        .file_name()
        .ok_or_else(|| failed(std::io::ErrorKind::InvalidInput.into()))?
        .to_os_string();
    name.push(format!(".{}.part", uuid::Uuid::new_v4().simple()));
    let partial = path.with_file_name(name);

    let written = std::fs::File::create_new(&partial)
        .map_err(failed)
        .and_then(|out| {
            let mut writer = file::Writer::new(BufWriter::new(out), key, cost, salt)?;
            writer.record(file::Kind::Payload, payload)?;
            let written = images::write_images(&mut writer, named, read)?;
            if written < named.len() {
                let missing = named.len() - written;
                log::warn!("left {missing} unreadable canvas images out of a backup");
            }
            let out = writer
                .finish()?
                .into_inner()
                .map_err(|err| failed(err.into_error()))?;
            out.sync_all().map_err(failed)
        })
        .and_then(|()| held_files::rename(&partial, path).map_err(failed));
    if written.is_err() {
        let _ = held_files::remove(&partial);
    }

    written
}

/// The payload, and for the current format the records after it.
pub(super) type Opened = (
    zeroize::Zeroizing<Vec<u8>>,
    Option<file::Reader<BufReader<std::fs::File>>>,
);

/// Blocking: opens either format, with the key `key_for` derives from the
/// header's cost (none for the first format) and salt.
pub(super) fn open_backup(
    path: &Path,
    key_for: impl Fn(Option<Cost>, &[u8]) -> WisResult<MasterKey>,
) -> WisResult<Opened> {
    let failed = |err: std::io::Error| WisError::InvalidInput {
        message: format!("read {}: {err}", path.display()),
    };
    let mut input = BufReader::new(std::fs::File::open(path).map_err(failed)?);
    let mut start = Vec::with_capacity(file::MAGIC.len());
    (&mut input)
        .take(file::MAGIC.len() as u64)
        .read_to_end(&mut start)
        .map_err(failed)?;
    if start == file::MAGIC {
        let (cost, salt) = file::read_header(&mut input)?;
        let mut records = file::Reader::new(input, key_for(Some(cost), &salt)?, cost, salt);
        return match records.next(MAX_PAYLOAD_BYTES)? {
            Some((file::Kind::Payload, payload)) => {
                Ok((zeroize::Zeroizing::new(payload), Some(records)))
            }
            _ => Err(malformed()),
        };
    }

    let size = input
        .get_ref()
        .metadata()
        .map(|m| m.len())
        .unwrap_or(u64::MAX);
    if size > legacy::MAX_FILE_BYTES {
        return Err(WisError::InvalidInput {
            message: "backup file is too large".to_string(),
        });
    }

    let mut bytes = start;
    input
        .take(legacy::MAX_FILE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(failed)?;

    let payload = legacy::open(&bytes, |salt| key_for(None, salt))?;
    Ok((payload, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::images::image_id;

    const KEY: [u8; 32] = [9; 32];
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\npicture";

    fn key_for(_cost: Option<Cost>, _salt: &[u8]) -> WisResult<wis_secrets::MasterKey> {
        Ok(zeroize::Zeroizing::new(KEY))
    }

    fn base64(bytes: &[u8]) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("wis-backup-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_backup_carries_its_payload_then_its_images() {
        let scratch = Scratch::new();
        let path = scratch.0.join("Wis Backup.wisbackup");
        std::fs::write(&path, b"an older backup").unwrap();
        let (ws, id) = (WorkspaceId::new(), image_id(PNG));
        let named = BTreeMap::from([(id.clone(), vec![ws])]);
        let picture = || ImageBytes::read(PNG.to_vec(), 100);
        let salt = [4; wis_secrets::BACKUP_SALT_LEN];
        write_backup(
            &path,
            key_for(None, &salt).unwrap(),
            Cost::DEFAULT,
            salt,
            b"{}",
            &named,
            |_, _| picture().map(|full| (full, None)),
        )
        .unwrap();
        let left: Vec<_> = std::fs::read_dir(&scratch.0).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "the temporary file became the backup");

        let (payload, records) = open_backup(&path, |cost, salt| {
            assert_eq!(cost, Some(Cost::DEFAULT), "the cost travels in the header");
            key_for(cost, salt)
        })
        .unwrap();
        assert_eq!(payload.as_slice(), b"{}");
        let mut kept = Vec::new();
        let restored = images::read_images(&mut records.unwrap(), &named, |w, i, full, _| {
            kept.push((w.to_vec(), i.to_owned(), full.clone()));
            Ok(())
        });
        assert_eq!(restored.added, 1);
        assert_eq!(kept, vec![(vec![ws], id, picture().unwrap())]);
    }

    #[test]
    fn stored_images_come_back_once_into_every_restored_workspace() {
        let scratch = Scratch::new();
        let store = crate::canvas::images::test_store();
        let (old, one, two) = (WorkspaceId::new(), WorkspaceId::new(), WorkspaceId::new());
        let full = ImageBytes::read(PNG.to_vec(), 100).unwrap();
        let preview = ImageBytes::read(vec![0xFF, 0xD8, 0xFF, 0xE0], 100).unwrap();
        let id = image_id(PNG);
        crate::canvas::images::restore(&[old], &id, &full, Some(&preview)).unwrap();

        let path = scratch.0.join("images.wisbackup");
        let salt = [2; wis_secrets::BACKUP_SALT_LEN];
        let out = BTreeMap::from([(id.clone(), vec![old])]);
        let read = crate::canvas::images::backed_up;
        let key = key_for(None, &salt).unwrap();
        write_backup(&path, key, Cost::DEFAULT, salt, b"{}", &out, read).unwrap();
        let (_, records) = open_backup(&path, key_for).unwrap();
        let back = BTreeMap::from([(id.clone(), vec![one, two])]);
        let restored =
            images::read_images(&mut records.unwrap(), &back, crate::canvas::images::restore);

        assert_eq!(restored.added, 1);
        for ws in [one, two] {
            assert_eq!(
                crate::canvas::images::backed_up(ws, &id),
                Some((full.clone(), Some(preview.clone())))
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let inode = |ws: WorkspaceId| {
                let dir = store.join(ws.as_uuid().to_string());
                std::fs::metadata(dir.join(&id)).unwrap().ino()
            };
            assert_eq!(
                inode(one),
                inode(two),
                "one copy on disk, however many name it"
            );
        }
        for ws in [old, one, two] {
            let _ = std::fs::remove_dir_all(store.join(ws.as_uuid().to_string()));
        }
    }

    #[test]
    fn a_backup_in_the_first_format_still_opens() {
        let scratch = Scratch::new();
        let path = scratch.0.join("old.wisbackup");
        let key = key_for(None, &[]).unwrap();
        let blob = wis_secrets::encrypt(&key, b"{\"settings\":null}").unwrap();
        let file = legacy::BackupFile {
            version: wis_core::library::backup::BACKUP_VERSION,
            salt: base64(&[1; wis_secrets::BACKUP_SALT_LEN]),
            nonce: base64(&blob.nonce),
            ciphertext: base64(&blob.ciphertext),
        };
        std::fs::write(&path, serde_json::to_string_pretty(&file).unwrap()).unwrap();
        let (payload, records) = open_backup(&path, |cost, salt| {
            assert_eq!(cost, None, "the first format derives as it always did");
            key_for(cost, salt)
        })
        .unwrap();
        assert_eq!(payload.as_slice(), b"{\"settings\":null}");
        assert!(records.is_none());
    }

    #[test]
    fn a_file_that_is_neither_format_is_refused() {
        let scratch = Scratch::new();
        let path = scratch.0.join("notes.wisbackup");
        std::fs::write(&path, b"hello").unwrap();
        assert!(open_backup(&path, key_for).is_err());
    }
}
