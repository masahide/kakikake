use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_LOCAL_MACHINE, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    CryptUnprotectData,
};
use zeroize::{Zeroize, Zeroizing};

use super::super::{CryptoError, MAX_KEY_FILE, Result, Secret};

pub(crate) const FORMAT: &[u8; 4] = b"KKD1";

// User DPAPI alone can follow a roaming profile. The inner layer binds the
// record to the machine. The outer layer always requires the current user.
pub(crate) fn protect(mut data: Secret, context: &str) -> Result<Secret> {
    let mut machine = dpapi(&mut data, context, Some(CRYPTPROTECT_LOCAL_MACHINE))?;
    let user = dpapi(&mut machine, context, Some(0))?;
    let mut bytes = Zeroizing::new(Vec::with_capacity(FORMAT.len() + 4 + user.len()));
    bytes.extend_from_slice(FORMAT);
    bytes.extend_from_slice(&(user.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&user);
    Ok(bytes)
}

pub(crate) fn unprotect(mut data: Secret, context: &str) -> Result<Secret> {
    if !data.starts_with(FORMAT)
        || data.len() <= 8
        || data[4..8] != ((data.len() - 8) as u32).to_be_bytes()
    {
        return Err(CryptoError::Invalid);
    }
    let mut machine = dpapi(&mut data[8..], context, None)?;
    dpapi(&mut machine, context, None)
}

fn blob(bytes: &mut [u8]) -> Result<CRYPT_INTEGER_BLOB> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| CryptoError::Invalid)?,
        pbData: bytes.as_mut_ptr(),
    })
}

fn dpapi(bytes: &mut [u8], context: &str, encrypt: Option<u32>) -> Result<Secret> {
    let input = blob(bytes)?;
    let mut binding = context.as_bytes().to_vec();
    let entropy = blob(&mut binding)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input and entropy borrow live byte slices of the reported sizes.
    // No UI, descriptions, prompts or other optional allocations are requested.
    let ok = unsafe {
        match encrypt {
            Some(flags) => CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN | flags,
                &mut output,
            ),
            None => CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            ),
        }
    };
    if ok == 0 || output.pbData.is_null() {
        return Err(CryptoError::Locked);
    }
    // SAFETY: DPAPI returned a LocalAlloc buffer of cbData bytes. Copy to a
    // zeroizing allocation, wipe the original and free it before returning.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = if bytes.is_empty() || bytes.len() > MAX_KEY_FILE {
            Err(CryptoError::Invalid)
        } else {
            Ok(Zeroizing::new(bytes.to_vec()))
        };
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        result
    }
}
