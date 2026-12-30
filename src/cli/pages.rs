//! 不変のデモを別プロセスから開き直す。Readerのセッション用カーソルとは別に扱う。
use super::{LogFilters, Output, SearchFilters, output};
use crate::demo::{self, Scenario};
use kakikake::query::{QueryError, Reader, SearchQuery};
use std::hash::{DefaultHasher, Hash, Hasher};

enum Conditions<'a> {
    Log(Scenario, &'a LogFilters),
    Search(Scenario, &'a SearchFilters),
}

impl Conditions<'_> {
    // デモの条件取り違えを検出するための照合値。認証には使わない。
    fn token(&self, position: u32) -> String {
        let mut hash = DefaultHasher::new();
        match self {
            Self::Log(scenario, filters) => {
                ("demo-log-v1", scenario, filters, position).hash(&mut hash)
            }
            Self::Search(scenario, filters) => {
                ("demo-search-v1", scenario, filters, position).hash(&mut hash)
            }
        }
        format!("d1-{position:04x}-{:016x}", hash.finish())
    }

    fn position(&self, token: &str) -> Result<u32, QueryError> {
        let n = token
            .get(3..7)
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .ok_or(QueryError::InvalidCursor)?;
        if n >= demo::record_bound() || token != self.token(n) {
            return Err(QueryError::InvalidCursor);
        }
        Ok(n)
    }
}

pub(super) fn log(
    scenario: Scenario,
    filters: &LogFilters,
    cursor: Option<&str>,
    json: bool,
) -> Result<Output, QueryError> {
    log_from(&mut demo::reader(scenario), scenario, filters, cursor, json)
}

pub(super) fn log_from(
    reader: &mut Reader,
    scenario: Scenario,
    filters: &LogFilters,
    cursor: Option<&str>,
    json: bool,
) -> Result<Output, QueryError> {
    let key = Conditions::Log(scenario, filters);
    let mut query = filters.query()?;
    let boundary = cursor
        .map(|token| key.position(token))
        .transpose()?
        .map(demo::id);
    // --before は対象範囲を変える。固定デモだけは元の条件で全件を一度読み、
    // 期間・除外・部分失敗を維持したまま、古い順の明細を末尾から区切る。
    query.limit = demo::record_bound() as usize;
    let mut report = reader.log(&query, &demo::morning(), None);
    let items = &mut report.data.items;
    if let Some(id) = boundary {
        let end = items
            .iter()
            .position(|entry| entry.item.id == id)
            .ok_or(QueryError::InvalidCursor)?;
        if end == 0 || !(items.len() - end).is_multiple_of(filters.limit) {
            return Err(QueryError::InvalidCursor);
        }
        items.truncate(end);
        report.data.overview = None;
    }
    let start = items.len().saturating_sub(filters.limit);
    items.drain(..start);
    let next = (start > 0).then(|| key.token(u128::from_be_bytes(items[0].item.id.0) as u32));
    Ok(output::log(report, next, json))
}

pub(super) fn search(
    scenario: Scenario,
    filters: &SearchFilters,
    cursor: Option<&str>,
    json: bool,
) -> Result<Output, QueryError> {
    let key = Conditions::Search(scenario, filters);
    if filters.limit == 0 {
        return Err(QueryError::InvalidArgument);
    }
    let offset = match cursor {
        None => 0,
        Some(token) => key.position(token)? as usize,
    };
    // 固定デモの件数が上限。Readerが集約・整列した結果を1回だけ取得して切り出す。
    let query = SearchQuery {
        terms: filters.terms.clone(),
        history: filters.history,
        deleted: filters.deleted,
        path: filters.path.clone(),
        limit: demo::record_bound() as usize,
    };
    let mut reader = demo::reader(scenario);
    let mut report = reader.search(&query, None);
    let items = &mut report.data.items;
    if cursor.is_some()
        && (offset == 0 || offset >= items.len() || !offset.is_multiple_of(filters.limit))
    {
        return Err(QueryError::InvalidCursor);
    }
    items.drain(..offset);
    let next = (items.len() > filters.limit).then(|| key.token((offset + filters.limit) as u32));
    items.truncate(filters.limit);
    Ok(output::search(report, filters.history, next, json))
}
