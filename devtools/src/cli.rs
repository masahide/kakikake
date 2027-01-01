//! Run the compiled CLI with isolated state and no inherited cloud credentials.
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    thread,
    time::Duration,
};
use wait_timeout::ChildExt;

pub fn p(path: &Path) -> &str {
    path.to_str().expect("devtools paths must be UTF-8")
}

pub fn executable(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    ensure!(path.is_file(), "expected executable: {}", path.display());
    Ok(path)
}

pub fn temp(prefix: &str) -> Result<tempfile::TempDir> {
    let dir = env::temp_dir();
    #[cfg(unix)]
    let dir = dir.canonicalize()?;
    Ok(tempfile::Builder::new().prefix(prefix).tempdir_in(dir)?)
}

pub fn command(tool: impl AsRef<std::ffi::OsStr>, base: &Path, git: bool) -> Command {
    let mut cmd = Command::new(tool);
    cmd.current_dir(base).env_clear();
    for k in ["SystemRoot", "WINDIR", "SystemDrive"] {
        if let Some(v) = env::var_os(k) {
            cmd.env(k, v);
        }
    }
    if git {
        for k in ["PATH", "PATHEXT", "COMSPEC", "ProgramFiles"] {
            if let Some(v) = env::var_os(k) {
                cmd.env(k, v);
            }
        }
        cmd.env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never");
        #[cfg(unix)]
        cmd.env(
            "LANG",
            env::var_os("LANG").unwrap_or_else(|| "C.UTF-8".into()),
        );
    }
    for k in ["TEMP", "TMP", "TMPDIR", "HOME", "USERPROFILE"] {
        cmd.env(k, base);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    cmd
}

pub fn spawn(cmd: &mut Command, piped: bool) -> Result<Child> {
    cmd.stdin(if piped { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("start {:?}", cmd.get_program()))
}

pub fn terminate(child: &mut Child) -> Result<()> {
    if child.try_wait()?.is_none() {
        child.kill()?;
        child
            .wait_timeout(Duration::from_secs(10))?
            .context("child did not stop")?;
    }
    Ok(())
}

fn drain(mut stream: impl Read) -> std::io::Result<Vec<u8>> {
    let mut bytes = vec![];
    stream.read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn collect(child: &mut Child, input: &[u8], seconds: u64) -> Result<Output> {
    let stdout = child.stdout.take().context("stdout")?;
    let stderr = child.stderr.take().context("stderr")?;
    let stdin = child.stdin.take();
    thread::scope(|s| {
        let out = s.spawn(move || drain(stdout));
        let err = s.spawn(move || drain(stderr));
        let writer = s.spawn(move || match stdin {
            Some(mut pipe) => pipe.write_all(input),
            None => Ok(()),
        });
        let Some(status) = child.wait_timeout(Duration::from_secs(seconds))? else {
            terminate(child)?;
            bail!("process timed out after {seconds}s");
        };
        let stdout = out.join().unwrap()?;
        let stderr = err.join().unwrap()?;
        if let Err(e) = writer.join().unwrap()
            && e.kind() != std::io::ErrorKind::BrokenPipe
        {
            return Err(e.into());
        }
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    })
}

pub fn run(cmd: &mut Command, input: &[u8], seconds: u64) -> Result<Output> {
    collect(&mut spawn(cmd, true)?, input, seconds)
        .with_context(|| format!("run {:?}", cmd.get_program()))
}

pub fn git(base: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = run(command("git", base, true).args(args), &[], 180)?;
    ensure!(
        output.status.success(),
        "git {}: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

pub fn bare(base: &Path, path: &Path) -> Result<()> {
    git(
        base,
        &[
            "init",
            "--bare",
            "--quiet",
            "--template=",
            "--object-format=sha1",
            p(path),
        ],
    )?;
    Ok(())
}

pub fn json(output: Output, expected: i32, action: &str) -> Result<Value> {
    let doc: Value = serde_json::from_slice(&output.stdout).with_context(|| {
        format!(
            "{action}: {:?}, stderr: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        )
    })?;
    ensure!(
        output.status.code() == Some(expected)
            && output.stderr.is_empty()
            && doc["schema_version"] == 1,
        "{action}: expected {expected}, got {:?}, schema {}, error {}, stderr: {}",
        output.status.code(),
        doc["schema_version"],
        doc["error"]["code"],
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(doc)
}

pub fn string(value: &Value) -> Result<&str> {
    value.as_str().context("expected string in CLI output")
}

pub fn items(value: &Value) -> Result<&[Value]> {
    Ok(value["items"]
        .as_array()
        .context("expected items in CLI output")?)
}

pub fn reference(value: &Value) -> Result<String> {
    Ok(string(&value["ref"])?.to_owned())
}

#[derive(Clone)]
pub struct Cli {
    pub exe: PathBuf,
    pub base: PathBuf,
    pub root: PathBuf,
    pub home: PathBuf,
    pub git: bool,
    pub language: Option<&'static str>,
    pub timeout: u64,
}
impl Cli {
    pub fn new(exe: &Path, base: &Path, device: &str) -> Self {
        Self {
            exe: exe.into(),
            base: base.into(),
            root: base.join(device),
            home: base.join(format!("home-{device}")),
            git: true,
            language: None,
            timeout: 45,
        }
    }
    pub fn command(&self, args: &[&str], detached: bool) -> Command {
        let mut cmd = command(&self.exe, &self.base, self.git);
        cmd.env("KAKIKAKE_HOME", &self.home);
        if let Some(language) = self.language {
            cmd.env("KAKIKAKE_LANG", language);
        }
        if !detached && !matches!(args, ["vault", "init" | "join", ..]) {
            cmd.arg("--vault").arg(&self.root);
        }
        cmd.args(args).arg("--json");
        cmd
    }
    pub fn call(
        &self,
        args: &[&str],
        input: &[u8],
        expected: i32,
        detached: bool,
    ) -> Result<Value> {
        let stdout = run(&mut self.command(args, detached), input, self.timeout)?;
        json(stdout, expected, args[0])
            .with_context(|| format!("{} {}", self.root.display(), args.join(" ")))
    }
    pub fn run(&self, args: &[&str]) -> Result<Value> {
        self.expect(args, 0)
    }
    pub fn expect(&self, args: &[&str], expected: i32) -> Result<Value> {
        self.call(args, &[], expected, false)
    }
    pub fn sync(&self) -> Result<Value> {
        self.run(&["sync"])
    }
    pub fn confirm(&self, args: &[&str], expected: i32) -> Result<Value> {
        let preview = self.run(&[args, &["--preview"]].concat())?;
        self.expect(
            &[args, &["--confirm", string(&preview["confirmation_id"])?]].concat(),
            expected,
        )
    }
    pub fn add(&self, kind: &str, target: &str, text: &str) -> Result<String> {
        reference(&self.call(&["add", kind, target, "--stdin"], text.as_bytes(), 0, false)?)
    }
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        Ok(fs::read(self.root.join(name))?)
    }
}
