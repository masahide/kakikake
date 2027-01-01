//! Run only copies under an isolated user profile. Never call the real installer or network.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::TempDir;

struct Trial {
    _temp: TempDir,
    home: PathBuf,
    installer: PathBuf,
    installed: PathBuf,
    hash: String,
}

impl Trial {
    fn new() -> Self {
        let tmp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let home = tmp.path().join("user 日本語");
        fs::create_dir(&home).unwrap();
        let name = format!("kakikake{}", std::env::consts::EXE_SUFFIX);
        let installer = tmp.path().join(&name);
        let installed = home.join(".local/bin").join(name);
        fs::copy(env!("CARGO_BIN_EXE_kakikake"), &installer).unwrap();
        let hash = format!("{:x}", Sha256::digest(fs::read(&installer).unwrap()));
        Self {
            _temp: tmp,
            home,
            installer,
            installed,
            hash,
        }
    }

    fn cmd(&self, exe: &Path) -> Command {
        let mut cmd = Command::new(exe);
        cmd.current_dir(&self.home)
            .env("KAKIKAKE_HOME", self.home.join("history"))
            .env("LOCALAPPDATA", self.home.join("local"))
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .stdin(Stdio::null());
        cmd
    }

    fn run(&self, exe: &Path, args: &[&str], expected: i32) -> Value {
        let out = self.cmd(exe).args(args).arg("--json").output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(expected),
            "{args:?} {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn install(&self, expected: i32) -> Value {
        self.run(
            &self.installer,
            &["self-install", "--sha256", &self.hash],
            expected,
        )
    }
}

#[test]
fn fixed_path_confirmation_and_retained_files() {
    let t = Trial::new();
    assert_eq!(t.install(0)["status"], "installed");
    let exe = &t.installed;
    let neighbor = exe.with_file_name("other");
    fs::write(&neighbor, "keep").unwrap();
    let modified = fs::metadata(exe).unwrap().modified().unwrap();
    assert_eq!(t.install(0)["status"], "unchanged");
    assert_eq!(fs::metadata(exe).unwrap().modified().unwrap(), modified);
    assert!(
        t.run(exe, &["--version"], 0)["version"]
            .as_str()
            .unwrap()
            .starts_with('v')
    );
    assert_eq!(
        t.run(&t.installer, &["uninstall", "--force"], 6)["error"]["code"],
        "conflict"
    );
    assert_eq!(
        t.run(exe, &["uninstall"], 5)["error"]["code"],
        "confirmation_required"
    );
    assert_eq!(
        t.cmd(exe).arg("uninstall").output().unwrap().status.code(),
        Some(5)
    );
    let root = t.home.join("my notes");
    let key = t.home.join("notes.recovery");
    t.run(
        exe,
        &[
            "vault",
            "init",
            root.to_str().unwrap(),
            "--device",
            "Test",
            "--key-file",
            key.to_str().unwrap(),
        ],
        0,
    );
    let memo = root.join("keep.md");
    fs::write(&memo, "hello").unwrap();
    let result = t.run(exe, &["uninstall", "--force"], 0);
    assert_eq!(result["stopped"], 0);
    assert!(!exe.exists());
    assert_eq!(fs::read_to_string(&memo).unwrap(), "hello");
    assert_eq!(fs::read_to_string(&neighbor).unwrap(), "keep");
    let paths = result["retained"].as_array().unwrap();
    for item in paths {
        assert!(Path::new(item["path"].as_str().unwrap()).exists());
    }
    for kind in ["notes", "recovery_key", "local_key", "vault_key", "history"] {
        assert!(paths.iter().any(|e| e["kind"] == kind), "{result}");
    }
    assert!(key.exists());
    assert!(!result.to_string().contains("keep.md"));
    // Another file at the former install path must be safe from deferred cleanup.
    fs::write(exe, b"another file").unwrap();
    for item in result["cleanup_pending"].as_array().unwrap() {
        let pending = Path::new(item["path"].as_str().unwrap());
        let start = Instant::now();
        while pending.exists() && start.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!pending.exists(), "{pending:?}");
    }
    assert_eq!(fs::read(exe).unwrap(), b"another file");
}

#[test]
fn installer_rejects_other_files_links_and_wrong_digest() {
    let t = Trial::new();
    let exe = &t.installed;
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::write(exe, b"unrelated").unwrap();
    t.install(6);
    assert_eq!(fs::read(exe).unwrap(), b"unrelated");
    fs::remove_file(exe).unwrap();
    let other = exe.with_file_name("elsewhere");
    fs::copy(&t.installer, &other).unwrap();
    fs::hard_link(&other, exe).unwrap();
    assert!(
        !t.cmd(&t.installer)
            .args(["self-install", "--sha256", &t.hash])
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(
        fs::metadata(exe).unwrap().len(),
        fs::metadata(&other).unwrap().len()
    );
    fs::remove_file(exe).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&other, exe).unwrap();
        t.install(6);
        assert_eq!(fs::read_link(exe).unwrap(), other);
        fs::remove_file(exe).unwrap();
    }
    t.run(
        &t.installer,
        &["self-install", "--sha256", &"0".repeat(64)],
        4,
    );
    assert!(!exe.exists());
}
