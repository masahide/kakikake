//! 親の固定と排他を保証できない環境で、通常のパス操作に置き換えない。
use super::{Listing, Snapshot};
use std::{
    io,
    path::{Path, PathBuf},
};

fn unsupported<T>() -> io::Result<T> {
    Err(io::ErrorKind::Unsupported.into())
}

pub enum Guard {}
pub enum PendingOutput {}
impl PendingOutput {
    pub fn new(_: &Path, _: &str, _: &[u8]) -> io::Result<Self> {
        unsupported()
    }
    pub fn finish(self) -> io::Result<()> {
        unsupported()
    }
}
pub enum IncompleteNotice {}
impl IncompleteNotice {
    pub fn checked(_: &Path, _: &str, _: &str, _: &[u8]) -> io::Result<Self> {
        unsupported()
    }
    pub fn finish(self) -> io::Result<()> {
        unsupported()
    }
}
pub fn available_bytes(_: &Path) -> Option<u64> {
    None
}
pub enum PinnedDir {}
impl PinnedDir {
    pub fn checked(_: &Path, _: &str) -> io::Result<Self> {
        unsupported()
    }
}
pub fn publish_directory(_: &Path, _: &str, _: &str) -> io::Result<()> {
    unsupported()
}

pub fn root(_: &Path) -> io::Result<PathBuf> {
    unsupported()
}
pub fn root_identity(_: &Path) -> io::Result<String> {
    unsupported()
}
pub fn list_filtered(_: &Path, _: impl Fn(&str, bool) -> bool) -> io::Result<Listing> {
    unsupported()
}
pub fn read(_: &Path, _: &str) -> io::Result<Snapshot> {
    unsupported()
}
pub fn pin_read(_: &Path, _: &str) -> io::Result<Guard> {
    unsupported()
}
pub fn open(_: &Path, _: &str) -> io::Result<Guard> {
    unsupported()
}
pub fn create(_: &Path, _: &str) -> io::Result<Guard> {
    unsupported()
}

impl Guard {
    pub fn identity(&self) -> &str {
        match *self {}
    }
    pub fn publish_new(&mut self, _: &str) -> io::Result<()> {
        unsupported()
    }
    pub fn discard_stage(&self) {}
    pub fn snapshot(&mut self) -> io::Result<Snapshot> {
        unsupported()
    }
    pub fn write_checked(&mut self, _: &[u8], _: &[u8], _: bool) -> io::Result<()> {
        unsupported()
    }
    pub fn flush(&self) -> io::Result<()> {
        unsupported()
    }
}
