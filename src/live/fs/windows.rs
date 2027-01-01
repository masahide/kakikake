use super::{Listing, MAX_BYTES, Snapshot, component, internal, invalid, relative};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_NONE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

#[path = "handle.rs"]
mod handle;
#[path = "observe.rs"]
mod observation;
#[path = "walk.rs"]
mod walk;

const NO_FOLLOW: u32 = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL;

fn denied() -> io::Error {
    ErrorKind::PermissionDenied.into()
}
fn changed() -> io::Error {
    ErrorKind::InvalidData.into()
}

pub fn available_bytes(dir: &Path) -> Option<u64> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path = dir.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let mut bytes = 0;
    // SAFETY: NUL 終端の絶対パスと、呼び出し元が利用可能な容量の出力先のみを渡す。
    let result = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut bytes, null_mut(), null_mut()) };
    (result != 0).then_some(bytes)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Observe,
    Pin,
}

fn directory(path: &Path, purpose: Purpose) -> io::Result<File> {
    // 読み取り専用の列挙・照合中は、親に対する FILE_ADD_FILE も共有する。
    // ファイルの置換を許しつつ、親そのものの移動は許さない。
    let share = match purpose {
        Purpose::Observe => FILE_SHARE_READ | FILE_SHARE_WRITE,
        Purpose::Pin => FILE_SHARE_READ,
    };
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY)
        .share_mode(share)
        .custom_flags(NO_FOLLOW | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    handle::info(&file, true)?;
    handle::check_case_mode(&file)?;
    Ok(file)
}

/// ドライブ直下から開く。途中で再解析ポイントを解決する canonicalize は使わない。
struct Parents {
    path: PathBuf,
    handles: Vec<File>,
    purpose: Purpose,
}

impl Parents {
    fn pin(root: &Path) -> io::Result<Self> {
        Self::walk(root, Purpose::Pin)
    }

    fn walk(root: &Path, purpose: Purpose) -> io::Result<Self> {
        if root.as_os_str().is_empty() {
            return Err(invalid());
        }
        for part in root.components() {
            match part {
                Component::Normal(name) => component(name.to_str().ok_or_else(invalid)?)?,
                Component::ParentDir => return Err(invalid()),
                Component::Prefix(_) | Component::RootDir if !root.is_absolute() => {
                    return Err(invalid());
                }
                _ => {}
            }
        }
        let absolute = std::path::absolute(root)?;
        let mut parts = absolute.components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            return Err(invalid());
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            return Err(invalid());
        };
        if parts.next() != Some(Component::RootDir) {
            return Err(invalid());
        }
        let drive = PathBuf::from(format!("{}:\\", char::from(letter)));
        handle::local_drive(&drive)?;
        let volume = directory(&drive, purpose)?;
        handle::require_ntfs(&volume)?;
        let mut pinned = Self {
            path: drive,
            handles: vec![volume],
            purpose,
        };
        for part in parts {
            if part == Component::CurDir {
                continue;
            }
            let Component::Normal(name) = part else {
                return Err(invalid());
            };
            let name = name.to_str().ok_or_else(invalid)?;
            component(name)?;
            let file = pinned.child(name)?;
            let actual = handle::path(&file)?;
            if actual.parent() != Some(&pinned.path) {
                return Err(denied());
            }
            component(
                actual
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or_else(denied)?,
            )?;
            pinned.path = actual;
            pinned.handles.push(file);
        }
        Ok(pinned)
    }

    fn current(&self) -> io::Result<&File> {
        self.handles.last().ok_or_else(invalid)
    }

    fn child(&self, name: &str) -> io::Result<File> {
        match self.purpose {
            Purpose::Observe => walk::child(self.current()?, name),
            Purpose::Pin => directory(&self.path.join(name), Purpose::Pin),
        }
    }

    fn enter(&mut self, name: &str, create: bool) -> io::Result<()> {
        let path = self.path.join(name);
        let file = match self.child(name) {
            Err(e) if create && self.purpose == Purpose::Pin && e.kind() == ErrorKind::NotFound => {
                fs::create_dir(&path)?;
                self.child(name)?
            }
            other => other?,
        };
        if handle::path(&file)? != path {
            return Err(denied());
        }
        self.path = path;
        self.handles.push(file);
        Ok(())
    }

    fn leave(&mut self) {
        self.handles.pop();
        self.path.pop();
    }
}

