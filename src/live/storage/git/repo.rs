use super::{BRANCH, Fault, VERIFIED, process, single_oid, tree::hex};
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
const GITHUB: [&str; 3] = [
    "https://github.com/",
    "git@github.com:",
    "ssh://git@github.com/",
];

pub(super) struct Remote {
    pub(super) url: String,
    protocol: &'static str,
    branch: String,
}

impl Remote {
    pub(super) fn parse(value: &str) -> Result<Self, Fault> {
        for prefix in GITHUB {
            if let Some(path) = value.strip_prefix(prefix) {
                // GitHub の許可済み形式でのみ末尾を解釈する。任意の ref は受け取らない。
                let (path, branch) = match path.split_once('#') {
                    None => (path, BRANCH.to_owned()),
                    Some((path, selector)) => {
                        let id = selector
                            .strip_prefix("trial-")
                            .filter(|id| hex(id, 32))
                            .ok_or(Fault::Invalid)?;
                        (path, format!("refs/heads/kakikake-trial-{id}"))
                    }
                };
                let (owner, repo) = path.split_once('/').ok_or(Fault::Invalid)?;
                let repo = repo.strip_suffix(".git").unwrap_or(repo);
                if !(1..=39).contains(&owner.len())
                    || owner.starts_with('-')
                    || owner.ends_with('-')
                    || !owner
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    || repo.trim_matches('.').is_empty()
                    || repo.len() > 100
                    || !repo
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                {
                    return Err(Fault::Invalid);
                }
                return Ok(Self {
                    url: format!("{prefix}{owner}/{repo}.git"),
                    branch,
                    protocol: if prefix.starts_with("https:") {
                        "https"
                    } else {
                        "ssh"
                    },
                });
            }
        }
        // 統合試験用。任意の URL、UNC、相対パス、作業ツリーは受け付けない。
        let path = Path::new(value);
        if !path.is_absolute() || value.chars().any(char::is_control) {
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

fn https_helper(mode: Option<&std::ffi::OsStr>) -> &'static str {
    match mode.and_then(|s| s.to_str()) {
        Some("gh") => "credential.helper=!gh auth git-credential",
        _ => "credential.helper=manager",
    }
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

#[cfg(test)]
#[test]
fn github_cli_command_is_fixed() {
    assert_eq!(
        https_helper(Some("gh".as_ref())),
        "credential.helper=!gh auth git-credential"
    );
    assert_eq!(
        https_helper(Some("gh other".as_ref())),
        "credential.helper=manager"
    );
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

    pub(super) fn command(&self) -> Command {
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
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ALLOW_PROTOCOL", self.remote.protocol)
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
        match self.remote.protocol {
            "https" => {
                // 認証情報をアプリで扱わない。GitHub CLI を明示した場合も
                // 実行するコマンドは固定し、任意のヘルパー名や引数は受け取らない。
                let helper = https_helper(env::var_os("KAKIKAKE_GIT_AUTH").as_deref());
                cmd.env("GCM_INTERACTIVE", "never")
                    .env("GCM_GUI_PROMPT", "false")
                    .env("GCM_MODAL_PROMPT", "false")
                    .env("GH_PROMPT_DISABLED", "1")
                    .args([
                        "-c",
                        "credential.helper=",
                        "-c",
                        helper,
                        "-c",
                        "http.followRedirects=false",
                    ]);
            }
            "ssh" => {
                if let Some(sock) = env::var_os("SSH_AUTH_SOCK") {
                    cmd.env("SSH_AUTH_SOCK", sock);
                }
                cmd.env("GIT_SSH_VARIANT", "ssh")
                    .env("SSH_ASKPASS_REQUIRE", "never")
                    .env("GIT_SSH_COMMAND",
                        "ssh -F none -o BatchMode=yes -o StrictHostKeyChecking=yes -o UpdateHostKeys=no -o ConnectTimeout=15");
            }
            _ => {}
        }
        cmd
    }

    fn prepare(&self, args: &[&str]) -> Result<Command, Fault> {
        // 自動記録中に設定が変更された場合も、その設定で外部プロセスを起動しない。
        self.check_cache()?;
        if self.remote.protocol == "file"
            && matches!(args.first(), Some(&"ls-remote" | &"fetch" | &"push"))
        {
            check_local_remote(Path::new(&self.remote.url), self.remote.branch())
                .map_err(|_| Fault::Unavailable)?;
        }
        let mut cmd = self.command();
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
