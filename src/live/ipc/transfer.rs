//! 1フレームはリトルエンディアン u32 の長さと、そのバイト数の本文。
use super::{checked, event};
use std::{
    io::{self, ErrorKind},
    os::windows::io::{AsRawHandle, OwnedHandle},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::{ReadFile, WriteFile},
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Pipes::{ConnectNamedPipe, DisconnectNamedPipe},
        Threading::{INFINITE, ResetEvent, WaitForMultipleObjects},
    },
};

#[derive(Clone, Copy)]
pub(super) struct Wait<'a> {
    pub until: Option<Instant>,
    pub stop: Option<&'a OwnedHandle>,
}

impl Wait<'_> {
    pub fn until(end: Instant) -> Self {
        Self {
            until: Some(end),
            stop: None,
        }
    }

    pub fn millis(self) -> u32 {
        self.until.map_or(INFINITE, |end| {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                0
            } else {
                left.as_millis().clamp(1, (INFINITE - 1) as u128) as u32
            }
        })
    }
}

enum Operation<'a> {
    Connect,
    Read(&'a mut [u8]),
    Write(&'a [u8]),
}

pub(super) struct Pipe {
    pub file: OwnedHandle,
    ready: OwnedHandle,
}

impl Pipe {
    pub fn new(file: OwnedHandle) -> io::Result<Self> {
        Ok(Self {
            file,
            ready: event()?,
        })
    }

    pub fn accept(&mut self, stop: &OwnedHandle) -> io::Result<()> {
        self.run(
            Operation::Connect,
            Wait {
                until: None,
                stop: Some(stop),
            },
        )
        .map(|_| ())
    }

    pub fn disconnect(&mut self) -> io::Result<()> {
        // SAFETY: この時点で保留中の I/O はない。インスタンスは閉じずに再利用する。
        checked(unsafe { DisconnectNamedPipe(self.file.as_raw_handle()) })
    }

    /// 接続ごとに同時に行う操作は1つ。キャンセル時も OS がバッファを手放すまで戻らない。
    fn run(&mut self, op: Operation<'_>, wait: Wait<'_>) -> io::Result<usize> {
        if wait.millis() == 0 {
            return Err(ErrorKind::TimedOut.into());
        }
        let file = self.file.as_raw_handle();
        let event = self.ready.as_raw_handle();
        let mut overlapped = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        let raw = &raw mut overlapped;
        let mut count = 0;
        let connecting = matches!(op, Operation::Connect);
        let mut events = [event, event];
        let n = if let Some(stop) = wait.stop {
            events[1] = stop.as_raw_handle();
            2
        } else {
            1
        };
        // SAFETY: ハンドル、OVERLAPPED とバッファは完了までここで保持する。
        // pending の場合、失敗経路を含め必ず完了を回収してから関数を抜ける。
        unsafe {
            checked(ResetEvent(event))?;
            let ok = match op {
                Operation::Connect => ConnectNamedPipe(file, raw),
                Operation::Read(buf) => {
                    ReadFile(file, buf.as_mut_ptr(), buf.len() as u32, &mut count, raw)
                }
                Operation::Write(buf) => {
                    WriteFile(file, buf.as_ptr(), buf.len() as u32, &mut count, raw)
                }
            };
            if ok != 0 {
                return Ok(count as usize);
            }
            let error = io::Error::last_os_error();
            match error.raw_os_error().map(|code| code as u32) {
                Some(ERROR_PIPE_CONNECTED) if connecting => return Ok(0),
                Some(ERROR_IO_PENDING) => {}
                _ => return Err(error),
            }
            let result = WaitForMultipleObjects(n, events.as_ptr(), 0, wait.millis());
            if result != WAIT_OBJECT_0 {
                let error = match result {
                    WAIT_TIMEOUT => ErrorKind::TimedOut.into(),
                    1 => ErrorKind::Interrupted.into(),
                    _ => io::Error::last_os_error(),
                };
                // 完了との競合で CancelIoEx が失敗しても、先に完了を回収する。
                CancelIoEx(file, raw);
                GetOverlappedResult(file, raw, &mut count, 1);
                return Err(error);
            }
            checked(GetOverlappedResult(file, raw, &mut count, 0))?;
        }
        Ok(count as usize)
    }

    fn read_exact(&mut self, buf: &mut [u8], wait: Wait<'_>) -> io::Result<()> {
        for chunk in buf.chunks_mut(65536) {
            let mut rest = chunk;
            while !rest.is_empty() {
                let n = self.run(Operation::Read(rest), wait)?;
                if n == 0 {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                rest = &mut rest[n..];
            }
        }
        Ok(())
    }

    fn write_all(&mut self, buf: &[u8], wait: Wait<'_>) -> io::Result<()> {
        for mut rest in buf.chunks(65536) {
            while !rest.is_empty() {
                let n = self.run(Operation::Write(rest), wait)?;
                if n == 0 {
                    return Err(ErrorKind::WriteZero.into());
                }
                rest = &rest[n..];
            }
        }
        Ok(())
    }

    pub fn receive(&mut self, max: usize, wait: Wait<'_>) -> io::Result<Vec<u8>> {
        let mut header = [0; 4];
        self.read_exact(&mut header, wait)?;
        let len = u32::from_le_bytes(header) as usize;
        if len > max {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0; len];
        self.read_exact(&mut bytes, wait)?;
        Ok(bytes)
    }

    pub fn send(&mut self, bytes: &[u8], max: usize, wait: Wait<'_>) -> io::Result<()> {
        if bytes.len() > max {
            return Err(ErrorKind::InvalidInput.into());
        }
        self.write_all(&(bytes.len() as u32).to_le_bytes(), wait)?;
        self.write_all(bytes, wait)
    }

    /// 応答の未読部分を DisconnectNamedPipe で捨てないよう、受信後のクローズを
    /// 期限付きで待つ。応答を読まない相手でも FlushFileBuffers で停止し続けない。
    pub fn wait_for_close(&mut self, wait: Wait<'_>) {
        let _ = self.run(Operation::Read(&mut [0]), wait);
    }
}
