//! ファイルを開き直さずに実体の照合、書き込み、読み戻し、履歴データベースの確定まで行う。
use super::{Error, Result, fs, ledger::Vault, model::*, scan};
use std::io::ErrorKind;

impl Vault {
    pub fn head_set(&self, file: &str) -> Result<Vec<String>> {
        if self.state.sync.retired.contains(file) {
            return Err(Error::Withheld);
        }
        if self.state.sync.stopping.contains(file) {
            return Err(Error::InDoubt);
        }
        Ok(self.state.heads(file))
    }
    pub fn representative(&self, heads: &[String]) -> Result<String> {
        let first = heads.iter().min().ok_or(Error::NotFound)?;
        let a = self.visible_header(first)?;
        if heads.len() > 1 {
            let bytes = self.bytes(a)?;
            for other in heads.iter().filter(|s| *s != first) {
                let b = self.visible_header(other)?;
                if !a.same_result(b) || self.bytes(b)? != bytes {
                    return Err(Error::Conflict);
                }
            }
        }
        Ok(first.clone())
    }
    pub fn visible_header(&self, id: &str) -> Result<&Header> {
        let Some(entry) = self.state.entry(id) else {
            return Err(match self.state.sync.awaiting.get(id) {
                Some(h) if !self.state.suppressed(&h.file) => {
                    if self.state.sync.pruned.contains(id) {
                        Error::HistoryPruned
                    } else {
                        Error::NotDownloaded
                    }
                }
                _ => Error::NotFound,
            });
        };
        if entry.detection.is_some() || self.state.suppressed(&entry.h.file) {
            return Err(Error::Withheld);
        }
        if self.state.sync.pruned.contains(id) {
            return Err(Error::HistoryPruned);
        }
        Ok(&entry.h)
    }
    pub fn bound_bytes(&self, binding: &Binding) -> Result<Vec<u8>> {
        let first = binding.bases.first().ok_or(Error::Corrupt)?;
        let entry = self.state.entry(first).ok_or(Error::Corrupt)?;
        if entry.detection.is_some() || self.state.suppressed(&entry.h.file) {
            return Err(Error::Withheld);
        }
        // 受信確認済みでも原本への反映が保留されていることがある。
        // 整理通知を受けた旧基点は、原本の照合に限って反映完了まで使う。
        self.bytes(&entry.h)
    }
    pub fn check_binding(&self, b: &Binding) -> Result<Vec<u8>> {
        if b.absent {
            return Err(Error::Stale);
        }
        let s = fs::read(&self.root, &b.path).map_err(|e| match e.kind() {
            ErrorKind::NotFound => Error::Stale,
            _ => Error::Io,
        })?;
        if scan::detect(&b.path, &s.bytes).is_some() {
            return Err(Error::Withheld);
        }
        if b.identity != s.identity || self.bound_bytes(b)? != s.bytes {
            return Err(Error::Stale);
        }
        Ok(s.bytes)
    }
    pub fn prepare(&mut self, plan: Write, data: Option<&[u8]>) -> Result<()> {
        plan.h.validate()?;
        self.state.ignore.require_tracked(&plan.h.path)?;
        self.check_root()?;
        if self.state.writes.contains_key(&plan.request) {
            return Err(Error::Reused);
        }
        if self.state.pending(&plan.h.file)
            || self
                .state
                .pending_writes()
                .any(|w| same_path(&w.h.path, &plan.h.path))
        {
            return Err(Error::InDoubt);
        }
        if self.state.waiting(&plan.h.file) || self.head_set(&plan.h.file)? != plan.expected_heads {
            return Err(Error::Stale);
        }
        let id = plan.h.id.clone();
        let req = plan.request.clone();
        if let Some(b) = data
            && (!plan.h.matches(b) || scan::detect(&plan.h.path, b).is_some())
        {
            return Err(Error::Withheld);
        }
        self.state.writes.insert(req, plan);
        if let Some(b) = data {
            self.commit(&[(&id, b)])
        } else {
            self.save()
        }
    }

