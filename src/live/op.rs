//! 1Password CLI の Document だけを扱う。キーの受け渡しはバイナリのパイプに限る。
use super::{Error, Output, Result, crypto::Key};
use serde::{Deserialize, Serialize};
use serde_json::json;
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

#[derive(clap::Args, Clone, Serialize)]
pub struct Options {
    #[arg(long)]
    pub op_account: Option<String>,
    #[arg(long)]
    pub op_vault: Option<String>,
    #[arg(long)]
    pub op_document: Option<String>,
    #[arg(long)]
    pub op_exe: Option<PathBuf>,
}

// 初回同期が終わるまで端末内の台帳に保持。実行ファイルは永続化しない。
#[derive(Clone, Serialize, Deserialize)]
pub struct Registration {
    account: String,
    vault: String,
    pub document: Option<String>,
}

impl Registration {
    pub fn options(&self, exe: Option<PathBuf>) -> Options {
        Options {
            op_account: Some(self.account.clone()),
            op_vault: Some(self.vault.clone()),
            op_document: self.document.clone(),
            op_exe: exe,
        }
    }
}

pub enum Purpose {
    Sync,
    Backup,
}

fn valid_id(s: &str) -> bool {
    s.len() == 26
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

impl Options {
    pub fn is_set(&self) -> bool {
        self.op_account.is_some()
            || self.op_vault.is_some()
            || self.op_document.is_some()
            || self.op_exe.is_some()
    }

    pub fn registration(&self) -> Result<Registration> {
        let account = self.op_account.as_deref().ok_or(Error::NeedInput)?;
        let vault = self.op_vault.as_deref().ok_or(Error::NeedInput)?;
        if account.len() != 26
            || !account.bytes().all(|b| b.is_ascii_alphanumeric())
            || !valid_id(vault)
            || self.op_document.as_deref().is_some_and(|s| !valid_id(s))
            || self.op_exe.as_ref().is_some_and(|p| !p.is_absolute())
        {
            return Err(Error::Invalid);
        }
        Ok(Registration {
            account: account.to_owned(),
            vault: vault.to_owned(),
            document: self.op_document.clone(),
        })
    }

    pub fn validate_create(&self) -> Result<()> {
        if self.op_document.is_some() {
            return Err(Error::Invalid);
        }
        self.registration().map(|_| ())
    }

    pub fn validate_read(&self) -> Result<()> {
        self.registration()?
            .document
            .ok_or(Error::NeedInput)
            .map(|_| ())
    }

    fn executable(&self) -> Result<PathBuf> {
        let path = if let Some(p) = &self.op_exe {
            p.clone()
        } else {
            // Windows のカレントディレクトリ探索やシェルを経由しない。
            let path = env::var_os("PATH").ok_or(Error::OpUnavailable)?;
            env::split_paths(&path)
                .filter(|p| p.is_absolute())
                .map(|dir| dir.join(if cfg!(windows) { "op.exe" } else { "op" }))
                .find(|p| p.is_file())
                .ok_or(Error::OpUnavailable)?
        };
        #[cfg(windows)]
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            return Err(Error::Invalid);
        }
        if !path.is_absolute() || !path.is_file() {
            return Err(Error::OpUnavailable);
        }
        Ok(path)
    }

    pub fn check_executable(&self) -> Result<()> {
        self.executable().map(|_| ())
    }

    fn command(&self, action: &str, target: &str) -> Result<Command> {
        let scope = self.registration()?;
        let exe = self.executable()?;
        let mut command = Command::new(&exe);
        command
            .current_dir(exe.parent().ok_or(Error::Invalid)?)
            .args([
                "document",
                action,
                target,
                "--account",
                &scope.account,
                "--vault",
                &scope.vault,
                "--cache=false",
                "--no-color",
            ])
            .env_remove("OP_DEBUG")
            .env_remove("OP_FORMAT")
            .env_remove("OP_ENCODING")
            .env_remove("OP_INCLUDE_ARCHIVE")
            .env_remove("OP_CONNECT_HOST")
            .env_remove("OP_CONNECT_TOKEN")
            .env_remove("OP_SERVICE_ACCOUNT_TOKEN");
        Ok(command)
    }

    fn get(&self, document: &str) -> Result<Zeroizing<Vec<u8>>> {
        if !valid_id(document) {
            return Err(Error::Invalid);
        }
        run(self.command("get", document)?, None)
    }

    pub fn load(&self) -> Result<(String, Key)> {
        self.validate_read()?;
        let bytes = self.get(self.op_document.as_deref().ok_or(Error::NeedInput)?)?;
        Ok(Key::from_recovery(&bytes)?)
    }

    pub fn verify(&self, key: &Key, vault: &str) -> Result<()> {
        self.validate_read()?;
        let bytes = self.get(self.op_document.as_deref().ok_or(Error::NeedInput)?)?;
        if bytes != key.recovery_bytes(vault)? {
            return Err(Error::Corrupt);
        }
        Ok(())
    }

    pub fn save(&self, key: &Key, vault: &str, purpose: Purpose) -> Result<String> {
        self.validate_create()?;
        let label = match purpose {
            Purpose::Sync => "Sync",
            Purpose::Backup => "Backup",
        };
        let mut cmd = self.command("create", "-")?;
        cmd.args([
            "--format",
            "json",
            "--title",
            &format!("Kakikake {label} {vault}"),
            "--file-name",
            &format!("kakikake-{label}-{vault}.recovery"),
        ]);
        let bytes = key.recovery_bytes(vault)?;
        let reply = run(cmd, Some(&bytes))?;
        // 外部の JSON やエラーメッセージをそのまま利用者に返さない。
        #[derive(Deserialize)]
        struct Created<'a> {
            #[serde(alias = "uuid")]
            id: &'a str,
        }
        let item: Created<'_> = serde_json::from_slice(&reply).map_err(|_| Error::OpUncertain)?;
        if !valid_id(item.id) || self.get(item.id).map_err(|_| Error::OpUncertain)? != bytes {
            return Err(Error::OpUncertain);
        }
        Ok(item.id.to_owned())
    }

    pub fn annotate(&self, mut out: Output, document: &str, as_json: bool) -> Result<Output> {
        let scope = self.registration()?;
        if as_json {
            let mut data: serde_json::Value = serde_json::from_str(&out.stdout)?;
            data["op_account"] = json!(scope.account);
            data["op_vault"] = json!(scope.vault);
            data["op_document"] = json!(document);
            out.stdout = format!("{data}\n");
        } else {
            out.stdout.push_str(&format!(
                "1Password  アカウント {}  保管庫 {}  Document {}\n",
                scope.account, scope.vault, document
            ));
        }
        Ok(out)
    }
}

// 端末のロック解除を待てるようにする。時間切れ・過大出力でも、作成を自動再試行しない。
fn run(mut cmd: Command, input: Option<&[u8]>) -> Result<Zeroizing<Vec<u8>>> {
    const LIMIT: usize = 16 * 1024;
    let timeout = Duration::from_secs(120);
    let failure = if input.is_some() {
        Error::OpUncertain
    } else {
        Error::OpUnavailable
    };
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
        .map_err(|_| Error::OpUnavailable)?;
    let result = (|| {
        let stdout = child.stdout.take().ok_or(failure)?;
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .spawn(move || {
                let mut data = Zeroizing::new(Vec::with_capacity(LIMIT + 1));
                let read = stdout.take((LIMIT + 1) as u64).read_to_end(&mut data);
                let _ = tx.send(match read {
                    Ok(n) if n <= LIMIT => Ok(data),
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
                return status.success().then_some(data).ok_or(failure);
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
