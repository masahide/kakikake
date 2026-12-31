use super::*;
use std::borrow::Cow;

/// 各語は大文字小文字・改行を含めてそのまま照合する。path は当時のフォルダ。
#[derive(Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub terms: Vec<String>,
    pub path: Option<String>,
    pub history: bool,
    pub deleted: bool,
    pub limit: usize,
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self {
            terms: Vec::new(),
            path: None,
            history: false,
            deleted: false,
            limit: 20,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchField {
    Name,
    Body,
}

pub struct SearchMatch<'a> {
    pub field: MatchField,
    /// 本文は1始まり。ファイル名は None。
    pub line: Option<usize>,
    /// 最後のバージョンにあるファイル名か、行末の改行を除く該当行の全文。
    pub excerpt: &'a str,
}

pub struct SearchItem<'a> {
    pub item: Item<'a>,
    pub first_ref: VersionId,
    pub version_count: usize,
    pub is_deleted: bool,
    pub matches: Vec<SearchMatch<'a>>,
}

#[derive(Default)]
pub struct SearchPage<'a> {
    pub items: Vec<SearchItem<'a>>,
    pub next_cursor: Option<Cursor>,
}

struct Group {
    first: VersionId,
    last: VersionId,
    count: usize,
    deleted: bool,
}

// 一致した原文と行番号はカーソルに保存しない。次のページで、確定した末尾のバージョンから再取得する。
pub(super) struct Snapshot {
    query: SearchQuery,
    coverage: Coverage,
    groups: Vec<Group>,
    current: BTreeMap<FileId, Current>,
}

impl Reader {
    /// 同じバージョンのファイル名または本文に全語を含む候補を、新しい組から返す。
    pub fn search(
        &mut self,
        query: &SearchQuery,
        cursor: Option<Cursor>,
    ) -> Report<SearchPage<'_>> {
        if self.locked {
            return Report::failure(QueryError::VaultLocked);
        }
        let mut state = if let Some(key) = cursor {
            let saved = self.cursors.take(
                key,
                |s| matches!(s, Continuation::Search(page) if page.query == *query),
            );
            let Some(Continuation::Search(state)) = saved else {
                return Report::failure(QueryError::InvalidCursor);
            };
            state
        } else {
            if query.limit == 0
                || query.terms.is_empty()
                || query.terms.iter().any(String::is_empty)
                || query.path.as_deref() == Some("")
            {
                return Report::failure(QueryError::InvalidArgument);
            }
            self.search_snapshot(query)
        };

        let coverage = state.coverage.clone();
        let mut page = Vec::with_capacity(query.limit.min(state.groups.len()));
        while page.len() < query.limit {
            let Some(group) = state.groups.pop() else {
                break;
            };
            let file = self.records[&group.last].file;
            page.push((group, state.current[&file].clone()));
        }
        let next_cursor = if state.groups.is_empty() {
            None
        } else {
            match self.cursors.save(Continuation::Search(state)) {
                Ok(key) => Some(key),
                Err(error) => return Report::failure(error),
            }
        };
        let mut items = Vec::with_capacity(page.len());
        for (group, current) in page {
            let Ok(record) = self.read(group.last) else {
                return Report::failure(QueryError::InvalidCursor);
            };
            let Some(hits) = query.hits(record) else {
                return Report::failure(QueryError::InvalidCursor);
            };
            items.push(SearchItem {
                item: record.item(group.last, current),
                first_ref: group.first,
                version_count: group.count,
                is_deleted: group.deleted,
                matches: hits.into_matches(),
            });
        }
        Report {
            data: SearchPage { items, next_cursor },
            error: coverage.partial_error(),
            coverage,
        }
    }

    fn search_snapshot(&self, query: &SearchQuery) -> Snapshot {
        let mut state = Snapshot {
            query: query.clone(),
            coverage: self.coverage(),
            groups: Vec::new(),
            current: BTreeMap::new(),
        };
        for (&file, history) in &self.files {
            state.add_file(self, file, history);
        }
        // 親子関係で組を確定してから、表示する末尾の時刻とIDだけで並べる。
        state
            .groups
            .sort_unstable_by_key(|g| (self.records[&g.last].source.time(), g.last));
        state
    }
}

