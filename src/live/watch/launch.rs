//! バックグラウンドの記録を起動する。親CLIの出力パイプを子に渡さない。
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
use super::Error;
use super::{Path, Result, Watch};
#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{
        CREATE_NO_WINDOW, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW, WaitForSingleObject,
    },
};

pub struct Process {
    #[cfg(windows)]
    handle: OwnedHandle,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    child: std::cell::RefCell<std::process::Child>,
}

impl Process {
    #[cfg(windows)]
    pub fn spawn(dir: &Path, root: &Path, opts: &Watch) -> Result<Self> {
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::null;
        let exe = std::env::current_exe()?;
        let arg = |p: &Path| -> Result<String> {
            let s = p.to_str().ok_or(Error::Invalid)?;
            if s.contains(['"', '\0']) || s.ends_with('\\') {
                return Err(Error::Invalid);
            }
            Ok(format!("\"{s}\""))
        };
        let mut line = format!(
            "{} --vault {} watch background --interval-ms {} --sync-interval-secs {}",
            arg(&exe)?,
            arg(root)?,
            opts.interval_ms,
            opts.sync_interval_secs
        )
        .encode_utf16()
        .chain([0])
        .collect::<Vec<_>>();
        if line.len() > 32767 {
            return Err(Error::Invalid);
        }
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let application = wide(&exe);
        let cwd = wide(dir);
        let mut info = PROCESS_INFORMATION::default();
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        // SAFETY: 固定の絶対実行パスと NUL で終端した書換可能なコマンド行を保持。
        // bInheritHandles=FALSE により、呼出元が結果を最後まで読めるようにする。
        let ok = unsafe {
            CreateProcessW(
                application.as_ptr(),
                line.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_NO_WINDOW,
                null(),
                cwd.as_ptr(),
                &startup,
                &mut info,
            )
        };
        if ok == 0 {
            return Err(Error::Io);
        }
        // SAFETY: 成功時のみ返される二つの所有ハンドルをそれぞれ一度だけ受け取る。
        let (handle, _thread) = unsafe {
            (
                OwnedHandle::from_raw_handle(info.hProcess),
                OwnedHandle::from_raw_handle(info.hThread),
            )
        };
        Ok(Self { handle })
    }
    #[cfg(windows)]
    pub fn exited(&self) -> Result<bool> {
        // SAFETY: 生存確認の間も自身がプロセスのハンドルを所有する。
        match unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) } {
            WAIT_TIMEOUT => Ok(false),
            WAIT_OBJECT_0 => Ok(true),
            _ => Err(Error::Io),
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn spawn(dir: &Path, root: &Path, opts: &Watch) -> Result<Self> {
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};
        let mut command = Command::new(std::env::current_exe()?);
        command
            .current_dir(dir)
            .arg("--vault")
            .arg(root)
            .args(["watch", "background", "--interval-ms"])
            .arg(opts.interval_ms.to_string())
            .arg("--sync-interval-secs")
            .arg(opts.sync_interval_secs.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: fork と exec の間では、端末から切り離す setsid だけを実行する。
        // 失敗時も確保やログ出力はせず errno を親へ返す。
        unsafe {
            command.pre_exec(|| rustix::process::setsid().map(|_| ()).map_err(Into::into));
        }
        Ok(Self {
            child: std::cell::RefCell::new(command.spawn()?),
        })
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn exited(&self) -> Result<bool> {
        Ok(self.child.borrow_mut().try_wait()?.is_some())
    }

    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    pub fn spawn(_: &Path, _: &Path, _: &Watch) -> Result<Self> {
        Err(Error::Invalid)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    pub fn exited(&self) -> Result<bool> {
        Err(Error::Invalid)
    }
}
