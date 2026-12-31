use std::{
    io::{self, ErrorKind},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_NOT_CONNECTED,
        ERROR_SEM_TIMEOUT, HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_WRITE_DATA,
        OPEN_EXISTING, READ_CONTROL, SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT, SYNCHRONIZE,
    },
    System::{
        Pipes::WaitNamedPipeW,
        Threading::{CreateEventW, SetEvent, WaitForSingleObject},
    },
};

#[path = "security.rs"]
mod security;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
#[path = "transfer.rs"]
mod transfer;

use security::User;
use transfer::{Pipe, Wait};

const REQUEST: usize = 20 * 1024 * 1024;
const RESPONSE: usize = 128 * 1024 * 1024;
const IO_LIMIT: Duration = Duration::from_secs(5);
const REPLY_LIMIT: Duration = Duration::from_secs(300);

fn checked(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// 呼び出し側は、所有権を受け取った直後のハンドルだけを渡す。
unsafe fn owned(raw: HANDLE) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == INVALID_HANDLE_VALUE {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: 有効な所有ハンドルを一度だけ移す。
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
}

fn event() -> io::Result<OwnedHandle> {
    // SAFETY: 無名・継承なし・手動リセットのイベントを生成する。
    unsafe { owned(CreateEventW(null(), 1, 0, null())) }
}

struct Name(Vec<u16>);
impl Name {
    fn new(name: &str) -> io::Result<Self> {
        if name.len() != 32 || !name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(Self(
            format!(r"\\.\pipe\kakikake-{name}")
                .encode_utf16()
                .chain([0])
                .collect(),
        ))
    }
}

fn connect(name: &Name, wait: Wait<'_>) -> io::Result<Pipe> {
    // 待ち受けが他の要求を処理中の間だけ待つ。接続後の要求は再送しない。
    loop {
        let millis = wait.millis();
        if millis == 0 {
            return Err(ErrorKind::TimedOut.into());
        }
        // SAFETY: name は検証済みのローカル名で NUL 終端。偽の相手にも偽装権限を渡さない。
        let result = unsafe {
            owned(CreateFileW(
                name.0.as_ptr(),
                FILE_READ_DATA
                    | FILE_WRITE_DATA
                    | FILE_READ_ATTRIBUTES
                    | READ_CONTROL
                    | SYNCHRONIZE,
                0,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS,
                null_mut(),
            ))
        };
        match result {
            Ok(handle) => return Pipe::new(handle),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {}
            Err(e) => return Err(e),
        }
        // SAFETY: 上と同じ名前で有限時間だけ待つ。
        if unsafe { WaitNamedPipeW(name.0.as_ptr(), millis) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_SEM_TIMEOUT as i32) {
                return Err(ErrorKind::TimedOut.into());
            }
            return Err(error);
        }
    }
}

pub fn server_exe(name: &str) -> io::Result<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;

    let pipe = connect(&Name::new(name)?, Wait::until(Instant::now() + IO_LIMIT))?;
    let process = User::current()?.verify_server(&pipe.file)?;
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    // SAFETY: the verified server process handle and the writable buffer stay live.
    checked(unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut len)
    })?;
    Ok(std::ffi::OsString::from_wide(&path[..len as usize]).into())
}

pub fn call(name: &str, req: &[u8]) -> io::Result<Vec<u8>> {
    let name = Name::new(name)?;
    if req.len() > REQUEST {
        return Err(ErrorKind::InvalidInput.into());
    }
    exchange(&name, &User::current()?, req, IO_LIMIT, REPLY_LIMIT)
}

fn exchange(
    name: &Name,
    user: &User,
    req: &[u8],
    write_limit: Duration,
    reply_limit: Duration,
) -> io::Result<Vec<u8>> {
    let wait = Wait::until(Instant::now() + write_limit);
    let mut pipe = connect(name, wait)?;
    user.verify_server(&pipe.file)?;
    pipe.send(req, REQUEST, wait)?;
    pipe.receive(RESPONSE, Wait::until(Instant::now() + reply_limit))
}

pub struct Server {
    stop: Arc<OwnedHandle>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        // SAFETY: サーバーと処理スレッドが同じイベントの所有権を共有する。
        unsafe {
            SetEvent(self.stop.as_raw_handle());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn listen(
    name: &str,
    handle: impl Fn(Vec<u8>) -> Vec<u8> + Send + 'static,
) -> io::Result<Server> {
    start(name, handle, IO_LIMIT)
}

fn start(
    name: &str,
    handle: impl Fn(Vec<u8>) -> Vec<u8> + Send + 'static,
    limit: Duration,
) -> io::Result<Server> {
    let name = Name::new(name)?;
    let stop = Arc::new(event()?);
    let signal = stop.clone();
    let (ready, started) = std::sync::mpsc::sync_channel(0);
    let worker = thread::Builder::new()
        .name("kakikake-ipc".into())
        .spawn(move || {
            // パイプ作成時点で接続可能。先着した接続も ConnectNamedPipe で引き受ける。
            let pipe = User::current()
                .and_then(|user| user.create(&name))
                .and_then(Pipe::new);
            match pipe {
                Ok(mut pipe) => {
                    if ready.send(Ok(())).is_ok() {
                        serve(&mut pipe, &signal, limit, handle);
                    }
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            }
        })?;
    let server = Server {
        stop,
        worker: Some(worker),
    };
    started.recv().map_err(|_| ErrorKind::BrokenPipe)??;
    Ok(server)
}

fn serve(
    pipe: &mut Pipe,
    stop: &OwnedHandle,
    limit: Duration,
    handle: impl Fn(Vec<u8>) -> Vec<u8>,
) {
    // SAFETY: イベントはループ終了まで有効。
    while unsafe { WaitForSingleObject(stop.as_raw_handle(), 0) } == WAIT_TIMEOUT {
        match pipe.accept(stop) {
            Ok(()) => {
                let wait = Wait {
                    until: Some(Instant::now() + limit),
                    stop: Some(stop),
                };
                if let Ok(req) = pipe.receive(REQUEST, wait) {
                    // 受理後は停止通知が来ても正規の応答を返す時間を確保する。
                    let response = handle(req);
                    let wait = Wait::until(Instant::now() + limit);
                    if pipe.send(&response, RESPONSE, wait).is_ok() {
                        pipe.wait_for_close(wait);
                    }
                }
            }
            // 接続直後に相手が閉じていた場合もインスタンスを再利用する。
            Err(e)
                if matches!(
                    e.raw_os_error().map(|code| code as u32),
                    Some(ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED | ERROR_BROKEN_PIPE)
                ) => {}
            Err(_) => break,
        }
        if let Err(e) = pipe.disconnect()
            && e.raw_os_error() != Some(ERROR_PIPE_NOT_CONNECTED as i32)
        {
            break;
        }
    }
}
