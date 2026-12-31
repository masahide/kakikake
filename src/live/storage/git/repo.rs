use super::{BRANCH, Fault, VERIFIED, process, single_oid};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);
const GITHUB: [&str; 3] = [
    "https://github.com/",
    "git@github.com:",
    "ssh://git@github.com/",
];

pub(super) struct Remote {
    pub(super) url: String,
    protocol: &'static str,
}

impl Remote {
    pub(super) fn parse(value: &str) -> Result<Self, Fault> {
        for prefix in GITHUB {
            if let Some(path) = value.strip_prefix(prefix) {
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
        check_local_remote(path)?;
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
        })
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
fn check_bare(dir: &Path) -> Result<(), Fault> {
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
    for name in [BRANCH, VERIFIED] {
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

fn check_local_remote(dir: &Path) -> Result<(), Fault> {
    check_bare(dir)?;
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
            },
        )
    }

    pub(super) fn open(cache: &Path, remote: Remote) -> Result<Self, Fault> {
        let dir = std::path::absolute(cache).map_err(|_| Fault::Invalid)?;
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
        }
        check_bare(&repo.dir)?;
        if repo.remote.protocol == "file"
            && repo.dir.canonicalize().ok() == Path::new(&repo.remote.url).canonicalize().ok()
        {
            return Err(Fault::Invalid);
        }
        Ok(repo)
    }

    pub(super) fn command(&self) -> Command {
        let mut cmd = Command::new(&self.executable);
        cmd.current_dir(&self.dir)
            .env_clear()
            .env("PATH", &self.path);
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
        // 常駐中に設定が変更された場合も、その設定で外部プロセスを起動しない。
        check_bare(&self.dir)?;
        if self.remote.protocol == "file"
            && matches!(args.first(), Some(&"ls-remote" | &"fetch" | &"push"))
        {
            check_local_remote(Path::new(&self.remote.url)).map_err(|_| Fault::Unavailable)?;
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

    pub(super) fn branch(&self) -> Result<Option<Vec<u8>>, Fault> {
        if self.remote.protocol != "file" {
            return self.optional(
                &[
                    "ls-remote",
                    "--refs",
                    "--exit-code",
                    "--",
                    &self.remote.url,
                    BRANCH,
                ],
                2,
            );
        }
        // ローカル bare は転送用シェルを起動せず、Git で loose / packed の両方を読む。
        // バックエンドの選択やフックの有無はローカル転送時と同じ条件で検査する。
        check_bare(&self.dir)?;
        check_local_remote(Path::new(&self.remote.url)).map_err(|_| Fault::Unavailable)?;
        let mut cmd = self.command();
        cmd.arg(format!("--git-dir={}", self.remote.url)).args([
            "for-each-ref",
            "--format=%(objectname)%09%(refname)",
            "--",
            BRANCH,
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