impl Snapshot {
    fn add_file(&mut self, reader: &Reader, file: FileId, history: &History) {
        // 既知の全候補が削除のときだけ削除済み。編集と競合する削除は保留する。
        let deleted = history
            .heads()
            .iter()
            .all(|id| reader.records[id].is_deletion());
        if deleted && !self.query.deleted {
            return;
        }
        let current = reader.current(file);

        let start = self.groups.len();
        let mut tails: BTreeMap<VersionId, (usize, Hits<'_>)> = BTreeMap::new();
        for &id in self.query.candidates(history, &current, deleted).iter() {
            // 直前の一致だけを引き継ぐ。非表示・対象外・不一致のときもそこで鎖を切る。
            let previous = if self.query.history {
                history
                    .linear_parent(id)
                    .and_then(|parent| tails.remove(&parent))
            } else {
                None
            };
            let record = match reader.read_in_scope(id, self.query.path.as_deref(), None) {
                Ok(Some(record)) => record,
                Ok(None) => continue,
                Err(reason) => {
                    self.coverage.skip(reason);
                    continue;
                }
            };
            let Some(hits) = self.query.hits(record) else {
                continue;
            };
            let index = match previous {
                Some((index, old)) if hits.same_fields(&old) => {
                    let group = &mut self.groups[index];
                    group.last = id;
                    group.count += 1;
                    index
                }
                _ => {
                    self.groups.push(Group {
                        first: id,
                        last: id,
                        count: 1,
                        deleted,
                    });
                    self.groups.len() - 1
                }
            };
            if self.query.history {
                tails.insert(id, (index, hits));
            }
        }
        if self.groups.len() != start {
            self.current.insert(file, current);
        }
    }
}

impl Record {
    fn is_deletion(&self) -> bool {
        self.change == Change::Deleted || matches!(self.body, Body::Deleted)
    }
}

// 照合用に借りる行は省略しない。行番号だけが変わっても、内容・順序・重複は比較する。
struct Hits<'a> {
    name: Option<&'a str>,
    lines: Vec<(usize, &'a str)>,
}

impl SearchQuery {
    fn candidates<'a>(
        &self,
        history: &'a History,
        current: &'a Current,
        deleted: bool,
    ) -> Cow<'a, [VersionId]> {
        if self.history {
            return Cow::Borrowed(history.in_order());
        }
        if !deleted && current.skipped.is_empty() {
            return Cow::Borrowed(&current.visible);
        }
        // 未確認の候補があるときは代表を選ばず、各バージョンの出典と閲覧可否から対象範囲を判定する。
        let mut ids = history.heads().clone();
        if deleted {
            // 削除記録は照合しない。許可された削除記録の直接の親だけを追加する。
            ids.extend(
                current
                    .visible
                    .iter()
                    .flat_map(|&id| history.direct_parents(id)),
            );
        }
        Cow::Owned(ids.into_iter().collect())
    }

    fn hits<'a>(&self, record: &'a Record) -> Option<Hits<'a>> {
        if record.is_deletion() {
            return None;
        }
        let name = record.source.path.rsplit(['/', '\\']).next()?;
        let mut found: Vec<_> = self.terms.iter().map(|term| name.contains(term)).collect();
        let name = found.contains(&true).then_some(name);
        let lines = match &record.body {
            Body::Text(body) => self.matching_lines(body, &mut found),
            _ => Vec::new(),
        };
        found
            .into_iter()
            .all(|seen| seen)
            .then_some(Hits { name, lines })
    }

    fn matching_lines<'a>(&self, body: &'a str, found: &mut [bool]) -> Vec<(usize, &'a str)> {
        let mut lines = Vec::new();
        let mut start = 0;
        let mut matched_until = 0;
        for (index, raw) in body.split_inclusive('\n').enumerate() {
            let end = start + raw.len();
            for (term, seen) in self.terms.iter().zip(&mut *found) {
                // 語の最初のLFをこの行の末尾に合わせる。CRも含めて原文のまま照合する。
                let until = if let Some(lf) = term.find('\n') {
                    let (first, rest) = term.split_at(lf + 1);
                    if !raw.ends_with(first) || !body[end..].starts_with(rest) {
                        continue;
                    }
                    end + rest.len()
                } else if raw.contains(term) {
                    end
                } else {
                    continue;
                };
                *seen = true;
                matched_until = matched_until.max(until);
            }
            // 重なる一致もすべて調べ、該当行は一度だけ返す。表示時だけ行末を外す。
            if start < matched_until {
                lines.push((index + 1, raw.lines().next().unwrap_or_default()));
            }
            start = end;
        }
        lines
    }
}

impl<'a> Hits<'a> {
    fn same_fields(&self, other: &Self) -> bool {
        self.name == other.name
            && self
                .lines
                .iter()
                .map(|(_, line)| line)
                .eq(other.lines.iter().map(|(_, line)| line))
    }

    fn into_matches(self) -> Vec<SearchMatch<'a>> {
        let name = self.name.into_iter().map(|excerpt| SearchMatch {
            field: MatchField::Name,
            line: None,
            excerpt,
        });
        let body = self.lines.into_iter().map(|(number, excerpt)| SearchMatch {
            field: MatchField::Body,
            line: Some(number),
            excerpt,
        });
        name.chain(body).collect()
    }
}