    fn set_step(&mut self, req: &str, step: Step) -> Result<()> {
        self.state.writes.get_mut(req).ok_or(Error::Io)?.step = step;
        self.save()
    }
    fn cancel(&mut self, req: &str, why: Error) -> Result<()> {
        self.set_step(req, Step::Cancelled)?;
        Err(why)
    }
    // 最初の CREATE_NEW は追跡対象外の空ファイルに限定する。実体IDの永続化前に
    // 異常終了しても、利用者の指定したファイル名で空の原本が現れることはない。
    fn create_target(&mut self, req: &str, path: &str) -> Result<fs::Guard> {
        let (directory, leaf) = path
            .rsplit_once('/')
            .map_or(("", path), |(dir, name)| (&path[..=dir.len()], name));
        let temp = format!("{directory}.kakikake-{}.tmp", id()?);
        let mut guard = fs::create(&self.root, &temp)?;
        let mut publish = || -> Result<()> {
            let snapshot = guard.snapshot()?;
            if !snapshot.bytes.is_empty() {
                return Err(Error::InDoubt);
            }
            self.state
                .writes
                .get_mut(req)
                .ok_or(Error::Corrupt)?
                .identity = Some(snapshot.identity);
            self.save()?;
            guard.publish_new(leaf)?;
            Ok(())
        };
        if let Err(e) = publish() {
            guard.discard_stage();
            return Err(e);
        }
        Ok(guard)
    }

    pub fn perform(&mut self, req: &str) -> Result<()> {
        let w = self.state.writes.get(req).ok_or(Error::Io)?.clone();
        if w.step != Step::Prepared {
            return Err(Error::InDoubt);
        }
        self.check_root()?;
        let h = &w.h;
        self.state.ignore.require_tracked(&h.path)?;
        if self.state.sync.retired.contains(&h.file) {
            return self.cancel(req, Error::Withheld);
        }
        if w.generation != self.state.settings.generation
            || self.head_set(&h.file)? != w.expected_heads
            || self.state.waiting(&h.file)
            || self.state.candidates.contains_key(&h.file)
            || self.state.missing.contains(&h.file)
        {
            return self.cancel(req, Error::Stale);
        }
        let expected = match &w.before {
            None => Vec::new(),
            Some(b) if !b.absent && b.path == h.path => self.bound_bytes(b)?,
            _ => return self.cancel(req, Error::Stale),
        };
        let bytes = self.bytes(h)?;
        if let Err(e) = super::ignore::Rules::validate_file(&h.path, &bytes) {
            return self.cancel(req, e);
        }
        if scan::detect(&h.path, &bytes).is_some() || scan::detect(&h.path, &expected).is_some() {
            return self.cancel(req, Error::Withheld);
        }
        let new_file = w.before.is_none();
        let mut guard: fs::Guard = if new_file {
            match self.create_target(req, &h.path) {
                Ok(g) => g,
                Err(e) => return self.cancel(req, e),
            }
        } else {
            match fs::open(&self.root, &h.path) {
                Ok(g) => g,
                Err(e) if e.kind() == ErrorKind::NotFound => return self.cancel(req, Error::Stale),
                Err(e) if e.kind() == ErrorKind::InvalidInput => {
                    return self.cancel(req, Error::Invalid);
                }
                Err(_) => return Err(Error::Io),
            }
        };
        self.check_root()?;
        let before = guard.snapshot()?;
        if before.bytes != expected
            || w.before
                .as_ref()
                .is_some_and(|b| before.identity != b.identity)
        {
            return self.cancel(req, Error::Stale);
        }
        let active = self.state.writes.get_mut(req).ok_or(Error::Io)?;
        active.identity = Some(before.identity);
        self.set_step(req, Step::Writing)?;
        if guard
            .write_checked(
                &expected,
                &bytes,
                h.change == Change::Appended && !w.incoming,
            )
            .is_err()
        {
            return Err(Error::InDoubt);
        }
        self.finish(req, before.parent_id)
            .map_err(|_| Error::InDoubt)
    }
    fn finish(&mut self, req: &str, parent_id: String) -> Result<()> {
        let w = self.state.writes.get(req).ok_or(Error::Corrupt)?.clone();
        let h = w.h;
        if !w.incoming {
            self.state.push(Entry {
                h: h.clone(),
                detection: None,
                private: w.private || !self.state.in_scope(&h.path),
                sent: None,
                received: None,
            })?;
        }
        let bases = if w.incoming {
            w.expected_heads
        } else {
            vec![h.id.clone()]
        };
        self.state.bindings.insert(
            h.file.clone(),
            Binding {
                path: h.path,
                identity: w.identity.ok_or(Error::Corrupt)?,
                parent_id,
                bases,
                absent: false,
            },
        );
        self.state.holds.remove(&h.file);
        self.state.missing.remove(&h.file);
        self.set_step(req, Step::Done)
    }

