//! Ubuntu の Linux ファイルシステムと macOS のローカル領域のみ。
//! openat で親を固定し、名前・実体・内容の再照合と協調ロックを併用する。
//! Unix のロックは、ロックを無視する外部プロセスを止められない。
use super::{Listing, MAX_BYTES, Snapshot, component, internal, invalid, relative};
use rustix::fs::{
    AtFlags, Dir, FileType, Mode, OFlags, RenameFlags, fcntl_getfl, fcntl_setfl, fstatvfs, mkdirat,
    openat, renameat_with, statat, unlinkat,
};
use rustix::process::geteuid;
#[cfg(test)]
#[path = "unix_tests.rs"]
mod tests;
use std::{
    fs::{File, Metadata},
    io::{self, Read, Seek, Write},
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn changed() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn identity(meta: &Metadata) -> io::Result<String> {
    // ctime は内容の変更でも動く。生存中に変化しない作成時刻だけを使う。
    let born = meta
        .created()?
        .duration_since(UNIX_EPOCH)
        .map_err(|_| changed())?;
    Ok(format!(
        "{:x}:{:x}:{:x}",
        meta.dev(),
        meta.ino(),
        born.as_nanos()
    ))
}

fn child(parent: &File, name: &str, new: bool) -> io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY | OFlags::NOFOLLOW;
    let fd = match openat(parent, name, flags, Mode::empty()) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) if new => {
            mkdirat(parent, name, Mode::RWXU)?;
            parent.sync_all()?;
            openat(parent, name, flags, Mode::empty())?
        }
        Err(e) => return Err(e.into()),
    };
    Ok(File::from(fd))
}

// 絶対パスの途中にもリンクを許可しない。Mac の /tmp の別名も対象。
fn directory(path: &Path) -> io::Result<File> {
    let mut parts = path.components();
    if parts.next() != Some(Component::RootDir) {
        return Err(invalid());
    }
    let mut fd = File::open("/")?;
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(invalid());
        };
        let name = name.to_str().ok_or_else(invalid)?;
        if name.contains('\\') {
            return Err(invalid());
        }
        fd = child(&fd, name, false)?;
    }
    Ok(fd)
}

pub fn root(path: &Path) -> io::Result<PathBuf> {
    let abs = std::path::absolute(path)?;
    let dir = directory(&abs)?;
    // 既存の綴りを使い、同じ場所の大文字小文字違いを別登録しない。
    let canonical = abs.canonicalize()?;
    if identity(&directory(&canonical)?.metadata()?)? != identity(&dir.metadata()?)? {
        return Err(changed());
    }
    Ok(canonical)
}

pub fn root_identity(root: &Path) -> io::Result<String> {
    identity(&directory(root)?.metadata()?)
}

pub fn available_bytes(path: &Path) -> Option<u64> {
    let stat = fstatvfs(directory(path).ok()?).ok()?;
    stat.f_bavail.checked_mul(stat.f_frsize)
}

pub struct PinnedDir {
    file: File,
    path: PathBuf,
    id: String,
}

impl PinnedDir {
    pub fn checked(path: &Path, expected: &str) -> io::Result<Self> {
        let guard = Self::new(path.to_owned(), directory(path)?)?;
        if expected != guard.id {
            return Err(changed());
        }
        Ok(guard)
    }
    fn new(path: PathBuf, file: File) -> io::Result<Self> {
        let id = identity(&file.metadata()?)?;
        Ok(Self { file, path, id })
    }
    fn check(&self) -> io::Result<()> {
        if root_identity(&self.path)? != self.id {
            return Err(changed());
        }
        Ok(())
    }
    fn publish(&self, from: &str, to: &str) -> io::Result<()> {
        component(to)?;
        self.check()?;
        renameat_with(&self.file, from, &self.file, to, RenameFlags::NOREPLACE)?;
        self.file.sync_all()?;
        self.check()
    }
}

pub fn publish_directory(stage: &Path, expected: &str, leaf: &str) -> io::Result<()> {
    let parent = stage.parent().ok_or_else(invalid)?;
    let name = stage
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(invalid)?;
    let dir = PinnedDir::new(parent.to_owned(), directory(parent)?)?;
    let source = child(&dir.file, name, false)?;
    if identity(&source.metadata()?)? != expected {
        return Err(changed());
    }
    source.sync_all()?;
    dir.publish(name, leaf)?;
    if identity(&child(&dir.file, leaf, false)?.metadata()?)? != expected {
        return Err(changed());
    }
    Ok(())
}

fn regular(meta: &Metadata) -> io::Result<()> {
    if !meta.is_file() || meta.nlink() != 1 || meta.uid() != geteuid().as_raw() {
        return Err(denied());
    }
    Ok(())
}

fn check_file(stat: &rustix::fs::Stat) -> io::Result<()> {
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
        || stat.st_nlink != 1
        || stat.st_uid != geteuid().as_raw()
    {
        return Err(denied());
    }
    Ok(())
}

