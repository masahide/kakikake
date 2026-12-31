//! Git とその通信プロセスを制限し、診断は固定したエラーだけに変換する。

use super::Fault;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const DIAGNOSTIC_LIMIT: usize = 64 * 1024;

fn capture(stream: impl Read, limit: usize) -> Result<Vec<u8>, Fault> {
    let mut bytes = Vec::new();
    stream
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Fault::Unavailable)?;
    if bytes.len() > limit {
        return Err(Fault::Quota);
    }
    Ok(bytes)
}

fn failure(diagnostic: &[u8]) -> Fault {
    // Git、接続先、認証ヘルパーの出力には秘密情報やローカルのパスが混ざる。
    let message = String::from_utf8_lossy(diagnostic).to_ascii_lowercase();
    if [
        "authentication failed",
        "permission denied",
        "access denied",
        "could not read username",
        "terminal prompts disabled",
        "host key verification failed",
        "repository not found",
        "error: 401",
        "error: 403",
        "protected branch",
        "hook declined",
    ]
    .iter()
    .any(|key| message.contains(key))
    {
        Fault::Auth
    } else if ["quota", "too large", "size limit", "no space left"]
        .iter()
        .any(|key| message.contains(key))
    {
        Fault::Quota
    } else {
        Fault::Unavailable
    }
}

#[cfg(windows)]
fn job(child: &std::process::Child) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};

    // SAFETY: 無名の新規ジョブを一度だけ OwnedHandle に移し、開いたままの子を割り当てる。
    unsafe {
        let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if handle.is_null() {
            return None;
        }
        let job = OwnedHandle::from_raw_handle(handle);
        (AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) != 0).then_some(job)
    }
}

pub(super) enum Missing {
    Exit(i32),
    EmptyListing,
}

pub(super) fn run(
    command: &mut Command,
    input: &[u8],
    limit: usize,
    absent: Option<Missing>,
    timeout: Duration,
) -> Result<Option<Vec<u8>>, Fault> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let start = Instant::now();
    let mut child = command
        .stdin(if input.is_empty() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| Fault::Unavailable)?;
    #[cfg(windows)]
    let job = job(&child);

    // 読み書きのどちらもパイプの空きを待ち得る。待機側では締め切りだけを監視する。
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let output = thread::spawn(move || capture(stdout, limit));
    let errors = thread::spawn(move || capture(stderr, DIAGNOSTIC_LIMIT));
    let writer = child.stdin.take().map(|mut stdin| {
        let data = input.to_owned();
        thread::spawn(move || stdin.write_all(&data))
    });
    let status = loop {
        if start.elapsed() < timeout
            && output.is_finished()
            && errors.is_finished()
            && writer.as_ref().is_none_or(|w| w.is_finished())
            && let Ok(Some(status)) = child.try_wait()
        {
            break status;
        }
        if start.elapsed() >= timeout {
            #[cfg(windows)]
            if let Some(job) = job {
                use std::os::windows::io::AsRawHandle;
                use windows_sys::Win32::System::JobObjects::TerminateJobObject;
                // SAFETY: 所有したジョブだけを対象に、Git が起動した通信処理も停止する。
                unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
            }
            #[cfg(unix)]
            if let Some(pid) = rustix::process::Pid::from_raw(child.id() as i32) {
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(Fault::Unavailable);
        }
        thread::sleep(Duration::from_millis(4));
    };
    let data = output.join().map_err(|_| Fault::Unavailable)??;
    let diagnostic = errors.join().map_err(|_| Fault::Unavailable)??;
    if matches!(absent, Some(Missing::EmptyListing)) && !diagnostic.is_empty() {
        // 破損した ref は一覧から省かれ、警告を出しながら終了0になる場合がある。
        return Err(failure(&diagnostic));
    }
    let missing = match absent {
        Some(Missing::Exit(code)) => status.code() == Some(code),
        Some(Missing::EmptyListing) => status.success(),
        None => false,
    };
    if missing && data.is_empty() && diagnostic.is_empty() {
        return Ok(None);
    }
    if !status.success() {
        return Err(failure(&diagnostic));
    }
    if let Some(writer) = writer {
        writer
            .join()
            .map_err(|_| Fault::Unavailable)?
            .map_err(|_| Fault::Unavailable)?;
    }
    Ok(Some(data))
}
