//! 原本と同期領域の外にだけ新規出力する。上書き指定は設けない。
use super::{Error, Result, crypto, fs, ledger, model::id, scan};
use serde::Serialize;
use std::path::{Path, PathBuf};

pub const NOTICE: &str = ".Kakikake-出力未完了.txt";
pub const GUIDANCE: &str = "中断時に .Kakikake-出力未完了.txt があれば未完了です。指定先に平文が残る場合があります。元のファイルを残し、新しい場所でやり直してください。\n";
const EXPLANATION: &str = "このフォルダの出力は完了していません。原本と既存の控えを残し、新しい出力先でもう一度実行してください。\r\n";

pub fn ensure_complete(root: &Path) -> Result<()> {
    match std::fs::symlink_metadata(root.join(NOTICE)) {
        Ok(_) => Err(Error::IncompleteOutput),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

// Windows では全件の検証が済むまでは中断時にOSがファイルを取り除く。
// Unix は途中のファイルが残り得るため、指定先で完了前にも再検証する。
// 確定中の停止に備えて最後の一件を確定するまで未完了表示を残す。
pub struct Plaintext<'a> {
    root: &'a Path,
    files: Vec<fs::PendingOutput>,
}
impl Plaintext<'_> {
    pub fn write(&mut self, relative: &str, data: &[u8]) -> Result<()> {
        self.files
            .push(fs::PendingOutput::new(self.root, relative, data)?);
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Destination {
    pub path: PathBuf,
    parent_id: String,
    #[serde(skip)]
    _parent: fs::PinnedDir,
}

impl Destination {
    pub fn new(path: &Path) -> Result<Self> {
        if !path.is_absolute()
            || path
                .components()
                .any(|part| part == std::path::Component::ParentDir)
        {
            return Err(Error::Invalid);
        }
        let leaf = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(Error::Invalid)?;
        fs::relative(leaf)?;
        let parent = fs::root(path.parent().ok_or(Error::Invalid)?)?;
        let path = parent.join(leaf);
        if scan::detect_text(path.to_str().ok_or(Error::Invalid)?).is_some() {
            return Err(Error::Withheld);
        }
        let parent_id = fs::root_identity(&parent)?;
        let pin = fs::PinnedDir::checked(&parent, &parent_id)?;
        match std::fs::symlink_metadata(&path) {
            Ok(_) => return Err(Error::Exists),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        ledger::validate_output(&path)?;
        Ok(Self {
            path,
            parent_id,
            _parent: pin,
        })
    }

    pub fn leaf(&self) -> Result<&str> {
        self.path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(Error::Invalid)
    }

    fn parent(&self) -> Result<&Path> {
        self.path.parent().ok_or(Error::Invalid)
    }

    pub fn write_one(&self, data: &[u8]) -> Result<()> {
        let _registry = ledger::guard_output(&self.path)?;
        fs::PendingOutput::new(self.parent()?, self.leaf()?, data)?.finish()?;
        Ok(())
    }

    pub fn write_tree(&self, write: impl FnOnce(&mut Plaintext<'_>) -> Result<()>) -> Result<()> {
        let _registry = ledger::guard_output(&self.path)?;
        // 指定先の名前が現れる前に未完了表示を用意する。ここで中断した
        // 一時先には案内以外の平文を一字も書かない。
        let (directory_id, notice_id) = self.prepare_directory(|stage| {
            let mut marker = fs::create(stage, NOTICE)?;
            marker.write_checked(&[], EXPLANATION.as_bytes(), false)?;
            Ok(marker.identity().to_owned())
        })?;
        let _directory = fs::PinnedDir::checked(&self.path, &directory_id)?;
        crypto::check_private_dir(&self.path)?;
        let notice =
            fs::IncompleteNotice::checked(&self.path, NOTICE, &notice_id, EXPLANATION.as_bytes())?;
        let mut out = Plaintext {
            root: &self.path,
            files: vec![],
        };
        write(&mut out)?;
        for file in out.files {
            file.finish()?;
        }
        notice.finish()?;
        Ok(())
    }

    // 暗号文のみ一時ディレクトリで復号検証し、最後にディレクトリ名を確定する。
    pub fn write_encrypted(&self, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let _registry = ledger::guard_output(&self.path)?;
        self.prepare_directory(write)?;
        Ok(())
    }

    fn prepare_directory<T>(&self, write: impl FnOnce(&Path) -> Result<T>) -> Result<(String, T)> {
        let stage = self.parent()?.join(format!(".kakikake-{}.tmp", id()?));
        crypto::create_private_dir(&stage)?;
        let identity = fs::root_identity(&stage)?;
        let result = {
            let _directory = fs::PinnedDir::checked(&stage, &identity)?;
            write(&stage)?
        };
        fs::publish_directory(&stage, &identity, self.leaf()?)?;
        Ok((identity, result))
    }
}

pub fn write_ciphertext(root: &Path, relative: &str, data: &[u8]) -> Result<()> {
    let mut file = fs::create(root, relative)?;
    file.write_checked(&[], data, false)?;
    Ok(())
}
