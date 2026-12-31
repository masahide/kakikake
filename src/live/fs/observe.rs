//! Windows の自動記録用。本文を読む間は書き込み・移動を共有しないが、
//! 競合するオープンには Read-Handle oplock の解除要求を受けて譲る。
//! https://learn.microsoft.com/windows-hardware/drivers/ifs/granting-oplocks
//! https://learn.microsoft.com/windows-hardware/drivers/ifs/breaking-oplocks
use super::{Snapshot, changed, handle, invalid, state, walk};
use std::{
    fs::File,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_IO_PENDING, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::ReadFile,
    System::{
        IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED},
        Ioctl::{
            FSCTL_REQUEST_OPLOCK, OPLOCK_LEVEL_CACHE_HANDLE, OPLOCK_LEVEL_CACHE_READ,
            REQUEST_OPLOCK_CURRENT_VERSION, REQUEST_OPLOCK_INPUT_BUFFER,
            REQUEST_OPLOCK_INPUT_FLAG_REQUEST, REQUEST_OPLOCK_OUTPUT_BUFFER,
        },
        Threading::{CreateEventW, INFINITE, WaitForMultipleObjects, WaitForSingleObject},
    },
};

fn busy() -> io::Error {
    io::ErrorKind::WouldBlock.into()
}

