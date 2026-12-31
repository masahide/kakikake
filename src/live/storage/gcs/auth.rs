//! Acquire an ADC token through the existing Google Cloud CLI installation.
//! No token file, token-bearing command line, shell interpolation or prompts.
use std::env;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use ureq::http::HeaderValue;
use zeroize::Zeroizing;

use super::Fault;

const TTL: Duration = Duration::from_secs(5 * 60);
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_OUTPUT: usize = 16 * 1024;
const BEARER: &[u8] = b"Bearer ";

#[derive(Default)]
pub(super) struct Credentials(Option<(Instant, Zeroizing<Vec<u8>>)>);

impl Credentials {
    pub(super) fn invalidate(&mut self) {
        self.0 = None;
    }

    pub(super) fn header(&mut self) -> Result<HeaderValue, Fault> {
        if self
            .0
            .as_ref()
            .is_none_or(|(issued, _)| issued.elapsed() >= TTL)
        {
            self.invalidate();
            self.0 = Some((Instant::now(), capture(&mut gcloud()?, TIMEOUT)?));
        }
        let (_, value) = self.0.as_ref().ok_or(Fault::Auth)?;
        let mut header = HeaderValue::from_bytes(value).map_err(|_| Fault::Auth)?;
        header.set_sensitive(true);
        Ok(header)
    }
}

fn gcloud() -> Result<Command, Fault> {
    #[cfg(windows)]
    let names = ["gcloud.exe", "gcloud.cmd"];
    #[cfg(not(windows))]
    let names = ["gcloud"];
    // Do not let Windows search an arbitrary working directory (e.g. a vault).
    let path = env::var_os("PATH").ok_or(Fault::Auth)?;
    let exe = env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| names.into_iter().map(move |name| dir.join(name)))
        .find(|candidate| candidate.is_file())
        .ok_or(Fault::Auth)?;
    let mut command = Command::new(&exe);
    command
        .current_dir(exe.parent().ok_or(Fault::Auth)?)
        .args([
            "auth",
            "application-default",
            "print-access-token",
            "--quiet",
            "--verbosity=none",
        ])
        .env("CLOUDSDK_CORE_DISABLE_FILE_LOGGING", "true")
        .env("CLOUDSDK_CORE_LOG_HTTP", "false")
        .env("CLOUDSDK_COMPONENT_MANAGER_DISABLE_UPDATE_CHECK", "true")
        .env("CLOUDSDK_CORE_DISABLE_USAGE_REPORTING", "true");
    Ok(command)
}

// Start the wrapper suspended so it cannot launch Python before it belongs
// to our job. Closing the sole job handle also stops children retaining stdout.
#[cfg(windows)]
fn spawn_in_job(
    command: &mut Command,
) -> Result<(std::process::Child, std::os::windows::io::OwnedHandle), Fault> {
    use std::os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::{ChildExt, CommandExt},
    };
    use std::ptr::null;
    use windows_sys::Win32::System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED, ResumeThread},
    };

    // SAFETY: An unnamed, non-inheritable job. Transfer ownership exactly once.
    let handle = unsafe { CreateJobObjectW(null(), null()) };
    if handle.is_null() {
        return Err(Fault::Unavailable);
    }
    // SAFETY: CreateJobObjectW returned a fresh, non-null handle.
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: The limits value matches the information class and lives through the call.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    } == 0
    {
        return Err(Fault::Unavailable);
    }
    let mut child = command
        .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
        .spawn()
        .map_err(|_| Fault::Auth)?;
    // SAFETY: Both handles remain owned here. Resume the suspended main
    // thread exactly once, and only after successful job assignment.
    let started = unsafe {
        AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) != 0
            && ResumeThread(child.main_thread_handle().as_raw_handle()) == 1
    };
    if !started {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Fault::Unavailable);
    }
    Ok((child, job))
}

