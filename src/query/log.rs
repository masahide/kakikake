use super::*;
use jiff::{Zoned, civil::Date, tz::TimeZone};
use similar::{ChangeTag, TextDiff};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Day {
    #[default]
    Recent,
    Today,
    Yesterday,
    Date(Date),
    LastActiveDay,
}

#[derive(Clone, PartialEq, Eq)]
pub struct LogQuery {
    pub day: Day,
    pub before: Option<VersionId>,
    pub file: Option<VersionId>,
    pub device: Option<String>,
    pub path: Option<String>,
    pub limit: usize,
}

impl Default for LogQuery {
    fn default() -> Self {
        Self {
            day: Day::Recent,
            before: None,
            file: None,
            device: None,
            path: None,
            limit: 20,
        }
    }
}

pub struct Sample<'a> {
    pub id: VersionId,
    pub path: &'a str,
}

pub struct Hour<'a> {
    pub hour: Zoned,
    pub count: usize,
    pub samples: Vec<Sample<'a>>,
}

pub struct LogItem<'a> {
    pub item: Item<'a>,
    pub excerpt: Option<Excerpt<'a>>,
}

pub struct Excerpt<'a> {
    pub text: &'a str,
    pub removed: bool,
}

#[derive(Default)]
pub struct LogPage<'a> {
    pub range: Option<std::ops::Range<Zoned>>,
    pub overview: Option<Vec<Hour<'a>>>,
    pub items: Vec<LogItem<'a>>,
    pub next_cursor: Option<Cursor>,
}

// 本文・名前は複製せず、未読IDと初回の表示可能な現在候補を固定する。
pub(super) struct Snapshot {
    query: LogQuery,
    zone: TimeZone,
    range: Option<std::ops::Range<Zoned>>,
    coverage: Coverage,
    ids: Vec<VersionId>,
    current: BTreeMap<FileId, Current>,
}