fn event() -> io::Result<OwnedHandle> {
    // SAFETY: 名前なし・初期状態は非通知・手動リセット。新しいハンドルだけを所有。
    let handle = unsafe { CreateEventW(null(), 1, 0, null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: CreateEventW が成功し、呼び出し元に所有権がある。
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

struct Buffers {
    op: OVERLAPPED,
    input: REQUEST_OPLOCK_INPUT_BUFFER,
    output: REQUEST_OPLOCK_OUTPUT_BUFFER,
}

// DeviceIoControl は解除通知かハンドルの解放まで要求を保持する。
// 完了まで Rust 側は buffers の指すメモリを読まず、移動も再利用もしない。
struct Reader {
    parent_id: String,
    file: Option<File>,
    interrupted: OwnedHandle,
    buffers: *mut Buffers,
}

impl Drop for Reader {
    fn drop(&mut self) {
        // 解除が要求された時点でファイルを閉じることが応答になる。
        // 先に要求を取り消すと、閉じる前に別のオープンが失敗し得る。
        drop(self.file.take());
        // SAFETY: 手動リセットの専用イベントはこの要求以外から通知されない。
        // 失敗して完了を証明できない場合はバッファを解放しない。
        if unsafe { WaitForSingleObject(self.interrupted.as_raw_handle(), INFINITE) }
            == WAIT_OBJECT_0
        {
            // SAFETY: open で所有権を渡した Box を完了後、ここで一度だけ回収。
            unsafe { drop(Box::from_raw(self.buffers)) }
        }
    }
}

impl Reader {
    fn open(parent: &File, path: &Path) -> io::Result<Self> {
        let parent_id = handle::identity(parent, &handle::info(parent, true)?)?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(invalid)?;
        let interrupted = event()?;
        let request = Box::new(Buffers {
            op: OVERLAPPED {
                hEvent: interrupted.as_raw_handle(),
                ..Default::default()
            },
            input: REQUEST_OPLOCK_INPUT_BUFFER {
                StructureVersion: REQUEST_OPLOCK_CURRENT_VERSION as u16,
                StructureLength: size_of::<REQUEST_OPLOCK_INPUT_BUFFER>() as u16,
                RequestedOplockLevel: OPLOCK_LEVEL_CACHE_READ | OPLOCK_LEVEL_CACHE_HANDLE,
                Flags: REQUEST_OPLOCK_INPUT_FLAG_REQUEST,
            },
            output: REQUEST_OPLOCK_OUTPUT_BUFFER::default(),
        });
        // ここから要求までファイル情報取得を含む他の I/O を一切挟まない。
        let file = walk::for_oplock(parent, name)?;
        let buffers = Box::into_raw(request);
        // SAFETY: 入出力と OVERLAPPED はそれぞれ異なる領域。処理が完了するまで
        // 同じアドレスで保持し、その間は Rust から参照しない。
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_REQUEST_OPLOCK,
                (&raw const (*buffers).input).cast(),
                size_of::<REQUEST_OPLOCK_INPUT_BUFFER>() as u32,
                (&raw mut (*buffers).output).cast(),
                size_of::<REQUEST_OPLOCK_OUTPUT_BUFFER>() as u32,
                null_mut(),
                &raw mut (*buffers).op,
            )
        };
        if ok != 0 || io::Error::last_os_error().raw_os_error() != Some(ERROR_IO_PENDING as i32) {
            // SAFETY: 非同期要求が残っていないので直ちに回収できる。
            unsafe { drop(Box::from_raw(buffers)) };
            return Err(busy());
        }
        Ok(Self {
            parent_id,
            file: Some(file),
            interrupted,
            buffers,
        })
    }

    fn check(&self) -> io::Result<()> {
        // SAFETY: 所有している解除通知だけを待ち時間ゼロで確認する。
        if unsafe { WaitForSingleObject(self.interrupted.as_raw_handle(), 0) } == WAIT_TIMEOUT {
            Ok(())
        } else {
            Err(busy())
        }
    }

    fn snapshot(&self, path: &Path) -> io::Result<Snapshot> {
        let file = self.file.as_ref().ok_or_else(invalid)?;
        self.check()?;
        let before = state(file, path)?;
        self.check()?;
        let mut bytes = vec![0; before.len];
        let done = event()?;
        let events = [self.interrupted.as_raw_handle(), done.as_raw_handle()];
        // 解除要求を検知したら後続の読み取りと履歴データベースへの記録を行わない。
        const CHUNK: usize = 64 * 1024;
        for (index, chunk) in bytes.chunks_mut(CHUNK).enumerate() {
            self.check()?;
            let mut op = OVERLAPPED {
                hEvent: done.as_raw_handle(),
                ..Default::default()
            };
            op.Anonymous.Anonymous.Offset = (index * CHUNK) as u32;
            let mut count = 0;
            let handle = file.as_raw_handle();
            // SAFETY: 読み取り先は最大16MiBのバッファの連続部分。非同期の場合も
            // OVERLAPPED・読み取り先・イベントは GetOverlappedResult の完了まで保持。
            let ok = unsafe {
                ReadFile(
                    handle,
                    chunk.as_mut_ptr(),
                    chunk.len() as u32,
                    null_mut(),
                    &raw mut op,
                )
            };
            if ok == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    return Err(error);
                }
                // SAFETY: 生存している2個の専用イベント。取り消し後も必ず完了を待つ。
                unsafe {
                    if WaitForMultipleObjects(2, events.as_ptr(), 0, INFINITE) != WAIT_OBJECT_0 + 1
                    {
                        CancelIoEx(handle, &raw const op);
                    }
                }
            }
            // SAFETY: 操作を開始した同じハンドルと OVERLAPPED を渡す。
            if unsafe { GetOverlappedResult(handle, &raw const op, &mut count, 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
            if count as usize != chunk.len() {
                return Err(changed());
            }
        }
        self.check()?;
        if state(file, path)? != before {
            return Err(changed());
        }
        self.check()?;
        Ok(Snapshot {
            identity: before.identity,
            parent_id: self.parent_id.clone(),
            bytes,
        })
    }
}

pub(super) fn read(parent: &File, path: &Path) -> io::Result<Snapshot> {
    Reader::open(parent, path)?.snapshot(path)
}

#[cfg(test)]
mod tests {
    use super::super::{Purpose, destination, observe, root};
    use super::*;
    use std::{fs, io::Write, os::windows::fs::OpenOptionsExt, thread};

    #[test]
    fn single_editor_open_breaks_observation_without_a_sharing_violation() {
        let temp = tempfile::tempdir().unwrap();
        let dir = root(temp.path()).unwrap();
        let path = dir.join("保存.md");
        for share in [0, 1, 3, 7] {
            fs::write(&path, b"before").unwrap();
            let (parents, name) = destination(&dir, "保存.md", false, Purpose::Observe).unwrap();
            let reader = Reader::open(parents.handles.last().unwrap(), &name).unwrap();
            let target = path.clone();
            let writer = thread::spawn(move || {
                let mut out = fs::OpenOptions::new()
                    .write(true)
                    .truncate(true)
                    .share_mode(share)
                    .open(target)?;
                out.write_all(b"after")
            });
            // SAFETY: 解除要求を確実に受けてから、競合した観測を棄却する。
            let result = unsafe { WaitForSingleObject(reader.interrupted.as_raw_handle(), 5000) };
            assert_eq!(result, WAIT_OBJECT_0, "share={share}");
            assert!(reader.snapshot(&path).is_err());
            drop(reader);
            writer.join().unwrap().unwrap();
            assert_eq!(observe(&dir, "保存.md").unwrap().bytes, b"after");
        }
    }

    #[test]
    fn replacement_open_breaks_observation_and_keeps_the_new_file_separate() {
        for replace in [false, true] {
            check_replacement(replace);
        }
    }

    fn check_replacement(replace: bool) {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
        let temp = tempfile::tempdir().unwrap();
        let dir = root(temp.path()).unwrap();
        let path = dir.join("置換.md");
        fs::write(&path, b"before").unwrap();
        let first = observe(&dir, "置換.md").unwrap();
        let other = dir.join("stage.tmp");
        fs::write(&other, b"after").unwrap();
        let (parents, name) = destination(&dir, "置換.md", false, Purpose::Observe).unwrap();
        let reader = Reader::open(parents.handles.last().unwrap(), &name).unwrap();
        let target = path.clone();
        let writer = thread::spawn(move || {
            if !replace {
                return fs::rename(other, target);
            }
            let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
            let (target, other) = (wide(&target), wide(&other));
            // SAFETY: 試験領域内の2つの既存パスを NUL 終端で渡す。バックアップは作らない。
            let ok =
                unsafe { ReplaceFileW(target.as_ptr(), other.as_ptr(), null(), 0, null(), null()) };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
        // SAFETY: 置換側が対象を開いた時の解除通知を検査する。
        let result = unsafe { WaitForSingleObject(reader.interrupted.as_raw_handle(), 5000) };
        let interrupted = reader.snapshot(&path).is_err();
        drop(reader);
        writer.join().unwrap().unwrap();
        assert_eq!(result, WAIT_OBJECT_0);
        assert!(interrupted);
        let replacement = observe(&dir, "置換.md").unwrap();
        assert_ne!(replacement.identity, first.identity);
        assert_eq!(replacement.bytes, b"after");
    }

    #[test]
    fn an_enumerated_leaf_can_be_replaced_but_its_parent_stays_pinned() {
        let temp = tempfile::tempdir().unwrap();
        let dir = root(temp.path()).unwrap();
        let parent = dir.join("parent");
        fs::create_dir(&parent).unwrap();
        let path = parent.join("note.md");
        fs::write(&path, b"first").unwrap();
        let (parents, _) = destination(&dir, "parent/note.md", false, Purpose::Observe).unwrap();
        let current = parents.current().unwrap();
        let item = walk::names(current).unwrap().next().unwrap().unwrap();
        item.inspect(current).unwrap();
        assert!(fs::rename(&parent, dir.join("other")).is_err());
        let stage = parent.join("new.tmp");
        fs::write(&stage, b"second").unwrap();
        fs::rename(stage, &path).unwrap();
        assert!(item.inspect(current).is_err());
        assert_eq!(observe(&dir, "parent/note.md").unwrap().bytes, b"second");
        drop(parents);
        fs::rename(&parent, dir.join("other")).unwrap();
    }

    #[test]
    fn writable_handle_prevents_publication_even_if_it_shares_reads() {
        let temp = tempfile::tempdir().unwrap();
        let dir = root(temp.path()).unwrap();
        let path = dir.join("分割.md");
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(7)
            .open(&path)
            .unwrap();
        assert!(observe(&dir, "分割.md").is_err());
        out.write_all(b"in progress").unwrap();
        out.sync_all().unwrap();
        assert!(observe(&dir, "分割.md").is_err());
        out.write_all(b" and complete").unwrap();
        drop(out);
        assert_eq!(
            observe(&dir, "分割.md").unwrap().bytes,
            b"in progress and complete"
        );
    }

    #[test]
    fn observation_checks_entire_original_and_rejects_aliases_and_excess() {
        let temp = tempfile::tempdir().unwrap();
        let dir = root(temp.path()).unwrap();
        let path = dir.join("原本.md");
        assert_eq!(
            observe(&dir, "原本.md").err().unwrap().kind(),
            io::ErrorKind::NotFound
        );
        for n in [0, 1, 65_535, 65_536, 65_537, 16 * 1024 * 1024] {
            let bytes = (0..n).map(|i| (i % 251) as u8).collect::<Vec<_>>();
            fs::write(&path, &bytes).unwrap();
            assert_eq!(observe(&dir, "原本.md").unwrap().bytes, bytes);
        }
        assert!(observe(&dir, "原本.MD").is_err());
        fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"x")
            .unwrap();
        assert!(observe(&dir, "原本.md").is_err());
        fs::write(&path, b"original").unwrap();
        fs::hard_link(&path, dir.join("alias.md")).unwrap();
        assert!(observe(&dir, "原本.md").is_err());
        assert!(observe(&dir, "alias.md").is_err());
    }
}
