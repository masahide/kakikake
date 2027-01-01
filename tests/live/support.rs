//! テストごとに一時フォルダ、端末ごとに管理領域と作業フォルダを分ける。
use serde_json::Value;
use std::{
    collections::BTreeSet,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

const BRANCH: &str = "refs/heads/kakikake-v1";

// Build each fake CLI once. Each test gets its own executable and responses.
pub fn mock_cli(dir: &TempDir, name: &str, binary: &std::sync::OnceLock<Vec<u8>>) -> PathBuf {
    let filename = format!("{name}{}", env::consts::EXE_SUFFIX);
    let exe = dir.path().join(&filename);
    let bytes = binary.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        let output = tmp.path().join(&filename);
        let result = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg("--edition=2024")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{name}.rs")))
            .arg("-o")
            .arg(&output)
            .status()
            .unwrap();
        assert!(result.success());
        fs::read(output).unwrap()
    });
    fs::write(&exe, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    }
    exe
}

pub fn hold_file(path: &Path, readable: bool) -> fs::File {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        fs::File::options()
            .read(true)
            .share_mode(u32::from(readable))
            .open(path)
            .unwrap()
    }
    #[cfg(unix)]
    {
        let file = fs::File::open(path).unwrap();
        if readable {
            file.try_lock_shared().unwrap();
        } else {
            file.try_lock().unwrap();
        }
        file
    }
}