    // 開始後の書き直しは行わない。同じ実体に予定結果があるときだけDBを確定する。
    pub fn recover(&mut self) -> Result<()> {
        self.check_root()?;
        let jobs = self
            .state
            .writes
            .values()
            .filter(|w| matches!(w.step, Step::Writing | Step::Prepared))
            .cloned()
            .collect::<Vec<_>>();
        for w in jobs {
            let h = &w.h;
            // 設定が戻るまで、処理中の原本もそのまま残す。
            if self.state.ignore.ignored(&h.path) {
                continue;
            }
            if self.state.sync.retired.contains(&h.file) {
                self.set_step(&w.request, Step::Blocked)?;
                continue;
            }
            if w.step == Step::Prepared {
                let changed = match (&w.before, fs::read(&self.root, &h.path)) {
                    (None, Ok(s)) => {
                        // 公開直後の停止、または他のアプリによる同名の作成。自動記録しない。
                        let key = id()?;
                        let plan = self
                            .state
                            .writes
                            .get_mut(&w.request)
                            .ok_or(Error::Corrupt)?;
                        plan.step = Step::Blocked;
                        plan.observed_identity = Some(s.identity);
                        plan.observed = Some(key.clone());
                        self.commit(&[(&key, &s.bytes)])?;
                        continue;
                    }
                    (None, Err(e)) if e.kind() != ErrorKind::NotFound || w.identity.is_some() => {
                        // 読めない間に同じ依頼が来ても CREATE_NEW を再試行しない。
                        self.set_step(&w.request, Step::Blocked)?;
                        continue;
                    }
                    (Some(_), Err(e)) if e.kind() == ErrorKind::NotFound => true,
                    (Some(b), Ok(s)) => b.identity != s.identity || self.bound_bytes(b)? != s.bytes,
                    _ => false,
                };
                if changed
                    || w.generation != self.state.settings.generation
                    || self.head_set(&h.file)? != w.expected_heads
                {
                    self.set_step(&w.request, Step::Cancelled)?;
                } else if w.incoming {
                    // 受信の自動反映は次回の同期で最新の通知と範囲を確認し直す。
                    self.set_step(&w.request, Step::Cancelled)?;
                }
                continue;
            }
            let mut current = None;
            match fs::open(&self.root, &h.path) {
                Ok(mut g) => {
                    let s = g.snapshot()?;
                    if w.identity.as_ref() == Some(&s.identity)
                        && self.bytes(h)? == s.bytes
                        && scan::detect(&h.path, &s.bytes).is_none()
                    {
                        g.flush()?;
                        if g.snapshot()?.bytes == s.bytes {
                            self.finish(&w.request, s.parent_id)?;
                            continue;
                        }
                    }
                    current = Some(s);
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(_) => continue, // 一時的な排他では再照合の余地を残す。
            }
            let plan = self
                .state
                .writes
                .get_mut(&w.request)
                .ok_or(Error::Corrupt)?;
            plan.step = Step::Blocked;
            if let Some(s) = current {
                plan.observed_identity = Some(s.identity);
                let key = id()?;
                plan.observed = Some(key.clone());
                self.commit(&[(&key, &s.bytes)])?;
            } else {
                self.save()?;
            }
        }
        Ok(())
    }
}
