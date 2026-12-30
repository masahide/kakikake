use super::{QueryError, log, search};
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cursor(pub [u8; 16]);

pub(super) enum Continuation {
    Log(log::Snapshot),
    Search(search::Snapshot),
}

// Reader内で両コマンド合わせて最大16件。次ページを開いた時点で前の値は失効する。
const MAX_CURSORS: usize = 16;

#[derive(Default)]
pub(super) struct Cursors(VecDeque<(Cursor, Continuation)>);

impl Cursors {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn take(
        &mut self,
        key: Cursor,
        accepts: impl Fn(&Continuation) -> bool,
    ) -> Option<Continuation> {
        let index = self
            .0
            .iter()
            .position(|(k, state)| *k == key && accepts(state))?;
        self.0.remove(index).map(|(_, state)| state)
    }

    pub(super) fn save(&mut self, state: Continuation) -> Result<Cursor, QueryError> {
        let mut key = Cursor([0; 16]);
        getrandom::fill(&mut key.0).map_err(|_| QueryError::IoError)?;
        if self.0.iter().any(|(old, _)| *old == key) {
            return Err(QueryError::IoError);
        }
        if self.0.len() == MAX_CURSORS {
            self.0.pop_front();
        }
        self.0.push_back((key, state));
        Ok(key)
    }
}
