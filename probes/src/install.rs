//! Exercise the rendered install script against the checked archive, offline.
use crate::{
    cli::{self, p},
    files::{digest, names},
    release::Distribution,
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

#[derive(clap::Args)]
pub struct Options {
    #[command(flatten)]
    dist: Distribution,
    /// Optional earlier test build from this checkout. Never download a previous release.
    #[arg(long)]
    baseline: Option<PathBuf>,
}

struct Trial {
    home: PathBuf,
    exe: PathBuf,
    archive: PathBuf,
    shell: &'static str,
    script: String,
}

impl Trial {
    fn command(&self, program: &Path) -> Command {
        let mut cmd = cli::command(program, &self.home, false);
        cmd.env("KAKIKAKE_LANG", "en")
            .env("KAKIKAKE_HOME", self.home.join("data"));
        #[cfg(windows)]
        for key in [
            "PATH",
            "PATHEXT",
            "ProgramFiles",
            "COMSPEC",
            "LOCALAPPDATA",
            "APPDATA",
        ] {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        #[cfg(unix)]
        cmd.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
        cmd
    }

    fn install(&self, archive: &Path, expect_success: bool) -> Result<()> {
        let mut cmd = self.command(Path::new(self.shell));
        cmd.env("TRIAL_ARCHIVE", archive);
        #[cfg(windows)]
        let script = {
            let marker = "$bytes = Get-KakikakeArchive";
            ensure!(
                self.script.matches(marker).count() == 1,
                "Windows transport changed"
            );
            let offline = self.script.replace(
                marker,
                "$bytes = [IO.File]::ReadAllBytes($env:TRIAL_ARCHIVE)",
            );
            let path = self.home.join("trial.ps1");
            fs::write(&path, offline)?;
            cmd.env("TRIAL_INSTALLER", path).args(["-NoLogo","-NonInteractive","-NoProfile","-Command",
                "$ErrorActionPreference = 'Stop'; Invoke-Expression ([IO.File]::ReadAllText($env:TRIAL_INSTALLER))"]);
            String::new()
        };
        #[cfg(unix)]
        let script = {
            ensure!(
                self.script.matches("curl -q ").count() == 1,
                "Unix transport changed"
            );
            let mock = r#"curl() {
    test "$1 $2 $3 $4 $5 $6" = "-q --proto =https --proto-redir =https -fsSL" || exit 32
    while [ "$#" -gt 2 ] && [ "$1" != -o ]; do shift; done
    test "$1" = -o && test "$3" = "$url" || exit 33
    cp "$TRIAL_ARCHIVE" "$2"
}
"#;
            format!("{mock}{}", self.script)
        };
        let result = cli::run(&mut cmd, script.as_bytes(), 180)?;
        ensure!(
            result.status.success() == expect_success,
            "unexpected installer result in {}: {} {}",
            self.shell,
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(())
    }

    fn call(&self, args: &[&str], expected: i32) -> Result<Value> {
        cli::json(
            cli::run(self.command(&self.exe).args(args).arg("--json"), &[], 180)?,
            expected,
            args[0],
        )
    }

    fn session(&self) -> Result<Vec<u8>> {
        let out = cli::run(
            self.command(&self.exe)
                .args(["watch", "upgrade-list", p(&self.exe)]),
            &[],
            60,
        )?;
        ensure!(out.status.success(), "list watches");
        ensure!(
            String::from_utf8_lossy(&out.stdout).contains(":550:123:"),
            "watch intervals"
        );
        Ok(out.stdout)
    }

    fn remove(&self) -> Result<Value> {
        let result = self.call(&["uninstall", "--force"], 0)?;
        ensure!(!self.exe.try_exists()?, "fixed path not removed");
        for entry in result["cleanup_pending"]
            .as_array()
            .context("pending files")?
        {
            let path = Path::new(cli::string(&entry["path"])?);
            let start = Instant::now();
            while path.try_exists()? {
                ensure!(
                    start.elapsed() < Duration::from_secs(30),
                    "deferred cleanup"
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Ok(result)
    }

    fn check(&self, version: &str, baseline: Option<&Path>) -> Result<()> {
        let bin = self.exe.parent().context("bin")?;
        let bad = self.home.join("truncated");
        fs::write(&bad, b"bad archive")?;
        self.install(&bad, false)?;
        ensure!(
            !self.exe.try_exists()?,
            "download failure wrote the executable"
        );
        self.install(&self.archive, true)?;
        ensure!(
            self.call(&["--version"], 0)?["version"] == version,
            "embedded version"
        );
        ensure!(names(bin)?.len() == 1, "unexpected installed files");
        let expected = digest(fs::read(&self.exe)?);
        let modified = self.exe.metadata()?.modified()?;
        self.install(&bad, true)?;
        ensure!(
            self.exe.metadata()?.modified()? == modified,
            "same version modified binary"
        );
        self.remove()?;
        let neighbor = bin.join("keep");
        fs::write(&neighbor, b"untouched")?;
        fs::write(&self.exe, b"other tool")?;
        self.install(&self.archive, false)?;
        ensure!(
            fs::read(&self.exe)? == b"other tool",
            "unrelated file overwritten"
        );
        fs::remove_file(&self.exe)?;

        if let Some(old) = baseline {
            // Install the fixture exactly as a verified download. A plain copy
            // can receive a group owner on elevated Windows runners.
            let trial = self
                .home
                .join(format!("trial{}", std::env::consts::EXE_SUFFIX));
            fs::copy(old, &trial)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&trial, fs::Permissions::from_mode(0o700))?;
            }
            let hash = digest(fs::read(&trial)?);
            let installed = cli::json(
                cli::run(
                    self.command(&trial)
                        .args(["self-install", "--sha256", &hash, "--json"]),
                    &[],
                    180,
                )?,
                0,
                "install fixture",
            )?;
            ensure!(
                installed["status"] == "installed"
                    && hash != expected
                    && digest(fs::read(&self.exe)?) == hash,
                "wrong upgrade fixture"
            );
            fs::remove_file(&trial)?;
        } else {
            self.install(&self.archive, true)?;
        }
        let root = self.home.join("notes 日本語");
        let note = root.join("test.md");
        self.call(&["vault", "init", p(&root), "--device", "trial"], 0)?;
        fs::write(&note, b"keep my notes")?;
        let watch = |action| ["--vault", p(&root), "watch", action];
        self.call(
            &[
                "--vault",
                p(&root),
                "watch",
                "start",
                "--interval-ms",
                "550",
                "--sync-interval-secs",
                "123",
            ],
            0,
        )?;
        let check = (|| -> Result<()> {
            let before = self.session()?;
            if baseline.is_some() {
                self.install(&bad, false)?;
                ensure!(
                    self.session()? == before,
                    "bad download interrupted recording"
                );
            }
            self.install(&self.archive, true)?;
            ensure!(
                digest(fs::read(&self.exe)?) == expected,
                "wrong installed build"
            );
            let after = self.session()?;
            ensure!(
                (before != after) == baseline.is_some(),
                "unexpected restart count"
            );
            self.install(&bad, true)?;
            self.call(&["uninstall"], 5)?;
            ensure!(
                self.session()? == after,
                "repeat or declined uninstall interrupted recording"
            );
            let result = self.remove()?;
            ensure!(result["stopped"] == 1, "expected one stop");
            ensure!(
                result["retained"]
                    .as_array()
                    .context("retained paths")?
                    .iter()
                    .any(|v| v["kind"] == "history"),
                "history not reported"
            );
            ensure!(
                fs::read(&note)? == b"keep my notes" && fs::read(&neighbor)? == b"untouched",
                "lost files"
            );
            ensure!(names(bin)?.len() == 1, "unexpected leftover files");
            Ok(())
        })();
        if self.exe.try_exists()? {
            let _ = self.call(&watch("stop"), 0);
        }
        check
    }
}

impl Options {
    pub fn run(self) -> Result<()> {
        self.dist.verify()?;
        let suffix = match std::env::consts::OS {
            "windows" => "windows-x64.zip",
            "macos" => "macos-arm64.tar.gz",
            "linux" => "ubuntu-x86_64.tar.gz",
            _ => anyhow::bail!("unsupported platform"),
        };
        let dir = std::path::absolute(&self.dist.dir)?;
        let archive = dir.join(format!("kakikake-{}-{suffix}", self.dist.version));
        #[cfg(windows)]
        let shells = ["powershell.exe", "pwsh.exe"];
        #[cfg(unix)]
        let shells = ["/bin/sh"];
        let script = dir.join(if cfg!(windows) {
            "install.ps1"
        } else {
            "install.sh"
        });
        for shell in shells {
            let tmp = cli::temp("kakikake-install-")?;
            let home = tmp.path().join("user profile");
            fs::create_dir(&home)?;
            let exe = home
                .join(".local/bin")
                .join(format!("kakikake{}", std::env::consts::EXE_SUFFIX));
            Trial {
                home,
                exe,
                archive: archive.clone(),
                shell,
                script: fs::read_to_string(&script)?,
            }
            .check(&self.dist.version, self.baseline.as_deref())?;
            println!(
                "{shell}: install, repeat, watch, confirmation, removal and retained paths OK"
            );
        }
        Ok(())
    }
}
