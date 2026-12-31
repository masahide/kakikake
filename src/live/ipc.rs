//! バックグラウンドプロセスとのローカル通信。1接続につき要求・応答各1回、再送なし。
#[cfg(windows)]
#[path = "ipc/windows.rs"]
mod platform;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "ipc/unix.rs"]
mod platform;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod platform {
    use std::io;

    pub struct Server {
        _private: (),
    }

    pub fn server_exe(_: &str) -> io::Result<std::path::PathBuf> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn call(_: &str, _: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn listen(_: &str, _: impl Fn(Vec<u8>) -> Vec<u8> + Send + 'static) -> io::Result<Server> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub use platform::{Server, call, listen, server_exe};
