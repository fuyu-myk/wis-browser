//! The `.wisbackup` container: a header, then records each sealed on its own
//! under the passphrase key, so images travel one at a time.
//!
//! Layout: `WISBACK`, a format byte, the payload's version, the Argon2id cost
//! and the salt, then records of a kind byte, a nonce, a little-endian length
//! and the ciphertext. Each record's associated data is the header, its index
//! and its kind, so a record that is changed, moved, dropped or taken from
//! another backup does not open, and an end record shows nothing was cut off.

use std::io::{ErrorKind, Read, Write};

use wis_core::library::backup::BACKUP_VERSION;
use wis_core::{WisError, WisResult};
use wis_secrets::password_vault::{Cost, COST_LEN};
use wis_secrets::{EncryptedBlob, MasterKey, BACKUP_SALT_LEN as SALT_LEN};

pub const MAGIC: &[u8; 7] = b"WISBACK";
const FORMAT: u8 = 2;
const HEADER_LEN: usize = MAGIC.len() + 2 + COST_LEN + SALT_LEN;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Payload = 1,
    Image = 2,
    End = 3,
}

impl Kind {
    fn from_byte(byte: u8) -> Option<Self> {
        [Self::Payload, Self::Image, Self::End]
            .into_iter()
            .find(|kind| *kind as u8 == byte)
    }
}

fn refused(message: &str) -> WisError {
    WisError::InvalidInput {
        message: message.into(),
    }
}

fn malformed() -> WisError {
    refused("the backup file is malformed")
}

fn too_large() -> WisError {
    refused("the backup is too large to restore")
}

fn read_failed(err: std::io::Error) -> WisError {
    if err.kind() == ErrorKind::UnexpectedEof {
        refused("the backup ends early")
    } else {
        refused(&format!("read the backup: {err}"))
    }
}

fn write_failed(err: std::io::Error) -> WisError {
    WisError::PersistenceFailed {
        reason: format!("write the backup: {err}"),
    }
}

fn header(cost: Cost, salt: &[u8; SALT_LEN]) -> [u8; HEADER_LEN] {
    let mut header = [0; HEADER_LEN];
    let at = MAGIC.len() + 2;
    header[..MAGIC.len()].copy_from_slice(MAGIC);
    header[MAGIC.len()] = FORMAT;
    header[MAGIC.len() + 1] = BACKUP_VERSION;
    header[at..at + COST_LEN].copy_from_slice(&cost.to_be_bytes());
    header[at + COST_LEN..].copy_from_slice(salt);
    header
}

fn next_index(index: u32) -> WisResult<u32> {
    index.checked_add(1).ok_or_else(malformed)
}

fn sealed_with(header: &[u8; HEADER_LEN], index: u32, kind: Kind) -> Vec<u8> {
    let mut aad = Vec::with_capacity(HEADER_LEN + 5);
    aad.extend_from_slice(header);
    aad.extend_from_slice(&index.to_le_bytes());
    aad.push(kind as u8);
    aad
}

/// The rest of the header, once the caller has read the magic: what the
/// passphrase key is derived with. A cost past the vault's bound is refused
/// before any work.
pub fn read_header(input: &mut impl Read) -> WisResult<(Cost, [u8; SALT_LEN])> {
    let mut versions = [0; 2];
    input.read_exact(&mut versions).map_err(read_failed)?;

    let [format, payload] = versions;
    if format > FORMAT || payload > BACKUP_VERSION {
        return Err(refused("backup was made by a newer version of Wis"));
    }
    if format != FORMAT {
        return Err(malformed());
    }

    let mut cost = [0; COST_LEN];
    input.read_exact(&mut cost).map_err(read_failed)?;

    let cost = Cost::from_be_bytes(cost).ok_or_else(malformed)?;
    let mut salt = [0; SALT_LEN];
    input.read_exact(&mut salt).map_err(read_failed)?;

    Ok((cost, salt))
}

pub struct Writer<W> {
    out: W,
    key: MasterKey,
    header: [u8; HEADER_LEN],
    index: u32,
}

impl<W: Write> Writer<W> {
    pub fn new(mut out: W, key: MasterKey, cost: Cost, salt: [u8; SALT_LEN]) -> WisResult<Self> {
        let header = header(cost, &salt);
        out.write_all(&header).map_err(write_failed)?;
        Ok(Self {
            out,
            key,
            header,
            index: 0,
        })
    }

