use super::{BRANCH, Fault, VERIFIED, process, single_oid, tree::hex};
use crate::cli::live::github;
use sha2::{Digest, Sha256};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);
const TRIAL_MARKER: &str = "kakikake-trial";

pub(super) struct Remote {
    pub(super) url: String,
    protocol: &'static str,
    branch: String,
}

impl Remote {
    pub(super) fn parse(value: &str) -> Result<Self, Fault> {
        if !Path::new(value).is_absolute() {
            let (url, branch) = match value.split_once('#') {
                None => (value, BRANCH.to_owned()),
                Some((url, selector)) => {
                    let id = selector
                        .strip_prefix("trial-")
                        .filter(|id| hex(id, 32))
                        .ok_or(Fault::Invalid)?;
                    (url, format!("refs/heads/kakikake-trial-{id}"))
                }
            };
            let repo = github::Repository::url(url).map_err(|_| Fault::Invalid)?;
            return Ok(Self {
                url: repo.git_url(),
                branch,
                protocol: repo.protocol(),
            });
        }
        // 統合試験用。任意の URL、UNC、相対パス、作業ツリーは受け付けない。
        let path = Path::new(value);
        if value.chars().any(char::is_control) {
            return Err(Fault::Invalid);
        }
        #[cfg(windows)]
        {
            use std::path::{Component, Prefix};
            if !matches!(path.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            {
                return Err(Fault::Invalid);
            }
        }
        check_local_remote(path, BRANCH)?;
        let path = path.canonicalize().map_err(|_| Fault::Invalid)?;
        let url = path.to_str().ok_or(Fault::Invalid)?;
        #[cfg(windows)]
        let url = url.strip_prefix(r"\\?\").unwrap_or(url);
        if !Path::new(url).is_absolute() {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            url: url.to_owned(),
            protocol: "file",

            branch: BRANCH.to_owned(),
        })
    }

    pub(super) fn branch(&self) -> &str {
        &self.branch
    }

    // URL の解析で選んだブランチを保ち、試験では転送だけを一時 bare に限定する。
    #[cfg(test)]
    pub(super) fn on_local_bare(self, path: &str) -> Result<Self, Fault> {
        let local = Self::parse(path)?;
        if local.protocol != "file" || self.branch == BRANCH {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            branch: self.branch,
            ..local
        })
    }

    // 通常の cache.git はそのまま残し、試験先ごとに FETCH_HEAD、浅い履歴、
    // objects、検証済みの ref を含む bare 全体を分ける。
    pub(super) fn cache(&self, cache: &Path) -> Result<(PathBuf, Option<String>), Fault> {
        if self.branch == BRANCH {
            return Ok((cache.to_owned(), None));
        }
        let name = cache.file_name().ok_or(Fault::Invalid)?;
        let key = Sha256::new()
            .chain_update(name.as_encoded_bytes())
            .chain_update([0])
            .chain_update(&self.url)
            .chain_update([0])
            .chain_update(&self.branch)
            .finalize();
        // Windows の起動時の作業パスを cache.git と同じ長さに保つ。
        // 短い名前の衝突は、ディレクトリ内で識別値全体を照合して拒否する。
        let key = format!("{key:x}");
        Ok((cache.with_file_name(format!("t{}", &key[..8])), Some(key)))
    }
}

fn regular(path: &Path, directory: bool) -> bool {
    let Ok(info) = path.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    if directory {
        info.is_dir()
    } else {
        info.is_file()
    }
}

