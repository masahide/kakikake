//! Unix fallback for development. Managed keys are owner-only files without
//! DPAPI. They are neither encrypted by the OS here nor bound to the machine.

use std::ffi::OsStr;
use std::fs::File;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

use rustix::fs::{Mode, OFlags, RenameFlags, mkdirat, openat, renameat_with};
use rustix::process::geteuid;
use zeroize::Zeroizing;

use super::{Access, CryptoError, Kind, Result, Secret};

pub(super) const FORMAT: &[u8; 4] = b"KKU1";

pub(super) fn protect(data: Secret, _: &str) -> Result<Secret> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(FORMAT.len() + data.len()));
    bytes.extend_from_slice(FORMAT);
    bytes.extend_from_slice(&data);
    Ok(bytes)
}

pub(super) fn unprotect(data: Secret, _: &str) -> Result<Secret> {
    let record = data.strip_prefix(FORMAT).ok_or(CryptoError::Invalid)?;
    Ok(Zeroizing::new(record.to_vec()))
}

pub fn create_private_dir(path: &Path) -> Result<()> {
    let (parent, name) = split(path)?;
    mkdirat(&parent, name, Mode::RWXU).map_err(|_| CryptoError::Io)?;
    check_owner(&directory(&parent, name)?, true)?;
    parent.sync_all().map_err(|_| CryptoError::Io)
}

pub fn check_private_dir(path: &Path) -> Result<()> {
    let (parent, name) = split(path)?;
    check_owner(&directory(&parent, name)?, true)
}

pub(super) fn with_file<T>(
    path: &Path,
    access: Access,
    kind: Kind,
    operation: impl FnOnce(File) -> Result<T>,
) -> Result<T> {
    let (parent, name) = split(path)?;
    if kind == Kind::Managed {
        check_owner(&parent, true)?;
    }
    let flags = OFlags::NOFOLLOW
        | OFlags::CLOEXEC
        | OFlags::NONBLOCK
        | OFlags::NOCTTY
        | match access {
            Access::Read => OFlags::RDONLY,
            Access::Create => OFlags::RDWR | OFlags::CREATE | OFlags::EXCL,
        };
    // 作成中に停止したとき、正式な名前に不完全なキーを残さない。
    // 途中の専用ファイルはこの親だけで、作成時から所有者のみ読み書き可。
    let stage = if access == Access::Create {
        match rustix::fs::statat(&parent, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
            Err(rustix::io::Errno::NOENT) => (),
            _ => return Err(CryptoError::Io),
        }
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(|_| CryptoError::Io)?;
        Some(format!(".kakikake-{:032x}.tmp", u128::from_le_bytes(nonce)))
    } else {
        None
    };
    let output = stage.as_deref().map_or(name, OsStr::new);
    let fd =
        openat(&parent, output, flags, Mode::RUSR | Mode::WUSR).map_err(|_| CryptoError::Io)?;
    let file = File::from(fd);
    check_owner(&file, false)?;
    let witness = file.try_clone().map_err(|_| CryptoError::Io)?;
    let result = operation(file)?;
    if let Some(temporary) = stage {
        check_owner(&witness, false)?;
        let written = witness.metadata().map_err(|_| CryptoError::Io)?;
        let named = rustix::fs::statat(
            &parent,
            temporary.as_str(),
            rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(|_| CryptoError::Io)?;
        if named.st_dev as u64 != written.dev() || named.st_ino as u64 != written.ino() {
            return Err(CryptoError::Locked);
        }
        renameat_with(
            &parent,
            temporary.as_str(),
            &parent,
            name,
            RenameFlags::NOREPLACE,
        )
        .map_err(|_| CryptoError::Io)?;
        parent.sync_all().map_err(|_| CryptoError::Io)?;
    }
    Ok(result)
}

fn check_owner(file: &File, directory: bool) -> Result<()> {
    let meta = file.metadata().map_err(|_| CryptoError::Io)?;
    let private = if directory {
        meta.is_dir() && meta.mode() & 0o7777 == 0o700
    } else {
        meta.is_file() && meta.nlink() == 1 && matches!(meta.mode() & 0o7777, 0o400 | 0o600)
    };
    if !private || meta.uid() != geteuid().as_raw() {
        return Err(CryptoError::Locked);
    }
    Ok(())
}

fn directory(parent: &File, name: &OsStr) -> Result<File> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    openat(parent, name, flags, Mode::empty())
        .map(File::from)
        .map_err(|_| CryptoError::Io)
}

// Resolve each component against an already opened directory. A symlink in
// any position, including a concurrent replacement, cannot redirect openat.
fn split(path: &Path) -> Result<(File, &OsStr)> {
    let name = path.file_name().ok_or(CryptoError::Invalid)?;
    let mut components = path.parent().ok_or(CryptoError::Invalid)?.components();
    if components.next() != Some(Component::RootDir) {
        return Err(CryptoError::Invalid);
    }
    let mut parent = File::open("/").map_err(|_| CryptoError::Io)?;
    for part in components {
        let Component::Normal(child) = part else {
            return Err(CryptoError::Invalid);
        };
        parent = directory(&parent, child)?;
    }
    Ok((parent, name))
}
