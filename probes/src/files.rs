use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

pub fn digest(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = fs::File::create_new(path).with_context(|| path.display().to_string())?;
    file.write_all(bytes)?;
    file.flush()?;
    drop(file);
    ensure!(
        fs::read(path)? == bytes,
        "write failed for {}",
        path.display()
    );
    Ok(())
}

#[cfg(windows)]
pub fn reparse(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
        != 0
}

#[cfg(unix)]
pub fn reparse(meta: &fs::Metadata) -> bool {
    meta.is_symlink()
}

#[cfg(windows)]
pub fn file_info(
    file: &fs::File,
) -> Result<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandle;
    let mut info = Default::default();
    // The handle remains open throughout the call and info is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(info)
}

pub fn check_path(path: &Path, directory: bool) -> Result<()> {
    let meta = path
        .symlink_metadata()
        .with_context(|| path.display().to_string())?;
    ensure!(!reparse(&meta), "unexpected link: {}", path.display());
    if directory {
        ensure!(meta.is_dir(), "expected directory: {}", path.display());
    } else {
        ensure!(meta.is_file(), "expected regular file: {}", path.display());
        #[cfg(windows)]
        let links = file_info(&fs::File::open(path)?)?.nNumberOfLinks;
        #[cfg(unix)]
        let links = std::os::unix::fs::MetadataExt::nlink(&meta);
        ensure!(
            links == 1,
            "expected regular file without links: {}",
            path.display()
        );
    }
    Ok(())
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    check_path(path, false)?;
    Ok(fs::read(path)?)
}

pub fn names(dir: &Path) -> Result<std::collections::BTreeSet<String>> {
    fs::read_dir(dir)?
        .map(|p| {
            p?.file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid file name"))
        })
        .collect()
}