pub fn root(path: &Path) -> io::Result<PathBuf> {
    Ok(Parents::walk(path, Purpose::Observe)?.path)
}

/// 登録時と同じフォルダかを、名前や更新時刻とは独立に確認する。
pub fn root_identity(root: &Path) -> io::Result<String> {
    let parents = Parents::walk(root, Purpose::Observe)?;
    let file = parents.current()?;
    handle::identity(file, &handle::info(file, true)?)
}

/// 確認時の親と一致する間だけ、新しい出力を作れるようにする。
pub struct PinnedDir {
    _parents: Parents,
}

impl PinnedDir {
    pub fn checked(path: &Path, expected: &str) -> io::Result<Self> {
        let parents = Parents::pin(path)?;
        let file = parents.handles.last().ok_or_else(invalid)?;
        if parents.path != path || handle::identity(file, &handle::info(file, true)?)? != expected {
            return Err(changed());
        }
        Ok(Self { _parents: parents })
    }
}

/// 同じ親の中で、全件の読み戻しが済んだ専用ディレクトリだけを公開する。
/// 確認後に同名のファイルや空のフォルダが現れても置き換えない。
pub fn publish_directory(stage: &Path, expected: &str, leaf: &str) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::DELETE;
    let _parent = Parents::pin(stage.parent().ok_or_else(invalid)?)?;
    let dir = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | DELETE)
        .share_mode(FILE_SHARE_NONE)
        .custom_flags(NO_FOLLOW | FILE_FLAG_BACKUP_SEMANTICS)
        .open(stage)?;
    if handle::path(&dir)? != stage
        || handle::identity(&dir, &handle::info(&dir, true)?)? != expected
    {
        return Err(changed());
    }
    handle::rename_new(&dir, leaf)
}

pub fn list_filtered(root: &Path, skip: impl Fn(&str, bool) -> bool) -> io::Result<Listing> {
    let mut parents = Parents::walk(root, Purpose::Observe)?;
    let base = parents.path.clone();
    let mut stack = vec![walk::names(parents.current()?)?];
    let mut listing = Listing::default();
    let root = parents.current()?;
    let identity = handle::identity(root, &handle::info(root, true)?)?;
    let (volume, _) = identity.split_once(':').ok_or_else(invalid)?;
    // 反復で深さ優先にたどり、いま見ている枝だけを固定する。
    while let Some(dir) = stack.last_mut() {
        let Some(entry) = dir.next() else {
            stack.pop();
            if !stack.is_empty() {
                parents.leave();
            }
            continue;
        };
        let result = entry.and_then(|item| {
            let name = &item.name;
            if internal(name) {
                return Ok(());
            }
            let path = parents.path.join(name);
            let rel = path.strip_prefix(&base).map_err(|_| denied())?;
            let path = relative(rel.to_str().ok_or_else(invalid)?)?;
            let ignored = skip(&path, item.directory);
            if item.directory {
                if ignored {
                    return Ok(());
                }
                parents.enter(name, false)?;
                match walk::names(parents.current()?) {
                    Ok(entries) => stack.push(entries),
                    Err(e) => {
                        parents.leave();
                        return Err(e);
                    }
                }
            } else {
                if !ignored {
                    item.inspect(parents.current()?)?;
                    listing.paths.push(path.clone());
                }
                // 無視したファイルは開かず、列挙時の番号を置換の保留判定にだけ使う。
                listing
                    .numbers
                    .insert(path, format!("{volume}:{:032x}", item.file_id as u64));
            }
            Ok(())
        });
        if result.is_err() {
            listing.incomplete = true;
        }
    }
    listing.paths.sort_unstable();
    Ok(listing)
}

