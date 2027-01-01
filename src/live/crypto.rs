//! Versioned AES-GCM envelopes and separate storage for machine and recovery keys.
//! The caller chooses independent keys, limits their use and keeps recovery files
//! outside the managed directory, watched folders and synchronization targets.

use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::Path;

use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::AeadInPlace};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

#[cfg(unix)]
#[path = "crypto/unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "crypto/windows.rs"]
mod platform;

#[cfg(windows)]
pub(crate) use platform::{check_file_owner, create_owned_file};
pub use platform::{check_private_dir, create_private_dir};

const ENVELOPE: &[u8; 4] = b"KKG1";
const RECOVERY: &[u8; 4] = b"KKR1";
const KEY_LEN: usize = 32;
const VAULT_LEN: usize = 32;
const DIGEST_LEN: usize = 32;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const MAX_KEY_FILE: usize = 16 * 1024;

#[derive(Debug)]
pub enum CryptoError {
    Invalid,
    Io,
    Locked,
}

type Result<T> = std::result::Result<T, CryptoError>;
type Secret = Zeroizing<Vec<u8>>;

#[derive(PartialEq, Eq)]
enum Kind {
    Managed,
    Recovery,
}

#[derive(PartialEq, Eq)]
enum Access {
    Create,
    Read,
}

// Moving a Key moves only the allocation handle. Never derive Debug or Serialize.
pub struct Key(Secret);

impl Key {
    pub fn generate() -> Result<Self> {
        let mut key = Zeroizing::new(vec![0; KEY_LEN]);
        getrandom::fill(&mut key).map_err(|_| CryptoError::Locked)?;
        Ok(Self(key))
    }

    fn cipher(&self) -> Result<Aes256Gcm> {
        Aes256Gcm::new_from_slice(&self.0).map_err(|_| CryptoError::Invalid)
    }

    /// KKG1 | 96-bit nonce | ciphertext | 128-bit authentication tag.
    pub fn seal(&self, context: &[&str], plain: &[u8]) -> Result<Vec<u8>> {
        let aad = associated_data(context)?;
        let mut nonce = [0; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| CryptoError::Locked)?;
        let mut result = Zeroizing::new(Vec::with_capacity(
            ENVELOPE.len() + NONCE_LEN + plain.len() + TAG_LEN,
        ));
        result.extend_from_slice(ENVELOPE);
        result.extend_from_slice(&nonce);
        let start = result.len();
        result.extend_from_slice(plain);
        let tag = self
            .cipher()?
            .encrypt_in_place_detached((&nonce).into(), &aad, &mut result[start..])
            .map_err(|_| CryptoError::Invalid)?;
        result.extend_from_slice(&tag);
        Ok(std::mem::take(&mut *result))
    }

    pub fn open(&self, context: &[&str], cipher: &[u8]) -> Result<Vec<u8>> {
        let body = cipher
            .strip_prefix(ENVELOPE)
            .filter(|body| body.len() >= NONCE_LEN + TAG_LEN)
            .ok_or(CryptoError::Invalid)?;
        let (nonce, ciphertext) = body.split_at(NONCE_LEN);
        let mut plain = Zeroizing::new(ciphertext.to_vec());
        self.cipher()?
            .decrypt_in_place(
                Nonce::from_slice(nonce),
                &associated_data(context)?,
                &mut *plain,
            )
            .map_err(|_| CryptoError::Invalid)?;
        Ok(std::mem::take(&mut *plain))
    }

    /// Create only under an existing owner-only management directory.
    pub fn protect(&self, path: &Path, context: &str) -> Result<()> {
        let data = self.record(platform::FORMAT, context)?;
        let protected = platform::protect(data, context)?;
        write_key(path, Kind::Managed, &protected)
    }

    pub fn load(path: &Path, context: &str) -> Result<Self> {
        let protected = read_key(path, Kind::Managed)?;
        let data = platform::unprotect(protected, context)?;
        Self::from_record(&data, platform::FORMAT, context)
    }

    /// Plaintext recovery file. Only the Vault key may be exported by the caller.
    pub fn export(&self, path: &Path, vault: &str) -> Result<()> {
        write_key(path, Kind::Recovery, &self.recovery_bytes(vault)?)
    }

    // ファイルと 1Password Document は同じ形式。外部に渡す間だけメモリに保持する。
    pub(super) fn recovery_bytes(&self, vault: &str) -> Result<Secret> {
        validate_vault(vault)?;
        let data = self.record(RECOVERY, vault)?;
        let mut bytes = Zeroizing::new(Vec::with_capacity(RECOVERY.len() + VAULT_LEN + data.len()));
        bytes.extend_from_slice(RECOVERY);
        bytes.extend_from_slice(vault.as_bytes());
        bytes.extend_from_slice(&data);
        Ok(bytes)
    }