/// 専用 bare の構成以外を Git に渡さない。include、URL 書換え、フック等も拒否する。
fn check_bare(dir: &Path, branch: &str) -> Result<(), Fault> {
    let config = dir.join("config");
    if !regular(dir, true)
        || !regular(&config, false)
        || !regular(&dir.join("HEAD"), false)
        || !regular(&dir.join("objects"), true)
        || !regular(&dir.join("refs"), true)
        || !regular(&dir.join("refs/heads"), true)
        || config.metadata().map_err(|_| Fault::Invalid)?.len() > 4096
        || [
            "commondir",
            "objects/info/alternates",
            "info/grafts",
            "config.worktree",
        ]
        .iter()
        .any(|name| dir.join(name).try_exists().unwrap_or(true))
    {
        return Err(Fault::Invalid);
    }
    let text = fs::read_to_string(config).map_err(|_| Fault::Invalid)?;
    let mut bare = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line == "[core]" {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(Fault::Invalid)?;
        match (key.trim(), value.trim()) {
            ("repositoryformatversion", "0") => {}
            ("bare", "true") => bare = true,
            (
                "filemode" | "ignorecase" | "symlinks" | "logallrefupdates" | "precomposeunicode",
                "true" | "false",
            ) => {}
            _ => return Err(Fault::Invalid),
        }
    }
    if !bare {
        return Err(Fault::Invalid);
    }
    // 専用ブランチが main 等の別の ref を指すシンボリック参照なら更新しない。
    for name in [branch, VERIFIED] {
        let path = dir.join(name);
        match path.symlink_metadata() {
            Ok(meta) if meta.len() <= 64 && regular(&path, false) => {
                single_oid(&fs::read(path).map_err(|_| Fault::Invalid)?)
                    .map_err(|_| Fault::Invalid)?;
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(Fault::Invalid),
        }
    }
    Ok(())
}

fn check_local_remote(dir: &Path, branch: &str) -> Result<(), Fault> {
    check_bare(dir, branch)?;
    // ローカル転送の receive-pack は別のリポジトリで動く。クライアントで
    // 無効にした hooksPath を引き継がないので、配布時の見本だけを許す。
    let hooks = dir.join("hooks");
    match hooks.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Ok(_) if regular(&hooks, true) => {}
        _ => return Err(Fault::Invalid),
    }
    for item in fs::read_dir(hooks).map_err(|_| Fault::Invalid)? {
        let file = item.map_err(|_| Fault::Invalid)?.path();
        if file
            .extension()
            .is_none_or(|extension| extension != "sample")
            || !regular(&file, false)
        {
            return Err(Fault::Invalid);
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn trial_cache_is_bound_to_the_repository_and_the_exact_selector() {
    let cache = Path::new("cache.git");
    let id = "0123456789abcdef0123456789abcdef";
    let a = Remote::parse(&format!("https://github.com/owner/a#trial-{id}")).unwrap();
    let normalized = Remote::parse(&format!("https://github.com/owner/a.git#trial-{id}")).unwrap();
    let b = Remote::parse(&format!("https://github.com/owner/b.git#trial-{id}")).unwrap();
    let normal = Remote::parse("https://github.com/owner/a.git").unwrap();
    assert_eq!(a.cache(cache).unwrap(), normalized.cache(cache).unwrap());
    assert_ne!(a.cache(cache).unwrap(), b.cache(cache).unwrap());
    assert_eq!(normal.cache(cache).unwrap(), (cache.to_owned(), None));
}

pub(super) struct Repo {
    dir: PathBuf,
    trial_key: Option<String>,
    executable: PathBuf,
    path: OsString,
    pub(super) remote: Remote,
}

impl Repo {
    #[cfg(test)]
    pub(super) fn fixture(dir: &Path) -> Result<Self, Fault> {
        Self::open(
            dir,
            Remote {
                url: dir.with_extension("unused").to_string_lossy().into_owned(),
                protocol: "file",

                branch: BRANCH.to_owned(),
            },
        )
    }

    pub(super) fn open(cache: &Path, remote: Remote) -> Result<Self, Fault> {
        let cache = std::path::absolute(cache).map_err(|_| Fault::Invalid)?;
        let (dir, trial_key) = remote.cache(&cache)?;
        if remote.protocol == "file" && dir.starts_with(&remote.url) {
            return Err(Fault::Invalid);
        }
        fs::create_dir_all(&dir).map_err(|_| Fault::Unavailable)?;
        if !regular(&dir, true) {
            return Err(Fault::Invalid);
        }
        // Windows の実行ファイル探索に作業ディレクトリを含めない。
        let path = env::var_os("PATH").ok_or(Fault::Unavailable)?;
        let dirs: Vec<_> = env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .collect();
        let name = if cfg!(windows) { "git.exe" } else { "git" };
        let executable = dirs
            .iter()
            .map(|dir| dir.join(name))
            .find(|path| path.is_file())
            .ok_or(Fault::Unavailable)?;
        let path = env::join_paths(dirs).map_err(|_| Fault::Unavailable)?;
        let repo = Self {
            dir,
            trial_key,
            executable,
            path,
            remote,
        };
        if fs::read_dir(&repo.dir)
            .map_err(|_| Fault::Unavailable)?
            .next()
            .is_none()
        {
            let mut command = repo.command();
            command.args([
                "init",
                "--quiet",
                "--bare",
                "--object-format=sha1",
                "--template=",
                ".",
            ]);
            process::run(&mut command, &[], 1024, None, TIMEOUT)?;
            if let Some(key) = &repo.trial_key {
                let mut marker = fs::File::create_new(repo.dir.join(TRIAL_MARKER))
                    .map_err(|_| Fault::Unavailable)?;
                marker
                    .write_all(key.as_bytes())
                    .and_then(|_| marker.sync_all())
                    .map_err(|_| Fault::Unavailable)?;
            }
        }
        repo.check_cache()?;
        if repo.remote.protocol == "file"
            && repo.dir.canonicalize().ok() == Path::new(&repo.remote.url).canonicalize().ok()
        {
            return Err(Fault::Invalid);
        }
        Ok(repo)
    }

    fn check_cache(&self) -> Result<(), Fault> {
        check_bare(&self.dir, self.remote.branch())?;
        let marker = self.dir.join(TRIAL_MARKER);
        let info = match marker.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && self.trial_key.is_none() => {
                return Ok(());
            }
            Ok(info) => info,
            _ => return Err(Fault::Invalid),
        };
        let key = self.trial_key.as_ref().ok_or(Fault::Invalid)?;
        if info.len() != key.len() as u64
            || !regular(&marker, false)
            || fs::read(marker).map_err(|_| Fault::Invalid)? != key.as_bytes()
        {
            return Err(Fault::Invalid);
        }
        Ok(())
    }

    fn base_command(&self) -> Command {
        let mut cmd = Command::new(&self.executable);
        cmd.current_dir(&self.dir)
            .env_clear()
            .env("PATH", &self.path);
        // fetch が作る pack の絶対パスは、キャッシュ自体より長い。
        // 既存キャッシュも含め、起動する Git だけで長いパスを許可する。
        #[cfg(windows)]
        cmd.args(["-c", "core.longpaths=true"]);
        for key in [
            "PATHEXT",
            "SystemRoot",
            "SystemDrive",
            "WINDIR",
            "COMSPEC",
            "TMP",
            "TEMP",
            "TMPDIR",
            "HOME",
            "USERPROFILE",
            "HOMEDRIVE",
            "HOMEPATH",
            "LOCALAPPDATA",
            "APPDATA",
            "PROGRAMDATA",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "XDG_RUNTIME_DIR",
        ] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.env("LC_ALL", "C")
            .env("TZ", "UTC")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_AUTHOR_NAME", "Kakikake")
            .env("GIT_AUTHOR_EMAIL", "sync@kakikake.invalid")
            .env("GIT_COMMITTER_NAME", "Kakikake")
            .env("GIT_COMMITTER_EMAIL", "sync@kakikake.invalid")
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "gc.auto=0",
                "-c",
                "fetch.fsckObjects=true",
                "-c",
                "push.followTags=false",
            ]);
        cmd
    }

    // Object plumbing and local bare tests stay independent of user config.
    pub(super) fn command(&self) -> Command {
        let mut cmd = self.base_command();
        cmd.env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_ALLOW_PROTOCOL", "file");
        cmd
    }

    // Read the user's system/global Git configuration for network operations.
    // Keep the calling repository, tracing and injected config out of the cache.
    pub(super) fn network_command(&self) -> Command {
        let mut cmd = self.base_command();
        for key in [
            "XDG_CONFIG_HOME",
            "GIT_CONFIG_GLOBAL",
            "GIT_CONFIG_SYSTEM",
            "GIT_CONFIG_NOSYSTEM",
            "GIT_SSH",
            "GIT_SSH_COMMAND",
            "GIT_SSH_VARIANT",
            "SSH_AUTH_SOCK",
            "GH_CONFIG_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
            "GIT_SSL_CAINFO",
            "GIT_SSL_CAPATH",
            "HTTPS_PROXY",
            "https_proxy",
            "ALL_PROXY",
            "all_proxy",
            "NO_PROXY",
            "no_proxy",
        ] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.env("GIT_ALLOW_PROTOCOL", "https:ssh").args([
            "-c",
            "credential.interactive=false",
            "-c",
            "http.followRedirects=false",
        ]);
        cmd
    }

    // Have Git expand both insteadOf and pushInsteadOf, without connecting
    // or writing a remote to disk. Rewrites may change the transport but
    // must still reach the private repository checked during setup.
    fn check_destination(&self) -> Result<(), Fault> {
        let mut cmd = self.network_command();
        cmd.args([
            "--git-dir=.",
            "-c",
            &format!("remote.kakikake.url={}", self.remote.url),
            "remote",
            "-v",
        ]);
        let output =
            process::run(&mut cmd, &[], 64 * 1024, None, TIMEOUT)?.ok_or(Fault::Invalid)?;
        let expected = github::Repository::url(&self.remote.url).map_err(|_| Fault::Invalid)?;
        let mut fetch = false;
        let mut push = false;
        for line in std::str::from_utf8(&output)
            .map_err(|_| Fault::Invalid)?
            .lines()
        {
            let Some(entry) = line.strip_prefix("kakikake\t") else {
                continue;
            };
            let (url, direction) = entry.rsplit_once(' ').ok_or(Fault::Invalid)?;
            let repo = github::Repository::url(url).map_err(|_| Fault::Invalid)?;
            if repo.host != expected.host || !repo.name.eq_ignore_ascii_case(&expected.name) {
                return Err(Fault::Invalid);
            }
            match direction {
                "(fetch)" if !fetch => fetch = true,
                "(push)" if !push => push = true,
                _ => return Err(Fault::Invalid),
            }
        }
        if !fetch || !push {
            return Err(Fault::Invalid);
        }
        Ok(())
    }

    fn prepare(&self, args: &[&str]) -> Result<Command, Fault> {
        // 自動記録中に設定が変更された場合も、その設定で外部プロセスを起動しない。
        self.check_cache()?;
        let transfer = matches!(args.first(), Some(&"ls-remote" | &"fetch" | &"push"));
        let mut cmd = if transfer && self.remote.protocol != "file" {
            self.check_destination()?;
            self.network_command()
        } else {
            if transfer {
                check_local_remote(Path::new(&self.remote.url), self.remote.branch())
                    .map_err(|_| Fault::Unavailable)?;
            }
            self.command()
        };
        cmd.arg("--git-dir=.").args(args);
        Ok(cmd)
    }

    pub(super) fn git(&self, args: &[&str], input: &[u8], limit: usize) -> Result<Vec<u8>, Fault> {
        let mut cmd = self.prepare(args)?;
        process::run(&mut cmd, input, limit, None, TIMEOUT)?.ok_or(Fault::Unavailable)
    }

    pub(super) fn optional(&self, args: &[&str], absent: i32) -> Result<Option<Vec<u8>>, Fault> {
        let mut cmd = self.prepare(args)?;
        process::run(
            &mut cmd,
            &[],
            1024,
            Some(process::Missing::Exit(absent)),
            TIMEOUT,
        )
    }

    pub(super) fn ls_remote(&self) -> Result<Option<Vec<u8>>, Fault> {
        self.optional(
            &[
                "ls-remote",
                "--refs",
                "--exit-code",
                "--",
                &self.remote.url,
                self.remote.branch(),
            ],
            2,
        )
    }

    pub(super) fn branch(&self) -> Result<Option<Vec<u8>>, Fault> {
        if self.remote.protocol != "file" {
            return self.ls_remote();
        }
        // ローカル bare は転送用シェルを起動せず、Git で loose / packed の両方を読む。
        // バックエンドの選択やフックの有無はローカル転送時と同じ条件で検査する。
        self.check_cache()?;
        check_local_remote(Path::new(&self.remote.url), self.remote.branch())
            .map_err(|_| Fault::Unavailable)?;
        let mut cmd = self.command();
        cmd.arg(format!("--git-dir={}", self.remote.url)).args([
            "for-each-ref",
            "--format=%(objectname)%09%(refname)",
            "--",
            self.remote.branch(),
        ]);
        process::run(
            &mut cmd,
            &[],
            1024,
            Some(process::Missing::EmptyListing),
            TIMEOUT,
        )
    }
}
