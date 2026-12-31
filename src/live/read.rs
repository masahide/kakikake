//! Read a consistent, already-open ledger. No working file or link is opened.
use super::super::{Command, LogFilters, Output, SearchFilters, output::Display};
use super::{Error, Result, crypto::Key, fs, ledger::Vault, model};
use jiff::{Timestamp, tz::TimeZone};
use kakikake::{
    history::VersionId,
    query::{Compare, Day, LogQuery, SearchQuery, Show},
};
use std::collections::BTreeSet;

mod cursor;
mod records;
#[cfg(test)]
mod tests;

use cursor::{Page, Snapshot};
use records::View;

pub(super) fn run(v: &Vault, cmd: &Command, json: bool) -> Result<Output> {
    let zone = TimeZone::system();
    let ledger = Ledger {
        state: &v.state,
        local: &v.local,
        bytes: &|h| v.bytes(h),
    };
    execute(&ledger, cmd, &zone, json)
}

// No filesystem handle, write capability or Vault synchronization key is
// needed below this point. Tests use only an in-memory source of record bytes.
struct Ledger<'a> {
    state: &'a model::State,
    local: &'a Key,
    bytes: &'a dyn Fn(&model::Header) -> Result<Vec<u8>>,
}

fn execute(v: &Ledger<'_>, cmd: &Command, zone: &TimeZone, json: bool) -> Result<Output> {
    match cmd {
        Command::Log { filters, cursor } => log(v, zone, filters, cursor.as_deref(), json),
        Command::Search { filters, cursor } => search(v, zone, filters, cursor.as_deref(), json),
        Command::Show {
            refs,
            lines,
            compare,
        } => show(v, zone, refs, lines.as_deref(), compare.as_deref(), json),
        _ => Err(Error::Invalid),
    }
}

fn version_id(id: &str) -> Result<VersionId> {
    if !model::valid_id(id) {
        return Err(Error::Invalid);
    }
    let n = u128::from_str_radix(id, 16).map_err(|_| Error::Invalid)?;
    Ok(VersionId(n.to_be_bytes()))
}

fn timestamp(ms: i64) -> Result<Timestamp> {
    Timestamp::from_millisecond(ms).map_err(|_| Error::Corrupt)
}

fn folder(value: Option<&str>) -> Result<Option<String>> {
    value
        .map(|s| fs::relative(s.trim_end_matches(['/', '\\'])).map_err(|_| Error::Invalid))
        .transpose()
}

fn log_query(filters: &LogFilters) -> Result<LogQuery> {
    let day = match filters.day.as_deref() {
        None if filters.last_active_day => Day::LastActiveDay,
        None => Day::Recent,
        Some("today") => Day::Today,
        Some("yesterday") => Day::Yesterday,
        Some(date) if date.len() == 10 => Day::Date(date.parse().map_err(|_| Error::Invalid)?),
        _ => return Err(Error::Invalid),
    };
    if filters.limit == 0 || filters.device.as_deref() == Some("") {
        return Err(Error::Invalid);
    }
    Ok(LogQuery {
        day,
        limit: filters.limit,
        file: filters.file.as_deref().map(version_id).transpose()?,
        before: filters.before.as_deref().map(version_id).transpose()?,
        device: filters.device.clone(),
        path: folder(filters.path.as_deref())?,
    })
}

fn log(
    v: &Ledger<'_>,
    zone: &TimeZone,
    filters: &LogFilters,
    token: Option<&str>,
    json: bool,
) -> Result<Output> {
    let page = Page::start(v, zone, "log", filters, token)?;
    let query = log_query(filters)?;
    let now = timestamp(page.snapshot.now)?.to_zoned(zone.clone());
    let View {
        mut reader,
        merged,
        visibility,
    } = View::load(v, &page.snapshot, None)?;
    page.verify(&visibility)?;
    // Replay the Reader's own page boundaries. This retains the whole-scope
    // coverage and suppresses the overview on continuation pages.
    let mut cursor = None;
    for _ in 0..page.snapshot.pages {
        cursor = Some(
            reader
                .log(&query, &now, cursor)
                .data
                .next_cursor
                .ok_or(Error::Cursor)?,
        );
    }
    let mut report = reader.log(&query, &now, cursor);
    page.snapshot.coverage(&mut report);
    let display = Display {
        zone,
        paused: page.snapshot.paused,
        merged: &merged,
    };
    let next = page.next(v, visibility, report.data.next_cursor.is_some())?;
    Ok(display.log(report, next, json))
}

fn search(
    v: &Ledger<'_>,
    zone: &TimeZone,
    filters: &SearchFilters,
    token: Option<&str>,
    json: bool,
) -> Result<Output> {
    let page = Page::start(v, zone, "search", filters, token)?;
    let query = SearchQuery {
        terms: filters.terms.clone(),
        history: filters.history,
        deleted: filters.deleted,
        path: folder(filters.path.as_deref())?,
        limit: filters.limit,
    };
    let View {
        mut reader,
        merged,
        visibility,
    } = View::load(v, &page.snapshot, None)?;
    page.verify(&visibility)?;
    let mut cursor = None;
    for _ in 0..page.snapshot.pages {
        cursor = Some(
            reader
                .search(&query, cursor)
                .data
                .next_cursor
                .ok_or(Error::Cursor)?,
        );
    }
    let mut report = reader.search(&query, cursor);
    page.snapshot.coverage(&mut report);
    let display = Display {
        zone,
        paused: page.snapshot.paused,
        merged: &merged,
    };
    let next = page.next(v, visibility, report.data.next_cursor.is_some())?;
    Ok(display.search(report, filters.history, next, json))
}

fn show(
    v: &Ledger<'_>,
    zone: &TimeZone,
    refs: &[String],
    lines: Option<&str>,
    compare: Option<&str>,
    json: bool,
) -> Result<Output> {
    let ids = refs
        .iter()
        .map(|s| version_id(s))
        .collect::<Result<Vec<_>>>()?;
    let query = match (ids.as_slice(), lines, compare) {
        ([id], Some(range), None) => {
            let (start, end) = range.split_once('-').ok_or(Error::Invalid)?;
            let line = |s: &str| s.parse::<usize>().map_err(|_| Error::Invalid);
            Show::Lines(*id, line(start)?..=line(end)?)
        }
        ([id], None, Some("current")) => Show::Compare(*id, Compare::Current),
        ([id], None, Some(other)) => Show::Compare(*id, Compare::Version(version_id(other)?)),
        (_, None, None) => Show::Many(&ids),
        _ => return Err(Error::Invalid),
    };
    // Explicit comparisons can name two different files. Unrelated files'
    // plaintext is never needed to discover their current or adjacent versions.
    let state = v.state;
    let files: BTreeSet<_> = refs
        .iter()
        .map(String::as_str)
        .chain(compare)
        .filter_map(|id| {
            state
                .entry(id)
                .map(|e| &e.h)
                .or_else(|| state.sync.awaiting.get(id))
        })
        .map(|h| h.file.as_str())
        .collect();
    let snapshot = Snapshot::new(state);
    let view = View::load(v, &snapshot, Some(&files))?;
    let display = Display {
        zone,
        paused: snapshot.paused,
        merged: &view.merged,
    };
    Ok(display.show(view.reader.show(query), compare.is_some(), json))
}