    pub fn import(path: &Path) -> Result<(String, Self)> {
        let data = read_key(path, Kind::Recovery)?;
        Self::from_recovery(&data)
    }

    pub(super) fn from_recovery(data: &[u8]) -> Result<(String, Self)> {
        let body = data
            .strip_prefix(RECOVERY)
            .filter(|body| body.len() == VAULT_LEN + KEY_LEN + DIGEST_LEN)
            .ok_or(CryptoError::Invalid)?;
        let (id, record) = body.split_at(VAULT_LEN);
        let vault = std::str::from_utf8(id).map_err(|_| CryptoError::Invalid)?;
        validate_vault(vault)?;
        Ok((
            vault.to_owned(),
            Self::from_record(record, RECOVERY, vault)?,
        ))
    }

    // The checksum detects accidental corruption, including a mistyped Vault ID.
    // The recipient must still authenticate the sync head before using its data.
    fn record(&self, format: &[u8], context: &str) -> Result<Secret> {
        let mut data = Zeroizing::new(Vec::with_capacity(KEY_LEN + DIGEST_LEN));
        data.extend_from_slice(&self.0);
        data.extend_from_slice(&checksum(format, context, &self.0)?);
        Ok(data)
    }

    fn from_record(data: &[u8], format: &[u8], context: &str) -> Result<Self> {
        if data.len() != KEY_LEN + DIGEST_LEN {
            return Err(CryptoError::Invalid);
        }
        let (key, digest) = data.split_at(KEY_LEN);
        if digest != checksum(format, context, key)? {
            return Err(CryptoError::Invalid);
        }
        Ok(Self(Zeroizing::new(key.to_vec())))
    }
}

fn checksum(format: &[u8], context: &str, key: &[u8]) -> Result<[u8; DIGEST_LEN]> {
    if context.is_empty() {
        return Err(CryptoError::Invalid);
    }
    Ok(Sha256::new()
        .chain_update(format)
        .chain_update(context)
        .chain_update(key)
        .finalize()
        .into())
}

fn validate_vault(vault: &str) -> Result<()> {
    if vault.len() != VAULT_LEN
        || !vault
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(CryptoError::Invalid);
    }
    Ok(())
}

// KKG1 | u32be field count | (u32be byte length | UTF-8 field)*.
fn associated_data(context: &[&str]) -> Result<Vec<u8>> {
    if context.is_empty() {
        return Err(CryptoError::Invalid);
    }
    let length = |n: usize| {
        u32::try_from(n)
            .map(u32::to_be_bytes)
            .map_err(|_| CryptoError::Invalid)
    };
    let mut aad = ENVELOPE.to_vec();
    aad.extend_from_slice(&length(context.len())?);
    for field in context {
        aad.extend_from_slice(&length(field.len())?);
        aad.extend_from_slice(field.as_bytes());
    }
    Ok(aad)
}

fn read_key(path: &Path, kind: Kind) -> Result<Secret> {
    platform::with_file(path, Access::Read, kind, |mut file| read_bytes(&mut file))
}

fn read_bytes(file: &mut File) -> Result<Secret> {
    let len = file.metadata().map_err(|_| CryptoError::Io)?.len();
    if len == 0 || len > MAX_KEY_FILE as u64 {
        return Err(CryptoError::Invalid);
    }
    let mut data = Zeroizing::new(vec![0; len as usize]);
    file.read_exact(&mut data).map_err(|_| CryptoError::Io)?;
    let mut extra = [0];
    let more = file.read(&mut extra).map_err(|_| CryptoError::Io)?;
    extra.zeroize();
    if more != 0 {
        return Err(CryptoError::Invalid);
    }
    Ok(data)
}

fn write_key(path: &Path, kind: Kind, bytes: &[u8]) -> Result<()> {
    if bytes.is_empty() || bytes.len() > MAX_KEY_FILE {
        return Err(CryptoError::Invalid);
    }
    platform::with_file(path, Access::Create, kind, |mut file| {
        let result = file
            .write_all(bytes)
            .and_then(|_| file.sync_all())
            .and_then(|_| file.rewind())
            .map_err(|_| CryptoError::Io)
            .and_then(|_| read_bytes(&mut file));
        if matches!(result, Ok(ref copy) if copy.as_slice() == bytes) {
            return Ok(());
        }
        // Never delete by path after failure. The name could have been replaced.
        let _ = file.set_len(0).and_then(|_| file.sync_all());
        Err(CryptoError::Io)
    })
}

#[cfg(test)]
#[path = "crypto/tests.rs"]
mod tests;
