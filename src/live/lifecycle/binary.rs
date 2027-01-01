//! The installer runs from a verified download. Never run the existing file to identify it.
use super::*;
use semver::Version;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};

const RELEASE: &str = match option_env!("KAKIKAKE_RELEASE") {
    Some(version) => version,
    None => "v0.0.0-dev",
};
const PREFIX: &str = "\0kakikake-cli-v1:";

// Keep an identifier in the executable image, including signed macOS builds.
// No receipt, binary append or execution of an unknown file is required.
static MARKER: [u8; 96] = {
    let mut bytes = [0; 96];
    let mut pos = 0;
    while pos < PREFIX.len() {
        bytes[pos] = PREFIX.as_bytes()[pos];
        pos += 1;
    }
    let mut i = 0;
    while i < RELEASE.len() {
        bytes[pos + i] = RELEASE.as_bytes()[i];
        i += 1;
    }
    bytes
};

pub(super) fn version() -> &'static str {
    let bytes = std::hint::black_box(&MARKER);
    std::str::from_utf8(&bytes[PREFIX.len()..PREFIX.len() + RELEASE.len()]).unwrap()
}

pub(super) fn destination(create: bool) -> Result<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(Error::NeedInput)?;
    let mut dir = super::super::fs::root(&home)?;
    for segment in [".local", "bin"] {
        dir.push(segment);
        if create && !dir.try_exists()? {
            fs::create_dir(&dir)?;
        }
        dir = super::super::fs::root(&dir)?;
    }
    Ok(dir.join(format!("kakikake{}", std::env::consts::EXE_SUFFIX)))
}

#[cfg(unix)]
fn identity(file: &File) -> Result<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(Error::Locked);
    }
    Ok(format!("{}:{}", meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn identity(file: &File) -> Result<String> {
    super::super::crypto::check_file_owner(file).map_err(|_| Error::Conflict)?;
    Ok(super::super::fs::executable_id(file)?)
}

fn open(path: &Path, deleting: bool) -> Result<File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(Error::Conflict);
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ,
        };
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        if deleting {
            options.access_mode(FILE_GENERIC_READ | DELETE);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let _ = deleting;
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    Ok(options.open(path)?)
}

fn identify(bytes: &[u8]) -> Result<Version> {
    let magic: &[u8] = if cfg!(windows) {
        b"MZ"
    } else if cfg!(target_os = "macos") {
        b"\xcf\xfa\xed\xfe"
    } else {
        b"\x7fELF"
    };
    if !bytes.starts_with(magic) {
        return Err(Error::Conflict);
    }
    let re = regex::bytes::Regex::new(r"(?-u)\x00kakikake-cli-v1:v([0-9a-z.-]{5,63})\x00").unwrap();
    let caps = re.captures(bytes).ok_or(Error::Conflict)?;
    let version = std::str::from_utf8(&caps[1]).map_err(|_| Error::Conflict)?;
    Version::parse(version).map_err(|_| Error::Conflict)
}

#[derive(PartialEq, Eq)]
pub(super) struct Binary {
    id: String,
    pub version: Version,
    pub hash: String,
}

fn read_binary(file: File) -> Result<Vec<u8>> {
    const MAX: u64 = 256 * 1024 * 1024;
    if file.metadata()?.len() > MAX {
        return Err(Error::Conflict);
    }
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX {
        return Err(Error::Conflict);
    }
    Ok(bytes)
}

// Only read the already running download. The install target and its replacement
// must independently pass the stricter owner and link checks in Binary::inspect.
pub(super) fn download_version(source: &Path, expected: &str) -> Result<Version> {
    let bytes = read_binary(open(source, false)?)?;
    let found = identify(&bytes)?;
    if super::super::model::digest(&bytes) != expected
        || found.to_string() != version().trim_start_matches('v')
    {
        return Err(Error::Corrupt);
    }
    Ok(found)
}

impl Binary {
    pub fn inspect(path: &Path) -> Result<Self> {
        let file = open(path, false)?;
        let id = identity(&file)?;
        let bytes = read_binary(file)?;
        Ok(Self {
            id,
            version: identify(&bytes)?,
            hash: super::super::model::digest(&bytes),
        })
    }

    pub fn check(&self, path: &Path) -> Result<()> {
        if Self::inspect(path)? != *self {
            return Err(Error::Stale);
        }
        Ok(())
    }

    pub fn delete(&self, path: &Path) -> Result<Option<PathBuf>> {
        self.check(path)?;
        let file = open(path, true)?;
        if identity(&file)? != self.id {
            return Err(Error::Stale);
        }
        #[cfg(unix)]
        {
            fs::remove_file(path)?;
            Ok(None)
        }
        #[cfg(windows)]
        super::windows::defer_remove(&file, path, &self.hash).map(Some)
    }
}

pub(super) fn stage(source: &Path, dest: &Path, expected: &str) -> Result<tempfile::NamedTempFile> {
    let dir = dest.parent().ok_or(Error::Invalid)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix(".kakikake-");
    #[cfg(windows)]
    let mut stage = builder.make_in(dir, super::super::crypto::create_owned_file)?;
    #[cfg(not(windows))]
    let mut stage = builder.tempfile_in(dir)?;
    std::io::copy(&mut File::open(source)?, &mut stage)?;
    stage.flush()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        stage
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    stage.as_file().sync_all()?;
    if Binary::inspect(stage.path())?.hash != expected {
        return Err(Error::Corrupt);
    }
    Ok(stage)
}
