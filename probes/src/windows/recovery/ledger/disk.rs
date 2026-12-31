use crate::{
    cli,
    files::{check_path, digest, file_info, reparse},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant, SystemTime},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx,
};

#[derive(Default, Clone, PartialEq, Eq)]
pub struct Disk {
    pub data: Option<Vec<u8>>,
    pub id: Option<(u64, u128, SystemTime)>,
    pub modified: Option<SystemTime>,
}
impl Disk {
    pub fn number(&self) -> Result<String> {
        let (volume, number, _) = self.id.context("missing file number")?;
        Ok(digest(format!("{volume:016x}:{number:032x}")))
    }
    pub fn birth(&self) -> Result<SystemTime> {
        Ok(self.id.context("missing file")?.2)
    }
}

pub fn lock(path: &Path, exclusive: bool) -> Result<File> {
    check_path(path, false)?;
    let mut options = File::options();
    options
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    if exclusive {
        options.share_mode(0);
    }
    Ok(options.open(path)?)
}

pub fn disk(path: &Path, held: Option<&File>) -> Result<Disk> {
    check_path(path.parent().unwrap(), true)?;
    let owned;
    let mut f = if let Some(file) = held {
        file
    } else {
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Disk::default()),
            Err(e) => return Err(e.into()),
            Ok(meta) => ensure!(meta.is_file() && !reparse(&meta), "unexpected file"),
        }
        owned = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        &owned
    };
    let meta = f.metadata()?;
    ensure!(
        meta.len() <= 4096 && !reparse(&meta) && file_info(f)?.nNumberOfLinks == 1,
        "unexpected test file"
    );
    let mut info = FILE_ID_INFO::default();
    // Query the very handle used to read the file, including for exclusive locks.
    if unsafe {
        GetFileInformationByHandleEx(
            f.as_raw_handle(),
            FileIdInfo,
            (&raw mut info).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    let number = u128::from_le_bytes(info.FileId.Identifier);
    ensure!(number != 0, "missing file ID");
    let mut data = vec![];
    f.rewind()?;
    f.take(4097).read_to_end(&mut data)?;
    ensure!(data.len() as u64 == meta.len(), "file length changed");
    Ok(Disk {
        data: Some(data),
        id: Some((info.VolumeSerialNumber, number, meta.created()?)),
        modified: Some(meta.modified()?),
    })
}

/// The marker is outside the vault and written atomically by our child.
/// Always reap this handle, including when the marker was not observed.
pub fn stop(cmd: &mut Command, dir: &Path, payload: &[u8], stage: &str) -> Result<()> {
    let marker = dir.join("marker");
    ensure!(!marker.try_exists()?, "old marker");
    let mut child = cli::spawn(cmd.env("LAB_STOP", stage), true)?;
    let result = (|| -> Result<()> {
        child
            .stdin
            .take()
            .context("child input")?
            .write_all(payload)?;
        let start = Instant::now();
        loop {
            ensure!(child.try_wait()?.is_none(), "child exited before marker");
            ensure!(start.elapsed() < Duration::from_secs(30), "marker timeout");
            match fs::read(&marker) {
                Ok(value) => {
                    check_path(&marker, false)?;
                    ensure!(value == stage.as_bytes(), "wrong marker");
                    break;
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                    ) =>
                {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(e) => return Err(e.into()),
            }
        }
        ensure!(child.try_wait()?.is_none(), "child exited at marker");
        child.kill()?;
        let output = cli::collect(&mut child, &[], 10)?;
        if output.status.code() != Some(1) || !output.stdout.is_empty() || !output.stderr.is_empty()
        {
            bail!("unexpected stop or response");
        }
        Ok(())
    })();
    cli::terminate(&mut child)?;
    result
}
