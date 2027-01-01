use std::fs::{File, OpenOptions};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Component, Path, Prefix};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateDirectoryW, CreateFileW, DELETE,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK, GetDriveTypeW,
    GetFileInformationByHandle, GetFileType, GetVolumeInformationByHandleW, READ_CONTROL,
};
use windows_sys::Win32::System::SystemServices::FILE_PERSISTENT_ACLS;
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};

use super::{Access, CryptoError, Kind, Result};

#[path = "acl.rs"]
mod acl;
pub(crate) use acl::check_file_owner;
#[path = "dpapi.rs"]
mod dpapi;
pub(super) use dpapi::{FORMAT, protect, unprotect};

// Windows can assign new files to the Administrators group by default.
// Set the current user as owner at creation. Never change an existing file.
pub(crate) fn create_owned_file(path: &Path) -> std::io::Result<File> {
    let name = wide(path);
    acl::with_attributes(false, |attributes| {
        // SAFETY: the NUL-terminated name and descriptor are valid for this call.
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_DELETE,
                attributes,
                CREATE_NEW,
                FILE_FLAG_OPEN_REPARSE_POINT,
                null_mut(),
            )
        };
        Ok(if handle == INVALID_HANDLE_VALUE {
            Err(std::io::Error::last_os_error())
        } else {
            // SAFETY: transfer ownership of the newly created handle exactly once.
            Ok(unsafe { File::from_raw_handle(handle) })
        })
    })
    .map_err(|_| std::io::Error::other("file owner unavailable"))?
}

pub fn create_private_dir(path: &Path) -> Result<()> {
    let _parents = pin_parents(path, false)?;
    let name = wide(path);
    acl::with_attributes(true, |attributes| {
        // SAFETY: name is NUL terminated and the ACL lives through this call.
        if unsafe { CreateDirectoryW(name.as_ptr(), attributes) } == 0 {
            return Err(CryptoError::Io);
        }
        Ok(())
    })?;
    check_private_dir(path)
}

pub fn check_private_dir(path: &Path) -> Result<()> {
    let _parents = pin_parents(path, false)?;
    directory(path, true).map(drop)
}

pub(super) fn with_file<T>(
    path: &Path,
    access: Access,
    kind: Kind,
    operation: impl FnOnce(File) -> Result<T>,
) -> Result<T> {
    let _parents = pin_parents(path, kind == Kind::Managed)?;
    let recovery_output = access == Access::Create && kind == Kind::Recovery;
    let file = match access {
        Access::Read => OpenOptions::new()
            .read(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|_| CryptoError::Io)?,
        Access::Create => {
            let name = wide(path);
            acl::with_attributes(false, |attributes| {
                // SAFETY: the NUL terminated name and owner-only descriptor live
                // through CreateFileW. File takes sole ownership of a new handle.
                let handle = unsafe {
                    CreateFileW(
                        name.as_ptr(),
                        GENERIC_READ | GENERIC_WRITE | if recovery_output { DELETE } else { 0 },
                        0,
                        attributes,
                        CREATE_NEW,
                        FILE_FLAG_OPEN_REPARSE_POINT
                            | if recovery_output {
                                FILE_FLAG_DELETE_ON_CLOSE
                            } else {
                                0
                            },
                        null_mut(),
                    )
                };
                if handle == INVALID_HANDLE_VALUE {
                    return Err(CryptoError::Io);
                }
                // SAFETY: the successful CreateFileW handle has no other owner.
                Ok(unsafe { File::from_raw_handle(handle) })
            })?
        }
    };
    check_type(&file, false)?;
    acl::check(&file, false)?;
    if recovery_output {
        // キーファイルの書き込み中でプロセスが終了しても、正式名に途中の内容を残さない。
        let result = operation(file.try_clone().map_err(|_| CryptoError::Io)?)?;
        super::super::fs::keep_output(&file).map_err(|_| CryptoError::Io)?;
        Ok(result)
    } else {
        operation(file)
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

// Accept drive paths and their canonical \\?\C:\... form only. Reject device
// aliases and alternate data streams before opening any part of the path.
fn validate(path: &Path) -> Result<u8> {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(CryptoError::Invalid);
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return Err(CryptoError::Invalid);
    };
    if parts.next() != Some(Component::RootDir) || path.file_name().is_none() {
        return Err(CryptoError::Invalid);
    }
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(CryptoError::Invalid);
        };
        let name = name.to_str().ok_or(CryptoError::Invalid)?;
        let base = name
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        if name.ends_with(['.', ' '])
            || name
                .chars()
                .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
            || matches!(
                base.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            || ["COM", "LPT"].iter().any(|prefix| {
                base.strip_prefix(prefix)
                    .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
            })
        {
            return Err(CryptoError::Invalid);
        }
    }
    Ok(letter)
}

fn pin_parents(path: &Path, private_parent: bool) -> Result<Vec<File>> {
    let drive = validate(path)?;
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    // SAFETY: root is exactly a NUL-terminated drive root.
    if !matches!(
        unsafe { GetDriveTypeW(root.as_ptr()) },
        DRIVE_FIXED | DRIVE_REMOVABLE
    ) {
        return Err(CryptoError::Invalid);
    }
    let parent = path.parent().ok_or(CryptoError::Invalid)?;
    let mut held = Vec::new();
    // No FILE_SHARE_DELETE. Every ancestor stays pinned until the operation ends.
    for ancestor in parent.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let dir = directory(ancestor, private_parent && ancestor == parent)?;
        if held.is_empty() {
            check_volume(&dir)?;
        }
        held.push(dir);
    }
    Ok(held)
}

fn directory(path: &Path, private: bool) -> Result<File> {
    let dir = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | if private { READ_CONTROL } else { 0 })
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .map_err(|_| CryptoError::Io)?;
    check_type(&dir, true)?;
    if private {
        acl::check(&dir, true)?;
    }
    Ok(dir)
}

fn check_type(file: &File, directory: bool) -> Result<()> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is borrowed from file and info is a valid output buffer.
    unsafe {
        if GetFileType(file.as_raw_handle()) != FILE_TYPE_DISK
            || GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0
        {
            return Err(CryptoError::Io);
        }
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
    {
        return Err(CryptoError::Invalid);
    }
    Ok(())
}

fn check_volume(dir: &File) -> Result<()> {
    let mut flags = 0;
    let mut name = [0u16; 32];
    // SAFETY: the root handle, flags and name buffer live for the duration of the call.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            dir.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    let ntfs = name
        .into_iter()
        .take_while(|&c| c != 0)
        .eq("NTFS".encode_utf16());
    if ok == 0 || flags & FILE_PERSISTENT_ACLS == 0 || !ntfs {
        return Err(CryptoError::Locked);
    }
    Ok(())
}