fn isolated(program: &str, dir: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(dir).env_clear();
    for name in [
        "PATH",
        "PATHEXT",
        "SystemRoot",
        "SystemDrive",
        "WINDIR",
        "COMSPEC",
        "ProgramFiles",
    ] {
        if let Some(value) = env::var_os(name) {
            cmd.env(name, value);
        }
    }
    cmd.env("TEMP", dir)
        .env("TMP", dir)
        .env("TMPDIR", dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never");
    cmd
}

fn execute(mut cmd: Command, input: &str) -> Output {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("試験用プロセスを起動");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

pub struct Fixture {
    base: TempDir,
    pub remote: PathBuf,
    pub key: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let base = tempfile::Builder::new()
            .prefix("Kakikake 検証 ")
            .tempdir()
            .unwrap();
        let remote = base.path().join("同期先.git");
        fs::create_dir(&remote).unwrap();
        let key = base.path().join("テスト用復元キー.kr");
        let f = Self { base, remote, key };
        f.git(&[
            "init",
            "--quiet",
            "--bare",
            "--template=",
            "--object-format=sha1",
            ".",
        ]);
        f
    }

    pub fn git(&self, args: &[&str]) -> Vec<u8> {
        let mut cmd = isolated(if cfg!(windows) { "git.exe" } else { "git" }, &self.remote);
        cmd.args(["-c", "core.hooksPath=/dev/null", "--git-dir=."])
            .args(args);
        let result = execute(cmd, "");
        assert!(
            result.status.success(),
            "試験用 bare の Git 操作 {}",
            args[0]
        );
        result.stdout
    }

    pub fn tip(&self) -> String {
        String::from_utf8(self.git(&["rev-parse", "--verify", BRANCH]))
            .unwrap()
            .trim()
            .to_owned()
    }

    // 既存の試験データ間でだけ先頭を切り替えて巻き戻しを再現する。
    pub fn switch_tip(&self, old: &str, new: &str) {
        self.git(&["update-ref", BRANCH, new, old]);
    }

    pub fn paths(&self) -> Vec<String> {
        String::from_utf8(self.git(&["ls-tree", "-r", "--name-only", BRANCH]))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    pub fn pc(&self, name: &'static str) -> Pc {
        let root = self.base.path().join(format!("作業 ノート {name}"));
        fs::create_dir(&root).unwrap();
        Pc {
            home: self.base.path().join(format!("管理領域 {name}")),
            root,
            name,
        }
    }

    pub fn init(&self) -> Pc {
        let pc = self.pc("試験端末A");
        let state = pc.register(self, "init", &[], 0);
        assert_eq!(state["backend"], "git");
        assert!(self.key.is_file());
        pc
    }

    pub fn join(&self, name: &'static str) -> Pc {
        let pc = self.pc(name);
        pc.register(self, "join", &[], 0);
        pc
    }
}

pub struct Pc {
    pub root: PathBuf,
    pub home: PathBuf,
    name: &'static str,
}

impl Pc {
    pub fn local(dir: &TempDir) -> Self {
        let root = dir.path().join("作業ノート");
        fs::create_dir(&root).unwrap();
        Self {
            root,
            home: dir.path().join("管理領域"),
            name: "手元のPC",
        }
    }

    pub fn local_init(&self, options: &[&str], expected: i32) -> Value {
        let mut args = vec![
            "vault",
            "init",
            self.root.to_str().unwrap(),
            "--device",
            self.name,
        ];
        args.extend(options);
        self.cli(&args, "", expected)
    }

    // 1件だけ送った直後の専用キャッシュでは head と本文が loose object にある。
    // その2つの保管場所を入れ替え、正しい Git 形式で暗号文の用途だけが違う故障を作る。
    pub fn swap_cached_ciphertexts(&self, f: &Fixture) {
        let dir = fs::read_dir(self.home.join("vaults-v1"))
            .unwrap()
            .map(|entry| entry.unwrap().path().join("cache.git/objects"))
            .find(|path| path.is_dir())
            .expect("試験端末のキャッシュ")
            .canonicalize()
            .unwrap();
        assert!(dir.starts_with(self.home.canonicalize().unwrap()));
        let object = |name: &str| {
            let raw = f.git(&["rev-parse", "--verify", &format!("{BRANCH}:{name}")]);
            let id = std::str::from_utf8(&raw).unwrap().trim();
            assert!(id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()));
            let path = dir.join(&id[..2]).join(&id[2..]);
            assert!(path.is_file());
            path
        };
        let body = object(&f.paths().into_iter().find(|name| name != "head").unwrap());
        let head = object("head");
        let swap = dir.join("reserved-for-test");
        fs::rename(&head, &swap).unwrap();
        fs::rename(&body, &head).unwrap();
        fs::rename(swap, body).unwrap();
    }

    pub fn cli(&self, args: &[&str], input: &str, expected: i32) -> Value {
        self.execute_cli(args, input, expected, true)
    }

    pub fn detached(&self, args: &[&str], expected: i32) -> Value {
        self.execute_cli(args, "", expected, false)
    }

    pub(super) fn command(&self) -> Command {
        let mut cmd = isolated(env!("CARGO_BIN_EXE_kakikake"), self.root.parent().unwrap());
        cmd.env("KAKIKAKE_HOME", &self.home)
            .env("KAKIKAKE_LANG", "ja");
        cmd
    }

    fn execute_cli(&self, args: &[&str], input: &str, expected: i32, selected: bool) -> Value {
        let mut cmd = self.command();
        if selected && !matches!(args, ["vault", "init" | "join", ..]) {
            cmd.arg("--vault").arg(&self.root);
        }
        cmd.args(args).arg("--json");
        let out = execute(cmd, input);
        // 不正な応答もそのままテストログには載せない。
        assert!(out.stderr.is_empty(), "{} {} stderr", self.name, args[0]);
        let result: Value = serde_json::from_slice(&out.stdout).expect("CLI JSON");
        assert_eq!(
            out.status.code(),
            Some(expected),
            "{} {} {:?}",
            self.name,
            args[0],
            result["error"]["code"]
        );
        assert_eq!(result["schema_version"], 1);
        result
    }

    pub fn register(&self, f: &Fixture, action: &str, extra: &[&str], code: i32) -> Value {
        let mut args = vec![
            "vault",
            action,
            self.root.to_str().unwrap(),
            "--device",
            self.name,
            "--git",
            f.remote.to_str().unwrap(),
            "--key-file",
            f.key.to_str().unwrap(),
        ];
        args.extend(extra);
        self.cli(&args, "", code)
    }

    pub fn run(&self, args: &[&str]) -> Value {
        self.cli(args, "", 0)
    }

    pub fn input(&self, args: &[&str], text: &str) -> Value {
        self.cli(args, text, 0)
    }

    pub fn fails(&self, args: &[&str], input: &str, status: i32, error: &str) {
        let answer = self.cli(args, input, status);
        assert_eq!(answer["error"]["code"], error);
    }

    pub fn confirm(&self, operation: &[&str]) -> Value {
        let mut args = operation.to_vec();
        args.push("--preview");
        let preview = self.run(&args);
        args.pop();
        args.extend(["--confirm", preview["confirmation_id"].as_str().unwrap()]);
        self.run(&args)
    }

    pub fn create(&self, path: &str, text: &str) -> String {
        self.input(&["add", "--new", path, "--stdin"], text)["ref"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub fn append(&self, id: &str, text: &str) -> String {
        self.input(&["add", "--to", id, "--stdin"], text)["ref"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub fn ids(&self) -> BTreeSet<String> {
        self.run(&["log", "--limit", "5000"])["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["ref"].as_str().unwrap().to_owned())
            .collect()
    }

    pub fn assert_text(&self, path: &str, reference: &str, text: &str) {
        assert_eq!(fs::read_to_string(self.root.join(path)).unwrap(), text);
        assert_eq!(self.run(&["show", reference])["items"][0]["text"], text);
    }

    pub fn assert_peer(&self, reference: &str, peer: &Pc, state: &str) {
        let delivery = self.run(&["status", reference]);
        assert_eq!(delivery["cloud"]["state"], "sent");
        let right = delivery["peers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["device"] == peer.name)
            .expect("受信端末");
        assert_eq!(right["state"], state);
        assert_eq!(right["at"].is_string(), state == "received");
    }
}
