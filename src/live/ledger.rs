//! 本人専用のデータフォルダと SQLite。暗号化した履歴情報とファイルの内容を同じトランザクションで保存する。
use super::crypto::{self, Key};
use super::model::*;
use super::{Error, Result, fs};
use rusqlite::{Connection, OpenFlags, params};
use std::fs::{self as disk, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

#[cfg(all(test, windows))]
mod tests;

const FORMAT: i64 = 1;
pub(super) const MAX_SEALS: u64 = 1 << 26;

pub struct Vault {
    pub root: PathBuf,
    pub dir: PathBuf,
    pub state: State,
    pub local: Key,
    pub shared: Key,
    db: Connection,
    _lease: File,
}
pub fn home() -> Result<PathBuf> {
    let base = if let Some(p) = std::env::var_os("KAKIKAKE_HOME") {
        PathBuf::from(p)
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(Error::NeedInput)?).join("Kakikake")
    } else {
        PathBuf::from(std::env::var_os("HOME").ok_or(Error::NeedInput)?)
            .join(".local/share/kakikake")
    };
    if !base.is_absolute()
        || base
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(Error::Invalid);
    }
    Ok(base.join("vaults-v1"))
}
fn locator(root: &Path) -> Result<String> {
    let mut s = root.to_str().ok_or(Error::Invalid)?.replace('\\', "/");
    if cfg!(any(windows, target_os = "macos")) {
        s = s.trim_start_matches("//?/").to_lowercase();
    }
    Ok(digest(s.as_bytes()))
}
pub fn directory(root: &Path) -> Result<PathBuf> {
    Ok(home()?.join(locator(root)?))
}

pub fn private_tree(path: &Path) -> Result<()> {
    if !path.try_exists()? {
        let parent = path.parent().ok_or(Error::Invalid)?;
        disk::create_dir_all(parent)?;
        if let Err(e) = crypto::create_private_dir(path)
            && !path.try_exists()?
        {
            return Err(e.into());
        }
    }
    crypto::check_private_dir(path)?;
    Ok(())
}

pub fn ensure_separate(a: &Path, b: &Path) -> Result<()> {
    let normalized = |p: &Path| -> Result<String> {
        let mut tail = Vec::new();
        let mut parent = p;
        while !parent.try_exists()? {
            tail.push(parent.file_name().ok_or(Error::Invalid)?);
            parent = parent.parent().ok_or(Error::Invalid)?;
        }
        let mut abs = parent.canonicalize()?;
        for t in tail.into_iter().rev() {
            abs.push(t);
        }
        let mut s = abs.to_str().ok_or(Error::Invalid)?.replace('\\', "/");
        if cfg!(any(windows, target_os = "macos")) {
            s = s.trim_start_matches("//?/").to_lowercase();
        }
        Ok(format!("{}/", s.trim_end_matches('/')))
    };
    if !a.is_absolute()
        || !b.is_absolute()
        || a.components()
            .chain(b.components())
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(Error::Invalid);
    }
    let (x, y) = (normalized(a)?, normalized(b)?);
    if x.starts_with(&y) || y.starts_with(&x) {
        return Err(Error::Invalid);
    }
    Ok(())
}

pub fn lease(dir: &Path, name: &str, wait: Duration) -> Result<File> {
    crypto::check_private_dir(dir)?;
    let f = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(name))?;
    let started = Instant::now();
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(f),
            Err(std::fs::TryLockError::WouldBlock) if started.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(std::fs::TryLockError::WouldBlock) => return Err(Error::Busy),
            Err(_) => return Err(Error::Io),
        }
    }
}

