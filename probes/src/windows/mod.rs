mod contention;
mod editor;
mod manual;
pub mod recovery;

pub use contention::Contention;
pub use editor::Editor;
pub use manual::manual;

use crate::{
    cli::{self, Cli},
    files::{digest, read, write_new},
    release::windows_executable,
};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::{
    fs::{self, File},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

#[derive(clap::Args)]
pub struct Archive {
    archive: PathBuf,
    #[arg(long)]
    sha256: String,
}
impl Archive {
    fn binary(&self) -> Result<Vec<u8>> {
        let bytes = read(&self.archive)?;
        ensure!(
            digest(&bytes).eq_ignore_ascii_case(&self.sha256),
            "archive SHA-256"
        );
        windows_executable(&bytes)
    }
    fn extract(&self, base: &Path) -> Result<PathBuf> {
        let path = base.join("kakikake.exe");
        let data = self.binary()?;
        write_new(&path, &data)?;
        println!("exe SHA-256 {}", digest(&data));
        Ok(path)
    }
}

/// OPEN_EXISTING. Never truncate a working copy before the editor has a handle.
fn open_writer(path: &Path) -> std::io::Result<File> {
    fs::OpenOptions::new()
        .write(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

fn query(pc: &Cli, args: &[&str], require_partial: bool) -> Result<(Value, bool)> {
    let result = cli::run(&mut pc.command(args, false), &[], pc.timeout)?;
    let partial = result.status.code() == Some(8);
    let doc = cli::json(result, if partial { 8 } else { 0 }, args[0])?;
    ensure!(!require_partial || partial, "expected partial_result");
    if partial {
        ensure!(
            doc["error"]["code"] == "partial_result",
            "unreported partial result"
        );
    } else {
        ensure!(doc["error"].is_null(), "unexpected error");
    }
    Ok((doc, partial))
}