pub fn list_filtered(root: &Path, skip: impl Fn(&str, bool) -> bool) -> io::Result<Listing> {
    let dir = directory(root)?;
    let id = identity(&dir.metadata()?)?;
    let mut listing = Listing::default();
    let mut stack = vec![(String::new(), Dir::read_from(&dir)?, dir)];
    while let Some((prefix, entries, parent)) = stack.last_mut() {
        let Some(entry) = entries.next() else {
            stack.pop();
            continue;
        };
        let step = || -> io::Result<_> {
            let entry = entry?;
            let name = entry.file_name().to_str().map_err(|_| invalid())?;
            if name == "." || name == ".." || internal(name) {
                return Ok(None);
            }
            component(name)?;
            let path = format!("{prefix}{name}");
            let stat = statat(&*parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
            let kind = FileType::from_raw_mode(stat.st_mode);
            let ignored = skip(&path, kind == FileType::Directory);
            if !ignored && kind == FileType::Directory {
                let dir = child(parent, name, false)?;
                return Ok(Some((format!("{path}/"), Dir::read_from(&dir)?, dir)));
            }
            if !ignored {
                check_file(&stat)?;
                listing.paths.push(relative(&path)?);
            }
            if kind == FileType::RegularFile {
                listing
                    .numbers
                    .insert(path, format!("{:x}:{:x}", stat.st_dev, stat.st_ino));
            }
            Ok(None)
        };
        match step() {
            Ok(Some(frame)) => stack.push(frame),
            Ok(None) => (),
            Err(_) => listing.incomplete = true,
        }
    }
    if id != root_identity(root)? {
        return Err(changed());
    }
    listing.paths.sort_unstable();
    Ok(listing)
}

pub struct Guard {
    file: File,
    parent: PinnedDir,
    name: String,
    id: String,
}

enum Access {
    Read,
    Edit,
    New,
}

fn acquire(root: &Path, path: &str, access: Access) -> io::Result<Guard> {
    let path = relative(path)?;
    let mut parts = path.split('/');
    let name = parts.next_back().ok_or_else(invalid)?;
    let mut dir = directory(root)?;
    let mut here = root.to_owned();
    let new = matches!(access, Access::New);
    for part in parts {
        dir = child(&dir, part, new)?;
        here.push(part);
    }
    let parent = PinnedDir::new(here, dir)?;
    parent.check()?;
    if !new {
        check_file(&statat(&parent.file, name, AtFlags::SYMLINK_NOFOLLOW)?)?;
    }
    let flags = OFlags::NOFOLLOW
        | OFlags::CLOEXEC
        | OFlags::NONBLOCK
        | OFlags::NOCTTY
        | match access {
            Access::Read => OFlags::RDONLY,
            Access::Edit => OFlags::RDWR,
            Access::New => OFlags::RDWR | OFlags::CREATE | OFlags::EXCL,
        };
    let file = File::from(openat(&parent.file, name, flags, Mode::RUSR | Mode::WUSR)?);
    let meta = file.metadata()?;
    regular(&meta)?;
    match access {
        Access::Read => file.try_lock_shared(),
        _ => file.try_lock(),
    }
    .map_err(io::Error::from)?;
    let guard = Guard {
        file,
        parent,
        name: name.to_owned(),
        id: identity(&meta)?,
    };
    guard.state()?;
    Ok(guard)
}

pub fn pin_read(root: &Path, rel: &str) -> io::Result<Guard> {
    acquire(root, rel, Access::Read)
}
pub fn read(root: &Path, rel: &str) -> io::Result<Snapshot> {
    pin_read(root, rel)?.snapshot()
}

// 協調ロックを使わない保存では、切り詰めから本文の書き込みまで空に見える。
// 通知の待ち時間を過ぎても書き手が停止中の場合がある。空への変更だけ長く確認する。
const EMPTY_QUIET_TIME: Duration = Duration::from_millis(250);

pub fn observe(root: &Path, rel: &str) -> io::Result<Snapshot> {
    observe_with_wait(root, rel, |_| true, std::thread::sleep)
}

pub fn observe_for_scan(
    root: &Path,
    rel: &str,
    changed_to_empty: impl FnOnce(&str) -> bool,
) -> io::Result<Snapshot> {
    observe_with_wait(root, rel, changed_to_empty, std::thread::sleep)
}

fn observe_with_wait(
    root: &Path,
    rel: &str,
    changed_to_empty: impl FnOnce(&str) -> bool,
    wait: impl FnOnce(Duration),
) -> io::Result<Snapshot> {
    let mut guard = pin_read(root, rel)?;
    let snapshot = guard.snapshot()?;
    if snapshot.bytes.is_empty() {
        let before = guard.state()?;
        if before.len != 0 {
            return Err(changed());
        }
        // 記録済みの本文が空になったときは、ファイルシステムの時計に依存しない。
        // 初回取り込みや再照合で古い空ファイルの数だけ待つのは避ける。
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| changed())?;
        if changed_to_empty(&snapshot.identity)
            || before.mtime.0.max(before.ctime.0) >= now.as_secs() as i64 - 1
        {
            drop(guard);
            wait(EMPTY_QUIET_TIME);
            let after = pin_read(root, rel)?;
            if after.id != snapshot.identity
                || after.parent.id != snapshot.parent_id
                || after.state()? != before
            {
                return Err(changed());
            }
        }
    }
    Ok(snapshot)
}