fn capture(command: &mut Command, timeout: Duration) -> Result<Zeroizing<Vec<u8>>, Fault> {
    let start = Instant::now();
    command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    #[cfg(windows)]
    let (mut child, job) = spawn_in_job(command)?;
    #[cfg(not(windows))]
    let mut child = command.spawn().map_err(|_| Fault::Auth)?;
    let result = (|| {
        let pipe = child.stdout.take().ok_or(Fault::Auth)?;
        // Drain concurrently so a full pipe cannot block the child. Also cap
        // the wait for EOF in case a wrapper passes stdout to a subprocess.
        let (send, recv) = mpsc::sync_channel(1);
        thread::Builder::new()
            .spawn(move || {
                let _ = send.send(read_token(pipe));
            })
            .map_err(|_| Fault::Unavailable)?;
        let output = recv
            .recv_timeout(timeout.saturating_sub(start.elapsed()))
            .map_err(|_| Fault::Unavailable)??;
        loop {
            if let Some(status) = child.try_wait().map_err(|_| Fault::Unavailable)? {
                return status.success().then_some(output).ok_or(Fault::Auth);
            }
            if start.elapsed() >= timeout {
                return Err(Fault::Unavailable);
            }
            thread::sleep(Duration::from_millis(10));
        }
    })();
    #[cfg(windows)]
    drop(job);
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn read_token(pipe: impl Read) -> Result<Zeroizing<Vec<u8>>, Fault> {
    let mut value = Zeroizing::new(Vec::with_capacity(BEARER.len() + MAX_OUTPUT + 1));
    value.extend_from_slice(BEARER);
    let size = pipe
        .take(MAX_OUTPUT as u64 + 1)
        .read_to_end(&mut value)
        .map_err(|_| Fault::Auth)?;
    if size > MAX_OUTPUT {
        return Err(Fault::Auth);
    }
    if value.last() == Some(&b'\n') {
        value.pop();
        if value.last() == Some(&b'\r') {
            value.pop();
        }
    }
    let token = &value[BEARER.len()..];
    if token.is_empty()
        || !token
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(b))
    {
        return Err(Fault::Auth);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_one_bounded_token_and_marks_it_sensitive() {
        for bytes in [
            b"".as_slice(),
            b"\n",
            b"extra text",
            b"a\nb",
            b"ok\r\nX: no",
            &vec![b'x'; MAX_OUTPUT + 1],
        ] {
            assert!(matches!(read_token(bytes), Err(Fault::Auth)));
        }
        let value = read_token(b"test._-~+/=\r\n".as_slice()).unwrap();
        let mut creds = Credentials(Some((Instant::now(), value)));
        let header = creds.header().unwrap();
        assert!(header.is_sensitive());
        assert_eq!(header.as_bytes(), b"Bearer test._-~+/=");
        creds.invalidate();
        assert!(creds.0.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn timeout_also_stops_the_wrappers_child() {
        use std::fs::{self, File};
        use std::os::windows::fs::OpenOptionsExt;
        use std::path::Path;
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/eng-gcs");
        let name = format!(
            "{}::timeout_also_stops_the_wrappers_child",
            module_path!().split_once("::").unwrap().1
        );
        // The child is this same test binary, with no Google CLI or network.
        if env::var("KAKIKAKE_TEST_CHILD").as_ref() == Ok(&name) {
            assert_eq!(env::current_dir().unwrap().parent(), Some(base.as_path()));
            let lock = File::options()
                .create_new(true)
                .write(true)
                .share_mode(0)
                .open("lock")
                .unwrap();
            thread::sleep(Duration::from_secs(10));
            drop(lock);
            return;
        }
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::tempdir_in(base).unwrap();
        let wrapper = dir.path().join("wrapper.cmd");
        fs::write(
            &wrapper,
            b"@echo off\r\n\"%KAKIKAKE_TEST_BIN%\" --exact \"%KAKIKAKE_TEST_CHILD%\"\r\n",
        )
        .unwrap();
        let mut cmd = Command::new(wrapper);
        cmd.current_dir(dir.path())
            .env("KAKIKAKE_TEST_CHILD", name)
            .env("KAKIKAKE_TEST_BIN", env::current_exe().unwrap());
        assert!(matches!(
            capture(&mut cmd, Duration::from_secs(2)),
            Err(Fault::Unavailable)
        ));
        // The job terminates asynchronously. The exclusive lock must have
        // been created, and released well before the child's own deadline.
        let start = Instant::now();
        while File::open(dir.path().join("lock")).is_err() {
            assert!(start.elapsed() < Duration::from_secs(1));
            thread::sleep(Duration::from_millis(10));
        }
    }
}