    pub fn record(&mut self, kind: Kind, plaintext: &[u8]) -> WisResult<()> {
        let aad = sealed_with(&self.header, self.index, kind);
        let blob = wis_secrets::encrypt_for(&self.key, plaintext, &aad)
            .map_err(|_| refused("encryption failed"))?;
        let len = u32::try_from(blob.ciphertext.len()).map_err(|_| too_large())?;
        self.out
            .write_all(&[kind as u8])
            .and_then(|()| self.out.write_all(&blob.nonce))
            .and_then(|()| self.out.write_all(&len.to_le_bytes()))
            .and_then(|()| self.out.write_all(&blob.ciphertext))
            .map_err(write_failed)?;
        self.index = next_index(self.index)?;
        Ok(())
    }

    /// Writes the end record and hands back the output, flushed.
    pub fn finish(mut self) -> WisResult<W> {
        self.record(Kind::End, &[])?;
        self.out.flush().map_err(write_failed)?;
        Ok(self.out)
    }
}

pub struct Reader<R> {
    input: R,
    key: MasterKey,
    header: [u8; HEADER_LEN],
    index: u32,
    ended: bool,
}

impl<R: Read> Reader<R> {
    pub fn new(input: R, key: MasterKey, cost: Cost, salt: [u8; SALT_LEN]) -> Self {
        Self {
            input,
            key,
            header: header(cost, &salt),
            index: 0,
            ended: false,
        }
    }

