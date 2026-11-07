//! The first `.wisbackup` format: one JSON envelope holding the whole payload
//! sealed at once. Still imported, no longer written.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use wis_core::library::backup::BACKUP_VERSION;
use wis_core::{WisError, WisResult};
use wis_secrets::MasterKey;

use super::malformed;

/// Cap on a file.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// The envelope: a versioned, passphrase-encrypted payload, its bytes in base64.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct BackupFile {
    pub(super) version: u8,
    pub(super) salt: String,
    pub(super) nonce: String,
    pub(super) ciphertext: String,
}

fn refused(message: String) -> WisError {
    WisError::InvalidInput { message }
}

/// The payload in a file's bytes, with the key `key_for` derives from its salt.
pub fn open(
    bytes: &[u8],
    key_for: impl FnOnce(&[u8]) -> WisResult<MasterKey>,
) -> WisResult<zeroize::Zeroizing<Vec<u8>>> {
    let file: BackupFile = serde_json::from_slice(bytes)
        .map_err(|err| refused(format!("not a valid .wisbackup file: {err}")))?;
    if file.version > BACKUP_VERSION {
        return Err(refused(
            "backup was made by a newer version of Wis".to_string(),
        ));
    }

    let salt = BASE64.decode(&file.salt).map_err(|_| malformed())?;
    let nonce = BASE64.decode(&file.nonce).map_err(|_| malformed())?;
    let ciphertext = BASE64.decode(&file.ciphertext).map_err(|_| malformed())?;
    let key = key_for(&salt)?;
    let blob = wis_secrets::EncryptedBlob { ciphertext, nonce };
    let plaintext = wis_secrets::decrypt(&key, &blob)
        .map_err(|_| refused("wrong passphrase, or the backup is corrupted".to_string()))?;

    Ok(zeroize::Zeroizing::new(plaintext))
}
