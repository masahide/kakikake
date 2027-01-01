//! Bounded, shell-free calls to setup tools. Keep child diagnostics out of CLI output.
use super::{Error, Result};
use std::{
    env,
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

pub(super) fn executable(name: &str) -> Option<PathBuf> {
    let filename = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|dir| dir.join(&filename))
        .find(|p| p.is_file())
}

pub(super) fn capture(
    cmd: Command,
    input: Option<&[u8]>,
    limit: usize,
    failure: Error,
) -> Result<Zeroizing<Vec<u8>>> {
    let (ok, data) = capture_status(cmd, input, limit, failure)?;
    ok.then_some(data).ok_or(failure)
}

// gh api returns structured GraphQL errors on stdout even on a nonzero exit.
pub(super) fn capture_status(
    mut cmd: Command,
    input: Option<&[u8]>,
    limit: usize,
    failure: Error,
) -> Result<(bool, Zeroizing<Vec<u8>>)> {
    let timeout = Duration::from_secs(120);
    let start = Instant::now();
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failure)?;
    let result = (|| {
        let stdout = child.stdout.take().ok_or(failure)?;
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .spawn(move || {
                let mut data = Zeroizing::new(Vec::with_capacity(4096));
                let read = stdout.take((limit + 1) as u64).read_to_end(&mut data);
                let _ = tx.send(match read {
                    Ok(n) if n <= limit => Ok(data),
                    _ => Err(failure),
                });
            })
            .map_err(|_| failure)?;
        // 同期キー・復元キーの固定長レコードを一つだけ書き、直ちに EOF を渡す。
        if let Some(bytes) = input {
            child
                .stdin
                .take()
                .ok_or(failure)?
                .write_all(bytes)
                .map_err(|_| failure)?;
        }
        let data = rx
            .recv_timeout(timeout.saturating_sub(start.elapsed()))
            .map_err(|_| failure)??;
        loop {
            if let Some(status) = child.try_wait().map_err(|_| failure)? {
                return Ok((status.success(), data));
            }
            if start.elapsed() >= timeout {
                return Err(failure);
            }
            thread::sleep(Duration::from_millis(10));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