    /// The next record, refused when its plaintext would pass `max` bytes;
    /// `None` after the end record.
    pub fn next(&mut self, max: usize) -> WisResult<Option<(Kind, Vec<u8>)>> {
        if self.ended {
            return Ok(None);
        }

        let mut head = [0; 1 + NONCE_LEN + 4];
        self.input.read_exact(&mut head).map_err(read_failed)?;

        let kind = Kind::from_byte(head[0]).ok_or_else(malformed)?;
        let len = u32::from_le_bytes(head[1 + NONCE_LEN..].try_into().expect("four bytes"));
        let len = usize::try_from(len).map_err(|_| too_large())?;
        if len < TAG_LEN {
            return Err(malformed());
        }
        if len - TAG_LEN > max {
            return Err(too_large());
        }

        let mut ciphertext = vec![0; len];
        self.input
            .read_exact(&mut ciphertext)
            .map_err(read_failed)?;
        let blob = EncryptedBlob {
            ciphertext,
            nonce: head[1..1 + NONCE_LEN].to_vec(),
        };
        let aad = sealed_with(&self.header, self.index, kind);
        let plaintext = wis_secrets::decrypt_for(&self.key, &blob, &aad)
            .map_err(|_| refused("wrong passphrase, or the backup is corrupted"))?;
        self.index = next_index(self.index)?;

        if kind == Kind::End {
            self.ended = true;
            return Ok(None);
        }

        Ok(Some((kind, plaintext)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7; 32];
    const SALT: [u8; SALT_LEN] = [3; SALT_LEN];
    const COST: Cost = Cost::DEFAULT;

    fn key() -> wis_secrets::MasterKey {
        zeroize::Zeroizing::new(KEY)
    }

    fn written(records: &[(Kind, &[u8])]) -> Vec<u8> {
        let mut writer = Writer::new(Vec::new(), key(), COST, SALT).unwrap();
        for (kind, plaintext) in records {
            writer.record(*kind, plaintext).unwrap();
        }
        writer.finish().unwrap()
    }

    fn reader(bytes: &[u8]) -> Reader<&[u8]> {
        let mut input = bytes;
        let mut magic = [0; MAGIC.len()];
        std::io::Read::read_exact(&mut input, &mut magic).unwrap();
        assert_eq!(&magic, MAGIC);
        let (cost, salt) = read_header(&mut input).unwrap();
        assert_eq!(cost, COST);
        Reader::new(input, key(), cost, salt)
    }

    fn all(bytes: &[u8]) -> WisResult<Vec<(Kind, Vec<u8>)>> {
        let mut reader = reader(bytes);
        let mut out = Vec::new();
        while let Some(record) = reader.next(64)? {
            out.push(record);
        }
        Ok(out)
    }

    /// Where each record starts, after the header.
    fn starts(bytes: &[u8]) -> Vec<usize> {
        let mut at = HEADER_LEN;
        let mut starts = Vec::new();
        while at < bytes.len() {
            starts.push(at);
            let len = u32::from_le_bytes(bytes[at + 13..at + 17].try_into().unwrap());
            at += 17 + len as usize;
        }
        starts
    }

    fn message(result: WisResult<impl std::fmt::Debug>) -> String {
        match result {
            Err(WisError::InvalidInput { message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn records_come_back_in_order_until_the_end() {
        let bytes = written(&[
            (Kind::Payload, b"{}"),
            (Kind::Image, b"one"),
            (Kind::Image, b""),
        ]);
        assert!(bytes.starts_with(MAGIC));
        assert_eq!(
            all(&bytes).unwrap(),
            vec![
                (Kind::Payload, b"{}".to_vec()),
                (Kind::Image, b"one".to_vec()),
                (Kind::Image, Vec::new()),
            ]
        );
    }

    #[test]
    fn another_key_opens_nothing() {
        let bytes = written(&[(Kind::Payload, b"{}")]);
        let mut input = &bytes[MAGIC.len()..];
        let (cost, salt) = read_header(&mut input).unwrap();
        let mut other = Reader::new(input, zeroize::Zeroizing::new([8; 32]), cost, salt);
        assert_eq!(
            message(other.next(64)),
            "wrong passphrase, or the backup is corrupted"
        );
    }

    #[test]
    fn a_changed_byte_is_refused() {
        let mut bytes = written(&[(Kind::Payload, b"{}"), (Kind::Image, b"one")]);
        let last = starts(&bytes)[1] - 1;
        bytes[last] ^= 1;
        assert_eq!(
            message(all(&bytes)),
            "wrong passphrase, or the backup is corrupted"
        );
    }

    #[test]
    fn records_moved_or_dropped_are_refused() {
        let bytes = written(&[
            (Kind::Payload, b"{}"),
            (Kind::Image, b"one"),
            (Kind::Image, b"two"),
        ]);
        let at = starts(&bytes);
        let (one, two) = (&bytes[at[1]..at[2]], &bytes[at[2]..at[3]]);
        let swapped = [&bytes[..at[1]], two, one, &bytes[at[3]..]].concat();
        assert!(all(&swapped).is_err());
        let dropped = [&bytes[..at[1]], &bytes[at[2]..]].concat();
        assert!(all(&dropped).is_err());
    }

    #[test]
    fn a_backup_cut_short_says_so_after_what_arrived() {
        let bytes = written(&[(Kind::Payload, b"{}"), (Kind::Image, b"one")]);
        let at = starts(&bytes);
        let cut = &bytes[..at[2]];
        let mut reader = reader(cut);
        assert_eq!(reader.next(64).unwrap().unwrap().0, Kind::Payload);
        assert_eq!(reader.next(64).unwrap().unwrap().1, b"one");
        assert_eq!(message(reader.next(64)), "the backup ends early");
        assert_eq!(message(all(&cut[..cut.len() - 3])), "the backup ends early");
    }

    #[test]
    fn a_record_longer_than_its_limit_is_refused_before_it_is_read() {
        let mut bytes = written(&[(Kind::Payload, &[0; 65])]);
        assert_eq!(message(all(&bytes)), "the backup is too large to restore");
        let at = starts(&bytes)[0];
        bytes[at + 13..at + 17].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(message(all(&bytes)), "the backup is too large to restore");
    }

    #[test]
    fn a_newer_format_is_named_as_such() {
        let mut bytes = written(&[(Kind::Payload, b"{}")]);
        bytes[MAGIC.len()] += 1;
        let mut input = &bytes[MAGIC.len()..];
        assert_eq!(
            message(read_header(&mut input)),
            "backup was made by a newer version of Wis"
        );
    }

    #[test]
    fn a_newer_payload_is_named_as_such() {
        let mut bytes = written(&[(Kind::Payload, b"{}")]);
        bytes[MAGIC.len() + 1] += 1;
        let mut input = &bytes[MAGIC.len()..];
        assert_eq!(
            message(read_header(&mut input)),
            "backup was made by a newer version of Wis"
        );
    }

    #[test]
    fn a_header_asking_for_too_much_work_is_refused_before_any() {
        let mut bytes = written(&[(Kind::Payload, b"{}")]);
        let cost = MAGIC.len() + 2;
        bytes[cost..cost + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        let mut input = &bytes[MAGIC.len()..];
        assert_eq!(
            message(read_header(&mut input)),
            "the backup file is malformed"
        );
    }

    #[test]
    fn an_unknown_kind_is_refused() {
        let mut bytes = written(&[(Kind::Payload, b"{}")]);
        bytes[HEADER_LEN] = 9;
        assert_eq!(message(all(&bytes)), "the backup file is malformed");
    }
}