#[derive(PartialEq, Eq)]
struct State {
    identity: String,
    len: usize,
    last_write: u64,
}

fn pair(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

fn state(file: &File, path: &Path) -> io::Result<State> {
    let info = handle::info(file, false)?;
    let len = pair(info.nFileSizeHigh, info.nFileSizeLow);
    if len > MAX_BYTES as u64 {
        return Err(changed());
    }
    if handle::path(file)? != path {
        return Err(denied());
    }
    Ok(State {
        identity: handle::identity(file, &info)?,
        len: len as usize,
        last_write: pair(
            info.ftLastWriteTime.dwHighDateTime,
            info.ftLastWriteTime.dwLowDateTime,
        ),
    })
}

/// ファイルの解放まで祖先の全ハンドルを保持する。再度パスから開き直さない。
pub struct Guard {
    file: File,
    path: PathBuf,
    identity: String,
    parents: Parents,
    just_published: bool,
}

enum Mode {
    Read,
    Edit,
    Create,
    Output,
    Notice,
}

fn destination(
    root: &Path,
    rel: &str,
    new: bool,
    purpose: Purpose,
) -> io::Result<(Parents, PathBuf)> {
    let rel = relative(rel)?;
    let mut parents = Parents::walk(root, purpose)?;
    if parents.path.as_os_str().encode_wide().count() + rel.encode_utf16().count() + 6 > 32767 {
        return Err(invalid());
    }
    let mut parts = rel.split('/');
    let name = parts.next_back().ok_or_else(invalid)?;
    for dir in parts {
        parents.enter(dir, new)?;
    }
    let path = parents.path.join(name);
    Ok((parents, path))
}

/// 自動記録と現在の原本の照会だけは、保存要求が来た時点で読み取りを譲る。
pub fn observe(root: &Path, rel: &str) -> io::Result<Snapshot> {
    let (parents, path) = destination(root, rel, false, Purpose::Observe)?;
    observation::read(parents.current()?, &path)
}

fn acquire(root: &Path, rel: &str, mode: Mode) -> io::Result<Guard> {
    let new = matches!(mode, Mode::Create | Mode::Output);
    let (parents, path) = destination(root, rel, new, Purpose::Pin)?;
    let mut options = OpenOptions::new();
    options.read(true).custom_flags(NO_FOLLOW);
    match mode {
        Mode::Read => options.share_mode(FILE_SHARE_READ),
        Mode::Edit | Mode::Create | Mode::Output | Mode::Notice => options
            .write(true)
            .share_mode(FILE_SHARE_NONE)
            .create_new(new),
    };
    if matches!(mode, Mode::Output) {
        options.custom_flags(
            NO_FOLLOW | windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE,
        );
    }
    if new || matches!(mode, Mode::Notice) {
        use windows_sys::Win32::{
            Foundation::{GENERIC_READ, GENERIC_WRITE},
            Storage::FileSystem::DELETE,
        };
        options.access_mode(GENERIC_READ | GENERIC_WRITE | DELETE);
    }
    let file = options.open(&path)?;
    let identity = state(&file, &path)?.identity;
    Ok(Guard {
        file,
        path,
        identity,
        parents,
        just_published: false,
    })
}

pub fn read(root: &Path, rel: &str) -> io::Result<Snapshot> {
    pin_read(root, rel)?.snapshot()
}

pub fn pin_read(root: &Path, rel: &str) -> io::Result<Guard> {
    acquire(root, rel, Mode::Read)
}

pub fn open(root: &Path, rel: &str) -> io::Result<Guard> {
    acquire(root, rel, Mode::Edit)
}

pub fn create(root: &Path, rel: &str) -> io::Result<Guard> {
    acquire(root, rel, Mode::Create)
}

pub use handle::keep_output;

pub fn executable_id(file: &File) -> io::Result<String> {
    handle::identity(file, &handle::info(file, false)?)
}

pub fn rename_executable(file: &File, leaf: &str) -> io::Result<()> {
    handle::rename_new(file, leaf)
}

pub struct PendingOutput(Guard);
impl PendingOutput {
    pub fn new(root: &Path, rel: &str, bytes: &[u8]) -> io::Result<Self> {
        let mut guard = acquire(root, rel, Mode::Output)?;
        guard.write_checked(&[], bytes, false)?;
        Ok(Self(guard))
    }
    pub fn finish(self) -> io::Result<()> {
        keep_output(&self.0.file)
    }
}

pub struct IncompleteNotice(Guard);
impl IncompleteNotice {
    pub fn checked(root: &Path, leaf: &str, expected: &str, bytes: &[u8]) -> io::Result<Self> {
        let mut guard = acquire(root, leaf, Mode::Notice)?;
        if guard.identity() != expected || guard.snapshot()?.bytes != bytes {
            return Err(changed());
        }
        Ok(Self(guard))
    }
    pub fn finish(self) -> io::Result<()> {
        handle::discard_new(&self.0.file)
    }
}

impl Guard {
    pub fn identity(&self) -> &str {
        &self.identity
    }

    pub fn publish_new(&mut self, leaf: &str) -> io::Result<()> {
        component(leaf)?;
        let destination = self.path.with_file_name(leaf);
        handle::rename_new(&self.file, leaf)?;
        self.path = destination;
        self.just_published = true;
        Ok(())
    }
    pub fn discard_stage(&self) {
        if self
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with(".kakikake-") && s.ends_with(".tmp"))
            && self.file.metadata().is_ok_and(|m| m.len() == 0)
        {
            let _ = handle::discard_new(&self.file);
        }
    }
    pub fn snapshot(&mut self) -> io::Result<Snapshot> {
        let before = state(&self.file, &self.path)?;
        if self.just_published {
            // 同じハンドルを排他保持したままの改名に限り、NTFS が以前の同名
            // ファイルの作成日時を復元することがある。番号の変化は受け付けない。
            if super::file_number(&before.identity) != super::file_number(&self.identity) {
                return Err(changed());
            }
            self.identity.clone_from(&before.identity);
            self.just_published = false;
        } else if before.identity != self.identity {
            return Err(changed());
        }
        self.file.rewind()?;
        let mut bytes = vec![0; before.len];
        self.file.read_exact(&mut bytes)?;
        if self.file.read(&mut [0])? != 0 || before != state(&self.file, &self.path)? {
            return Err(changed());
        }
        let parent = self.parents.current()?;
        Ok(Snapshot {
            identity: before.identity,
            parent_id: handle::identity(parent, &handle::info(parent, true)?)?,
            bytes,
        })
    }

    /// after は追記時も予定する全文。書き込み開始後の失敗は呼び出し側で保留する。
    pub fn write_checked(&mut self, before: &[u8], after: &[u8], append: bool) -> io::Result<()> {
        if before.len() > MAX_BYTES || after.len() > MAX_BYTES {
            return Err(invalid());
        }
        let data = if append {
            after.strip_prefix(before).ok_or_else(invalid)?
        } else {
            after
        };
        if self.snapshot()?.bytes != before {
            return Err(changed());
        }
        if append {
            if self.file.seek(SeekFrom::End(0))? != before.len() as u64 {
                return Err(changed());
            }
        } else {
            self.file.rewind()?;
        }
        self.file.write_all(data)?;
        if !append {
            self.file.set_len(after.len() as u64)?;
        }
        self.flush()?;
        if self.snapshot()?.bytes != after {
            return Err(changed());
        }
        Ok(())
    }

    pub fn flush(&self) -> io::Result<()> {
        self.file.sync_all()
    }
}
