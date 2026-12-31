//! 1 接続 1 要求。接続から送信まで、応答の受信までにそれぞれ期限を設ける。
#[path = "unix/endpoint.rs"]
mod endpoint;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use endpoint::{Name, verify_peer};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    process::geteuid,
};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::Shutdown,
    os::{fd::AsFd, unix::net::UnixStream},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const REQUEST: usize = 20 * 1024 * 1024;
const RESPONSE: usize = 128 * 1024 * 1024;
const IO_LIMIT: Duration = Duration::from_secs(5);
const REPLY_LIMIT: Duration = Duration::from_secs(300);

fn wait(
    fd: &impl AsFd,
    interest: PollFlags,
    until: Option<Instant>,
    stop: Option<&UnixStream>,
) -> io::Result<()> {
    let socket = PollFd::new(fd, interest);
    let mut fds = [socket.clone(), socket];
    let count = if let Some(signal) = stop {
        fds[1] = PollFd::new(signal, PollFlags::IN);
        2
    } else {
        1
    };
    loop {
        let timeout = match until {
            Some(end) => {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(ErrorKind::TimedOut.into());
                }
                Some(Timespec::try_from(left).map_err(|_| ErrorKind::InvalidInput)?)
            }
            None => None,
        };
        match poll(&mut fds[..count], timeout.as_ref()) {
            Err(Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
            Ok(0) => return Err(ErrorKind::TimedOut.into()),
            Ok(_) if !fds[1].revents().is_empty() => {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            Ok(_) => return Ok(()),
        }
    }
}

// 分割受信のたびに期限を延ばさない。長さも本文も同じ期限で扱う。
struct Frame<'a> {
    socket: &'a UnixStream,
    until: Instant,
    stop: Option<&'a UnixStream>,
}

impl Frame<'_> {
    fn transfer(
        &self,
        interest: PollFlags,
        mut operation: impl FnMut(&UnixStream) -> io::Result<usize>,
    ) -> io::Result<usize> {
        loop {
            wait(self.socket, interest, Some(self.until), self.stop)?;
            match operation(self.socket) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                other => return other,
            }
        }
    }

    fn receive(&mut self, max: usize) -> io::Result<Vec<u8>> {
        let mut header = [0; 4];
        self.read_exact(&mut header)?;
        let len = u32::from_le_bytes(header) as usize;
        if len > max {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0; len];
        self.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    fn send(&mut self, bytes: &[u8], max: usize) -> io::Result<()> {
        if bytes.len() > max {
            return Err(ErrorKind::InvalidInput.into());
        }
        self.write_all(&(bytes.len() as u32).to_le_bytes())?;
        self.write_all(bytes)
    }
}

impl Read for Frame<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.transfer(PollFlags::IN, |mut s| s.read(buf))
    }
}

impl Write for Frame<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.transfer(PollFlags::OUT, |mut s| s.write(buf))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn server_exe(name: &str) -> io::Result<std::path::PathBuf> {
    let socket = Name::new(name)?.connect(Instant::now() + IO_LIMIT)?;
    verify_peer(&socket, geteuid().as_raw())?;
    #[cfg(target_os = "linux")]
    {
        let pid = rustix::net::sockopt::socket_peercred(&socket)?
            .pid
            .as_raw_pid();
        std::fs::read_link(format!("/proc/{pid}/exe"))
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::{fd::AsRawFd, unix::ffi::OsStringExt};
        let mut pid: libc::pid_t = 0;
        let mut len = size_of_val(&pid) as libc::socklen_t;
        let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: the connected socket stays open. Both output buffers are
        // writable for the exact sizes passed to the kernel.
        unsafe {
            if libc::getsockopt(
                socket.as_raw_fd(),
                libc::SOL_LOCAL,
                libc::LOCAL_PEERPID,
                (&raw mut pid).cast(),
                &mut len,
            ) != 0
                || pid <= 0
            {
                return Err(io::Error::last_os_error());
            }
            let n = libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32);
            if n <= 0 {
                return Err(io::Error::last_os_error());
            }
            path.truncate(n as usize);
        }
        Ok(std::ffi::OsString::from_vec(path).into())
    }
}

pub fn call(name: &str, req: &[u8]) -> io::Result<Vec<u8>> {
    exchange(
        &Name::new(name)?,
        geteuid().as_raw(),
        req,
        IO_LIMIT,
        REPLY_LIMIT,
    )
}

fn exchange(
    name: &Name,
    uid: u32,
    req: &[u8],
    write_limit: Duration,
    reply_limit: Duration,
) -> io::Result<Vec<u8>> {
    if req.len() > REQUEST {
        return Err(ErrorKind::InvalidInput.into());
    }
    let until = Instant::now() + write_limit;
    let socket = name.connect(until)?;
    verify_peer(&socket, uid)?;
    let mut frame = Frame {
        socket: &socket,
        until,
        stop: None,
    };
    frame.send(req, REQUEST)?;
    frame.until = Instant::now() + reply_limit;
    frame.receive(RESPONSE)
}

pub struct Server {
    stop: UnixStream,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.stop.shutdown(Shutdown::Both);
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
    let listener = Name::new(name)?.bind()?;
    let (stop, signal) = UnixStream::pair()?;
    let worker = thread::Builder::new()
        .name("kakikake-ipc".into())
        .spawn(move || serve(listener, signal, limit, handle))?;
    Ok(Server {
        stop,
        worker: Some(worker),
    })
}

fn serve(
    listener: endpoint::Listener,
    signal: UnixStream,
    limit: Duration,
    handle: impl Fn(Vec<u8>) -> Vec<u8>,
) {
    while wait(&listener.socket, PollFlags::IN, None, Some(&signal)).is_ok() {
        let socket = match listener.socket.accept() {
            Ok((socket, _)) => socket,
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::ConnectionAborted
                ) =>
            {
                continue;
            }
            Err(_) => break,
        };
        if verify_peer(&socket, geteuid().as_raw()).is_err()
            || socket.set_nonblocking(true).is_err()
        {
            continue;
        }
        let mut frame = Frame {
            socket: &socket,
            until: Instant::now() + limit,
            stop: Some(&signal),
        };
        if let Ok(req) = frame.receive(REQUEST) {
            // 停止要求を受理した後は最終照合が済み、応答を送るまで待つ。
            let response = handle(req);
            frame.stop = None;
            frame.until = Instant::now() + limit;
            let _ = frame.send(&response, RESPONSE);
        }
    }
}