fn connect(dir: &Path, new: bool) -> Result<Connection> {
    let file = dir.join("ledger.db");
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    if new {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let db = Connection::open_with_flags(file, flags)?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY; PRAGMA synchronous=FULL;")?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if new {
        if version != 0 {
            return Err(Error::Exists);
        }
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
           BEGIN IMMEDIATE;
           CREATE TABLE state (id INTEGER PRIMARY KEY CHECK (id=1), sealed BLOB NOT NULL) STRICT;
           CREATE TABLE body (id TEXT PRIMARY KEY, sealed BLOB NOT NULL) STRICT, WITHOUT ROWID;
           PRAGMA user_version=1; COMMIT;",
        )?;
    } else if version != FORMAT {
        return Err(Error::Corrupt);
    }
    let mode: String = db.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
    let sync: u32 = db.query_row("PRAGMA synchronous", [], |r| r.get(0))?;
    let fk: bool = db.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
    if mode != "wal" || sync != 2 || !fk {
        return Err(Error::Io);
    }
    Ok(db)
}

// 自動記録のログには専用テーブルを使う。ログの表示中は writer.lock を保持しない。
pub(super) fn watch_db(dir: &Path, write: bool) -> Result<Connection> {
    crypto::check_private_dir(dir)?;
    if write {
        return connect(dir, false);
    }
    let db = Connection::open_with_flags(
        dir.join("ledger.db"),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;")?;
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != FORMAT {
        return Err(Error::Corrupt);
    }
    Ok(db)
}

fn load_state(dir: &Path) -> Result<(Key, State, Connection)> {
    crypto::check_private_dir(dir)?;
    let local = Key::load(&dir.join("local.key"), "kakikake-v1-local")?;
    let db = connect(dir, false)?;
    let sealed: Vec<u8> = db.query_row("SELECT sealed FROM state WHERE id=1", [], |r| r.get(0))?;
    let clear = Zeroizing::new(
        local.open(
            &[
                "ledger-v1",
                dir.file_name()
                    .and_then(|v| v.to_str())
                    .ok_or(Error::Invalid)?,
            ],
            &sealed,
        )?,
    );
    let mut state: State = serde_json::from_slice(&clear)?;
    state.reindex()?;
    if directory(Path::new(&state.root))? != dir {
        return Err(Error::Corrupt);
    }
    Ok((local, state, db))
}

pub(super) fn registered_dirs() -> Result<Vec<PathBuf>> {
    let base = home()?;
    if !base.try_exists()? {
        return Ok(Vec::new());
    }
    crypto::check_private_dir(&base)?;
    let mut dirs = Vec::new();
    for e in disk::read_dir(base)? {
        let e = e?;
        if e.file_type()?.is_dir()
            && e.file_name()
                .to_str()
                .is_some_and(|s| s.len() == 64 && is_hex(s))
        {
            dirs.push(e.path());
        }
    }
    Ok(dirs)
}

pub(super) fn registered_state(dir: &Path) -> Result<State> {
    let _lock = lease(dir, "writer.lock", Duration::from_secs(8))?;
    Ok(load_state(dir)?.1)
}

pub fn select(path: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = path {
        let root = fs::root(p).map_err(|_| Error::InvalidRoot)?;
        if !directory(&root)?.is_dir() {
            return Err(Error::NoVault);
        }
        return Ok(root);
    }
    let dirs = registered_dirs()?;
    match dirs.as_slice() {
        [] => return Err(Error::NoVault),
        [only] => return Ok(PathBuf::from(registered_state(only)?.root)),
        _ => {}
    }
    // ハッシュで候補を絞ってから、実際の祖先が登録時のフォルダか確認する。
    // 区切り文字や大文字小文字の正規化だけでは別のフォルダと一致し得る。
    for ancestor in std::env::current_dir()?.ancestors() {
        let Ok(id) = locator(ancestor) else { continue };
        if let Some(dir) = dirs.iter().find(|dir| dir.file_name() == Some(id.as_ref())) {
            let state = registered_state(dir)?;
            if fs::root_identity(ancestor).is_ok_and(|id| id == state.root_id) {
                return Ok(PathBuf::from(state.root));
            }
        }
    }
    Err(Error::AmbiguousVault)
}

/// watch status / stop / logs 専用。作業フォルダを移動した後でも登録名から本人のデータフォルダを
/// 特定できる。ここで得たパスを原本の読み書きや自動記録の開始には用いない。
pub fn select_control(path: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = path
        && !path.as_os_str().is_empty()
        && !path
            .components()
            .any(|part| part == std::path::Component::ParentDir)
    {
        let original: PathBuf = std::path::absolute(path)?.components().collect();
        let dir = directory(&original)?;
        if dir.is_dir() {
            crypto::check_private_dir(&dir)?;
            return Ok(original);
        }
    }
    select(path)
}

// 他の作業領域の内部に管理ファイルやキーファイルを置かない。
pub fn validate_layout(root: &Path, extra: &[&Path]) -> Result<()> {
    validate_locations(root, extra, true)
}

// 復元先と復元キーは、登録済みの別 Vault の作業領域にも置かない。
pub fn validate_output(path: &Path) -> Result<()> {
    // 登録情報の直下に限らず、本人が管理用に分けた領域全体を出力先から外す。
    ensure_separate(home()?.parent().ok_or(Error::Invalid)?, path)?;
    validate_locations(path, &[], false)
}

// 確認中に追加された登録も照合する。既存の登録領域がある場合は
// 出力の確定まで登録を直列化する。単独の復元では初期化を行わない。
pub fn guard_output(path: &Path) -> Result<Option<File>> {
    let base = home()?;
    let guard = if base.try_exists()? {
        Some(lease(&base, "registry.lock", Duration::from_secs(2))?)
    } else {
        None
    };
    validate_output(path)?;
    Ok(guard)
}

fn validate_locations(root: &Path, extra: &[&Path], registering: bool) -> Result<()> {
    let base = home()?;
    ensure_separate(&base, root)?;
    for (i, p) in extra.iter().enumerate() {
        ensure_separate(root, p)?;
        ensure_separate(&base, p)?;
        for other in &extra[..i] {
            ensure_separate(p, other)?;
        }
    }
    if !base.try_exists()? {
        return Ok(());
    }
    crypto::check_private_dir(&base)?;
    for dir in disk::read_dir(base)? {
        let dir = dir?;
        if dir.file_type()?.is_dir()
            && dir
                .file_name()
                .to_str()
                .is_some_and(|s| s.len() == 64 && is_hex(s))
        {
            if registering && dir.path() == directory(root)? {
                return Err(Error::Exists);
            }
            let previous = load_state(&dir.path())?.1;
            if !registering
                && let Some(super::storage::Remote::Git(ref url)) = previous.settings.remote
                && Path::new(url).is_absolute()
            {
                ensure_separate(Path::new(url), root)?;
            }
            let old = Path::new(&previous.root);
            ensure_separate(old, root)?;
            for p in extra {
                ensure_separate(old, p)?;
            }
        }
    }
    Ok(())
}

impl Vault {
    #[cfg(not(windows))]
    pub(super) fn close_database_and_rename(self, destination: &Path) -> Result<()> {
        let Self {
            db, dir, _lease, ..
        } = self;
        drop(db);
        std::fs::rename(dir, destination)?;
        Ok(())
    }

    pub fn create(root: PathBuf, state: State, shared: Key) -> Result<Self> {
        let dir = directory(&root)?;
        if dir.try_exists()? {
            return Err(Error::Exists);
        }
        crypto::create_private_dir(&dir)?;
        let lock = lease(&dir, "writer.lock", Duration::ZERO)?;
        let local = Key::generate()?;
        local.protect(&dir.join("local.key"), "kakikake-v1-local")?;
        shared.protect(&dir.join("vault.key"), &state.vault)?;
        let db = connect(&dir, true)?;
        let mut this = Self {
            root,
            dir,
            state,
            db,
            local,
            shared,
            _lease: lock,
        };
        this.save()?;
        Ok(this)
    }
    pub fn open(root: &Path) -> Result<Self> {
        let mut v = Self::open_registered(root)?;
        v.state.ignore = super::ignore::Rules::load(&v.root, v.state.settings.sync_ignore)?;
        Ok(v)
    }
    /// 履歴の閲覧では受信対象外の判定だけにルールを使う。ファイルを読めない場合も
    /// 手元の履歴は表示し、対象外と確認できない未受信分は従来どおり未確認とする。
    pub(super) fn open_history(root: &Path) -> Result<Self> {
        let mut v = Self::open_registered(root)?;
        if !v.state.sync.awaiting.is_empty() {
            v.state.ignore = super::ignore::Rules::load(&v.root, v.state.settings.sync_ignore)
                .unwrap_or_default();
        }
        Ok(v)
    }
    fn open_registered(root: &Path) -> Result<Self> {
        let dir = directory(root)?;
        let lock = lease(&dir, "writer.lock", Duration::from_secs(8))?;
        let (local, state, db) = load_state(&dir)?;
        let shared = Key::load(&dir.join("vault.key"), &state.vault)?;
        let v = Self {
            root: PathBuf::from(&state.root),
            dir,
            state,
            db,
            local,
            shared,
            _lease: lock,
        };
        v.check_root()?;
        Ok(v)
    }
    pub fn check_root(&self) -> Result<()> {
        if fs::root_identity(&self.root).map_err(|_| Error::InvalidRoot)? != self.state.root_id {
            return Err(Error::InvalidRoot);
        }
        Ok(())
    }
    pub fn has_body(&self, id: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM body WHERE id=?1)",
            [id],
            |row| row.get(0),
        )?)
    }
    pub fn raw(&self, block: &str) -> Result<Vec<u8>> {
        let sealed: Vec<u8> =
            self.db
                .query_row("SELECT sealed FROM body WHERE id=?1", [block], |r| r.get(0))?;
        Ok(self
            .local
            .open(&["body-v1", &self.state.vault, block], &sealed)?)
    }
    pub fn bytes(&self, h: &Header) -> Result<Vec<u8>> {
        let b = self.raw(&h.id)?;
        if !h.matches(&b) {
            return Err(Error::Corrupt);
        }
        Ok(b)
    }
    pub fn save(&mut self) -> Result<()> {
        self.commit(&[])
    }
    pub fn commit(&mut self, blocks: &[(&str, &[u8])]) -> Result<()> {
        self.store(blocks, &[])
    }
    // 本文の取り除きと、対応する履歴情報の更新を必ず同じトランザクションで行う。
    pub fn remove_bodies(&mut self, ids: &[&str]) -> Result<()> {
        self.store(&[], ids)
    }
    fn store(&mut self, blocks: &[(&str, &[u8])], remove: &[&str]) -> Result<()> {
        self.state.local_seals += blocks.len() as u64 + 1;
        if self.state.local_seals > MAX_SEALS {
            return Err(Error::Limit);
        }
        let data = Zeroizing::new(serde_json::to_vec(&self.state)?);
        let cipher = self
            .local
            .seal(&["ledger-v1", &locator(&self.root)?], &data)?;
        let tx = self.db.transaction()?;
        for &id in remove {
            if tx.execute("DELETE FROM body WHERE id=?1", [id])? != 1 {
                return Err(Error::Corrupt);
            }
        }
        for &(id, bytes) in blocks {
            let sealed = self
                .local
                .seal(&["body-v1", &self.state.vault, id], bytes)?;
            tx.execute(
                "INSERT INTO body(id,sealed) VALUES(?1,?2)",
                params![id, sealed],
            )?;
        }
        tx.execute("INSERT INTO state (id,sealed) VALUES (1,?1) ON CONFLICT(id) DO UPDATE SET sealed=excluded.sealed",[cipher])?;
        tx.commit()?;
        Ok(())
    }
    pub fn reserve_ticket(&mut self) -> Result<()> {
        self.state.local_seals += 1;
        self.save()
    }
    pub fn reserve_shared(&mut self, count: u64) -> Result<()> {
        self.state.shared_seals += count;
        if self.state.shared_seals > MAX_SEALS {
            return Err(Error::Limit);
        }
        self.save()
    }
}