impl Reader {
    /// 同一条件で1回ずつ使うカーソル。日付が変わっても初回の期間を使う。
    pub fn log(
        &mut self,
        query: &LogQuery,
        now: &Zoned,
        cursor: Option<Cursor>,
    ) -> Report<LogPage<'_>> {
        if self.locked {
            return Report::failure(QueryError::VaultLocked);
        }
        let state = match cursor {
            Some(key) => match self.cursors.take(key, |state| {
                matches!(state, Continuation::Log(s) if s.query == *query && s.zone == *now.time_zone())
            }) {
                Some(Continuation::Log(state)) => Ok(state),
                _ => Err(QueryError::InvalidCursor),
            },
            None => self.snapshot(query, now),
        };
        let mut state = match state {
            Ok(state) => state,
            Err(error) => return Report::failure(error),
        };
        let overview = if cursor.is_none() && query.day != Day::Recent {
            match overview(&self.records, &state.ids, &state.zone) {
                Ok(hours) => Some(hours),
                Err(error) => return Report::failure(error),
            }
        } else {
            None
        };
        let start = state.ids.len().saturating_sub(query.limit);
        let ids = state.ids.split_off(start);
        let range = state.range.clone();
        let coverage = state.coverage.clone();
        let error = coverage.partial_error();
        let currents: Vec<_> = ids
            .iter()
            .map(|id| state.current[&self.records[id].file].clone())
            .collect();
        let next_cursor = if state.ids.is_empty() {
            None
        } else {
            match self.cursors.save(Continuation::Log(state)) {
                Ok(cursor) => Some(cursor),
                Err(error) => return Report::failure(error),
            }
        };
        let mut items = Vec::with_capacity(ids.len());
        for (id, current) in ids.into_iter().zip(currents) {
            let Ok(record) = self.read(id) else {
                return Report::failure(QueryError::InvalidCursor);
            };
            items.push(LogItem {
                item: record.item(id, current),
                excerpt: self.excerpt(id, record),
            });
        }
        Report {
            data: LogPage {
                range,
                overview,
                items,
                next_cursor,
            },
            coverage,
            error,
        }
    }

    fn snapshot(&self, query: &LogQuery, now: &Zoned) -> Result<Snapshot, QueryError> {
        if query.limit == 0 {
            return Err(QueryError::InvalidArgument);
        }
        let file = query
            .file
            .map(|id| self.read(id).map(|r| r.file))
            .transpose()
            .map_err(Reason::error)?;
        let before = query
            .before
            .map(|id| self.read(id).map(|r| (r.source.time(), id)))
            .transpose()
            .map_err(Reason::error)?;
        let zone = now.time_zone();
        let mut day = match query.day {
            Day::Today => Some(now.date()),
            Day::Yesterday => Some(
                now.date()
                    .yesterday()
                    .map_err(|_| QueryError::InvalidArgument)?,
            ),
            Day::Date(day) => Some(day),
            Day::Recent | Day::LastActiveDay => None,
        };
        let mut skipped = BTreeMap::new();
        let mut ids = Vec::new();
        for (&id, record) in &self.records {
            let time = record.source.time();
            if before.is_some_and(|cutoff| (time, id) >= cutoff)
                || file.is_some_and(|file| file != record.file)
            {
                continue;
            }
            let date = time.to_zoned(zone.clone()).date();
            if query.day == Day::LastActiveDay {
                if date >= now.date() {
                    continue;
                }
            } else if day.is_some_and(|d| date != d) {
                continue;
            }
            match self.read_in_scope(id, query.path.as_deref(), query.device.as_deref()) {
                Ok(Some(_)) => {}
                Ok(None) => continue,
                Err(reason) => {
                    // 最後の作業日が確定するまで、理由ごとに最も新しい日だけを覚える。
                    let latest = skipped.entry(reason).or_insert(date);
                    *latest = date.max(*latest);
                    continue;
                }
            }
            if query.day == Day::LastActiveDay {
                if day.is_some_and(|d| d > date) {
                    continue;
                }
                if day != Some(date) {
                    day = Some(date);
                    ids.clear();
                }
            }
            ids.push(id);
        }
        let mut coverage = self.coverage();
        for (reason, latest) in skipped {
            if day.is_none_or(|start| latest >= start) {
                coverage.skip(reason);
            }
        }
        ids.sort_unstable_by_key(|&id| (self.records[&id].source.time(), id));
        let mut current = BTreeMap::new();
        for id in &ids {
            let file = self.records[id].file;
            current.entry(file).or_insert_with(|| self.current(file));
        }
        let range = day
            .map(|date| {
                let from = date.to_zoned(zone.clone())?;
                let until = date.tomorrow()?.to_zoned(zone.clone())?;
                Ok::<_, jiff::Error>(from..until)
            })
            .transpose()
            .map_err(|_| QueryError::InvalidArgument)?;
        Ok(Snapshot {
            query: query.clone(),
            zone: zone.clone(),
            range,
            coverage,
            ids,
            current,
        })
    }

    fn excerpt<'a>(&'a self, id: VersionId, record: &'a Record) -> Option<Excerpt<'a>> {
        let Body::Text(text) = &record.body else {
            return None;
        };
        let history = &self.files[&record.file];
        let mut parents = history.parents(id);
        let Some(parent) = parents.next() else {
            return (record.change == Change::Created)
                .then(|| text.lines().next())
                .flatten()
                .map(|text| Excerpt {
                    text,
                    removed: false,
                });
        };
        // 複数の親があるとき、どれか一つを変更元と決めつけない。
        if parents.next().is_some() || !history.can_excerpt(parent, id) {
            return None;
        }
        let Body::Text(old) = &self.read(parent).ok()?.body else {
            return None;
        };
        // LF・CRLFを比較前に外す。原文と行内の空白はそのままにする。
        let before: Vec<_> = old.lines().collect();
        let after: Vec<_> = text.lines().collect();
        let diff = TextDiff::from_slices(&before, &after);
        let mut removed = None;
        for change in diff.iter_all_changes() {
            let text = change.value();
            if text.is_empty() {
                continue;
            }
            match change.tag() {
                ChangeTag::Insert => {
                    return Some(Excerpt {
                        text,
                        removed: false,
                    });
                }
                ChangeTag::Delete if removed.is_none() => {
                    removed = Some(Excerpt {
                        text,
                        removed: true,
                    })
                }
                _ => {}
            }
        }
        removed
    }
}

fn overview<'a>(
    records: &'a BTreeMap<VersionId, Record>,
    ids: &[VersionId],
    zone: &TimeZone,
) -> Result<Vec<Hour<'a>>, QueryError> {
    let mut hours: Vec<Hour<'a>> = Vec::new();
    for &id in ids {
        let record = &records[&id];
        let local = record.source.time().to_zoned(zone.clone());
        if hours
            .last()
            .is_none_or(|h| h.hour.hour() != local.hour() || h.hour.offset() != local.offset())
        {
            // 夏時間終了日の同じ時台を二つの時差で区別する。
            let hour = local
                .date()
                .at(local.hour(), 0, 0, 0)
                .to_zoned(TimeZone::fixed(local.offset()))
                .map_err(|_| QueryError::InvalidArgument)?;
            hours.push(Hour {
                hour,
                count: 0,
                samples: vec![],
            });
        }
        let bucket = hours.last_mut().unwrap();
        bucket.count += 1;
        bucket
            .samples
            .retain(|s| records[&s.id].file != record.file);
        bucket.samples.push(Sample {
            id,
            path: &record.source.path,
        });
        if bucket.samples.len() > 3 {
            bucket.samples.remove(0);
        }
    }
    Ok(hours)
}