pub fn open(root: &Path, rel: &str) -> io::Result<Guard> {
    acquire(root, rel, Access::Edit)
}
pub fn create(root: &Path, rel: &str) -> io::Result<Guard> {
    acquire(root, rel, Access::New)
}

#[derive(PartialEq, Eq)]
struct State {
    len: usize,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

impl Guard {
    pub fn identity(&self) -> &str {
        &self.id
    }

    fn state(&self) -> io::Result<State> {
        self.parent.check()?;
        let meta = self.file.metadata()?;
        regular(&meta)?;
        let named = statat(
            &self.parent.file,
            self.name.as_str(),
            AtFlags::SYMLINK_NOFOLLOW,
        )?;
        if !FileType::from_raw_mode(named.st_mode).is_file()
            || named.st_dev as u64 != meta.dev()
            || named.st_ino as u64 != meta.ino()
            || identity(&meta)? != self.id
            || meta.len() > MAX_BYTES as u64
        {
            return Err(changed());
        }
        Ok(State {
            len: meta.len() as usize,
            mtime: (meta.mtime(), meta.mtime_nsec()),
            ctime: (meta.ctime(), meta.ctime_nsec()),
        })
    }
    pub fn publish_new(&mut self, leaf: &str) -> io::Result<()> {
        self.state()?;
        self.parent.publish(&self.name, leaf)?;
        self.name = leaf.to_owned();
        self.state()?;
        Ok(())
    }
    fn remove(&self) -> io::Result<()> {
        self.state()?;
        unlinkat(&self.parent.file, self.name.as_str(), AtFlags::empty())?;
        self.parent.file.sync_all()
    }
    pub fn discard_stage(&self) {
        if self.name.starts_with(".kakikake-")
            && self.name.ends_with(".tmp")
            && self.state().is_ok_and(|s| s.len == 0)
        {
            let _ = self.remove();
        }
    }
    pub fn snapshot(&mut self) -> io::Result<Snapshot> {
        let before = self.state()?;
        self.file.rewind()?;
        let mut bytes = vec![0; before.len];
        self.file.read_exact(&mut bytes)?;
        if self.file.read(&mut [0])? != 0 || self.state()? != before {
            return Err(changed());
        }
        Ok(Snapshot {
            identity: self.id.clone(),
            parent_id: self.parent.id.clone(),
            bytes,
        })
    }
    pub fn write_checked(&mut self, before: &[u8], after: &[u8], append: bool) -> io::Result<()> {
        if before.len() > MAX_BYTES || after.len() > MAX_BYTES {
            return Err(invalid());
        }
        // 受信する追記もファイル末尾へ書く。外部で追記された分を押し潰さない。
        let suffix = after.strip_prefix(before);
        if append && suffix.is_none() {
            return Err(invalid());
        }
        if suffix.is_some() {
            fcntl_setfl(&self.file, fcntl_getfl(&self.file)? | OFlags::APPEND)?;
        }
        if self.snapshot()?.bytes != before {
            return Err(changed());
        }
        if let Some(tail) = suffix {
            self.file.write_all(tail)?;
        } else {
            self.file.rewind()?;
            self.file.write_all(after)?;
            self.file.set_len(after.len() as u64)?;
        }
        self.flush()?;
        if self.snapshot()?.bytes != after {
            return Err(changed());
        }
        Ok(())
    }
    pub fn flush(&self) -> io::Result<()> {
        self.file.sync_all()?;
        self.parent.file.sync_all()
    }
}

pub struct IncompleteNotice(Guard, Vec<u8>);
impl IncompleteNotice {
    pub fn checked(root: &Path, leaf: &str, expected: &str, bytes: &[u8]) -> io::Result<Self> {
        let mut mark = open(root, leaf)?;
        if mark.identity() != expected || mark.snapshot()?.bytes != bytes {
            return Err(changed());
        }
        Ok(Self(mark, bytes.to_owned()))
    }
    pub fn finish(mut self) -> io::Result<()> {
        if self.0.snapshot()?.bytes != self.1 {
            return Err(changed());
        }
        self.0.remove()
    }
}

// Windows の削除予約と違い、Unix の新規ファイルは停止後に残り得る。
// 一括出力では必ず指定先の未完了表示の内側にだけ作り、完了前に再検証する。
pub struct PendingOutput(Guard, [u8; 32]);
impl PendingOutput {
    pub fn new(root: &Path, rel: &str, bytes: &[u8]) -> io::Result<Self> {
        use sha2::{Digest, Sha256};
        let mut guard = create(root, rel)?;
        guard.write_checked(&[], bytes, false)?;
        Ok(Self(guard, Sha256::digest(bytes).into()))
    }
    pub fn finish(mut self) -> io::Result<()> {
        use sha2::{Digest, Sha256};
        let bytes = self.0.snapshot()?.bytes;
        if Sha256::digest(&bytes)[..] != self.1 {
            return Err(changed());
        }
        Ok(())
    }
}
