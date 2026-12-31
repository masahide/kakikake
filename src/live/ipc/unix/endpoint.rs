//! 接続名を本人確認に使わない。要求を送る前、受け取る前に相手の実効 UID を調べる。
use super::{PollFlags, wait};
use crate::cli::live::model;
use rustix::io::Errno;
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketType};
use std::{
    io::{self, ErrorKind},
    os::unix::net::{UnixListener, UnixStream},
    time::Instant,
};

pub(super) struct Name {
    addr: SocketAddrUnix,
    #[cfg(target_os = "macos")]
    dir: std::path::PathBuf,
}

impl Name {
    pub fn new(ticket: &str) -> io::Result<Self> {
        if !model::valid_id(ticket) {
            return Err(ErrorKind::InvalidInput.into());
        }
        // ソケット名の一覧には、要求の照合に使うセッション ID を出さない。
        let name = format!("kakikake-{}", model::digest(ticket.as_bytes()));
        #[cfg(target_os = "linux")]
        {
            // 抽象名前空間なら異常終了でも最後の fd とともに名前が消える。
            Ok(Self {
                addr: SocketAddrUnix::new_abstract_name(name.as_bytes())?,
            })
        }
        #[cfg(target_os = "macos")]
        {
            // 通常のデータフォルダの絶対パスは sockaddr_un に収まらないことがある。
            let dir = std::path::Path::new("/private/tmp").join(name);
            Ok(Self {
                addr: SocketAddrUnix::new(dir.join("ipc"))?,
                dir,
            })
        }
    }

    pub fn bind(&self) -> io::Result<Listener> {
        #[cfg(target_os = "macos")]
        let dir = {
            use std::{fs, os::unix::fs::DirBuilderExt};
            // 既存名を消したり再利用したりしない。次回の起動には新しい ID が付く。
            fs::DirBuilder::new().mode(0o700).create(&self.dir)?;
            PrivateDir(self.dir.clone())
        };
        let socket = socket()?;
        net::bind(&socket, &self.addr)?;
        net::listen(&socket, 64)?;
        Ok(Listener {
            socket: UnixListener::from(socket),
            #[cfg(target_os = "macos")]
            _dir: dir,
        })
    }

    pub fn connect(&self, until: Instant) -> io::Result<UnixStream> {
        let stream = UnixStream::from(socket()?);
        match net::connect(&stream, &self.addr) {
            Ok(()) => {}
            Err(Errno::INPROGRESS) => {
                wait(&stream, PollFlags::OUT, Some(until), None)?;
                net::sockopt::socket_error(&stream)??;
            }
            Err(e) => return Err(e.into()),
        }
        Ok(stream)
    }
}

fn socket() -> io::Result<std::os::fd::OwnedFd> {
    #[cfg(target_os = "linux")]
    {
        use net::SocketFlags;
        Ok(net::socket_with(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            None,
        )?)
    }
    #[cfg(target_os = "macos")]
    {
        use rustix::io::{FdFlags, fcntl_setfd, ioctl_fionbio};
        let fd = net::socket(AddressFamily::UNIX, SocketType::STREAM, None)?;
        fcntl_setfd(&fd, FdFlags::CLOEXEC)?;
        ioctl_fionbio(&fd, true)?;
        net::sockopt::set_socket_nosigpipe(&fd, true)?;
        Ok(fd)
    }
}

pub(super) struct Listener {
    pub socket: UnixListener,
    #[cfg(target_os = "macos")]
    _dir: PrivateDir,
}

#[cfg(target_os = "macos")]
struct PrivateDir(std::path::PathBuf);

#[cfg(target_os = "macos")]
impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("ipc"));
        let _ = std::fs::remove_dir(&self.0);
    }
}

#[cfg(target_os = "linux")]
fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    Ok(net::sockopt::socket_peercred(stream)?.uid.as_raw())
}

#[cfg(target_os = "macos")]
fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn getpeereid(fd: i32, uid: *mut u32, gid: *mut u32) -> i32;
    }
    let (mut user, mut group) = (0, 0);
    // SAFETY: 接続済み fd を保持し、macOS の uid_t と gid_t の出力領域を渡す。
    if unsafe { getpeereid(stream.as_raw_fd(), &mut user, &mut group) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(user)
}

pub(super) fn verify_peer(stream: &UnixStream, uid: u32) -> io::Result<()> {
    if peer_uid(stream)? != uid {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(())
}
