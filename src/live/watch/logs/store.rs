//! 自動記録のプロセスだけが追記する。履歴データベースの暗号化回数や同期対象には含めない。
use super::{Entry, Error, Result};
use crate::cli::live::{crypto::Key, ledger};
use rusqlite::{Connection, params};
use std::path::Path;

pub(super) const KEEP: u32 = 10_000;
const KEY_CONTEXT: &str = "kakikake-v1-watch";
const CREATE: &str =
    "CREATE TABLE watch_log (seq INTEGER PRIMARY KEY, sealed BLOB NOT NULL) STRICT;";

pub(super) struct Store {
    db: Connection,
    key: Key,
    vault: String,
}

fn exists(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='watch_log')",
        [],
        |row| row.get(0),
    )?)
}

impl Store {
    // 読むだけならテーブルもキーも作らない。旧バージョンで作った Vault は初回の自動記録時に準備する。
    pub(super) fn open(dir: &Path, write: bool) -> Result<Option<Self>> {
        let db = ledger::watch_db(dir, write)?;
        let path = dir.join("watch.key");
        let new = !exists(&db)?;
        if new {
            if !write {
                return Ok(None);
            }
            if !path.try_exists()? {
                Key::generate()?.protect(&path, KEY_CONTEXT)?;
            }
        }
        let key = Key::load(&path, KEY_CONTEXT)?;
        if new {
            db.execute_batch(CREATE)?;
        }
        let vault = dir
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(Error::Invalid)?
            .to_owned();
        Ok(Some(Self { db, key, vault }))
    }

    pub(super) fn last(&self) -> Result<u32> {
        Ok(self
            .db
            .query_row("SELECT coalesce(max(seq),0) FROM watch_log", [], |r| {
                r.get(0)
            })?)
    }

    pub(super) fn append(&mut self, entry: &Entry) -> Result<()> {
        // owner.lock とプロセス内の Mutex で採番を直列化。整理しても末尾は必ず残す。
        let seq = self.last()?.checked_add(1).ok_or(Error::Limit)?;
        if u64::from(seq) > ledger::MAX_SEALS {
            return Err(Error::Limit);
        }
        let sealed = self.key.seal(
            &["watch-v1", &self.vault, &seq.to_string()],
            &serde_json::to_vec(entry)?,
        )?;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO watch_log(seq,sealed) VALUES(?1,?2)",
            params![seq, sealed],
        )?;
        if seq > KEEP {
            tx.execute("DELETE FROM watch_log WHERE seq <= ?1", [seq - KEEP])?;
        }
        tx.commit()?;
        Ok(())
    }

    // 出力先の待ちや次のポーリングまで読み取りトランザクションを持ち越さない。
    pub(super) fn read(&self, after: u32, through: u32) -> Result<Vec<(u32, Entry)>> {
        let mut stmt = self.db.prepare_cached(
            "SELECT seq,sealed FROM watch_log WHERE seq>?1 AND seq<=?2 ORDER BY seq LIMIT 256",
        )?;
        let mut rows = stmt.query(params![after, through])?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let seq: u32 = row.get(0)?;
            let cipher = row.get_ref(1)?.as_blob().map_err(|_| Error::Corrupt)?;
            let data = self
                .key
                .open(&["watch-v1", &self.vault, &seq.to_string()], cipher)?;
            entries.push((seq, serde_json::from_slice(&data)?));
        }
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Event;
    use super::*;

    #[test]
    fn pruning_keeps_the_newest_entries_and_does_not_reuse_their_numbers() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(CREATE).unwrap();
        let mut store = Store {
            db,
            key: Key::generate().unwrap(),
            vault: "test".into(),
        };
        // 上限直前までの行をまとめて用意する。末尾の暗号化と整理は本番の処理を使う。
        store
            .db
            .execute(
                "WITH RECURSIVE ids(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM ids WHERE n < ?1)
             INSERT INTO watch_log SELECT n,zeroblob(0) FROM ids",
                [KEEP - 1],
            )
            .unwrap();
        for at in [1, 2, 3] {
            store
                .append(&Entry {
                    at,
                    event: Event::SyncStarted,
                })
                .unwrap();
        }
        let range: (u32, u32, u32) = store
            .db
            .query_row(
                "SELECT min(seq),max(seq),count(*) FROM watch_log",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(range, (3, KEEP + 2, KEEP));
        let tail = store.read(KEEP, KEEP + 2).unwrap();
        assert_eq!((tail[0].1.at, tail[1].1.at), (2, 3));
        store.db.execute(
            "UPDATE watch_log SET sealed=(SELECT sealed FROM watch_log WHERE seq=?1) WHERE seq=?2",
            [KEEP, KEEP + 1],
        ).unwrap();
        assert!(matches!(store.read(KEEP, KEEP + 2), Err(Error::Corrupt)));
    }
}
