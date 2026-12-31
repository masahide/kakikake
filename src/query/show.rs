use super::*;

pub enum Show<'a> {
    One(VersionId),
    Many(&'a [VersionId]),
    Lines(VersionId, std::ops::RangeInclusive<usize>),
    Compare(VersionId, Compare),
}

pub enum Compare {
    Version(VersionId),
    Current,
}

pub struct ShowItem<'a> {
    pub item: Item<'a>,
    pub text: Option<&'a str>,
    /// 行範囲を指定した場合は、最後の行の区切りを1つだけ取り除いた本文を返す。
    pub is_excerpt: bool,
    pub start_line: usize,
    pub next_line: Option<usize>,
    pub location: Option<&'a Location>,
    pub attachments: Vec<ShownAttachment<'a>>,
    pub previous_refs: Vec<VersionId>,
    pub next_refs: Vec<VersionId>,
}

pub struct ShownAttachment<'a> {
    pub name: &'a str,
    pub location: &'a Location,
}

impl Reader {
    /// 比較時は元のバージョンを先頭、比較先をその後に返す。拒否時はどちらの原文も返さない。
    pub fn show(&self, query: Show<'_>) -> Report<Vec<ShowItem<'_>>> {
        if self.locked {
            return Report::failure(QueryError::VaultLocked);
        }
        let mut result = Report {
            coverage: self.coverage(),
            ..Report::default()
        };
        let mut lines = None;
        let mut comparison = false;
        let ids = match query {
            Show::One(id) => vec![id],
            Show::Many([]) => return Report::failure(QueryError::InvalidArgument),
            Show::Many(ids) => ids.to_vec(),
            Show::Lines(id, range) => {
                if *range.start() == 0 || range.is_empty() {
                    return Report::failure(QueryError::InvalidArgument);
                }
                lines = Some(range);
                vec![id]
            }
            Show::Compare(id, Compare::Version(target)) => {
                comparison = true;
                vec![id, target]
            }
            Show::Compare(id, Compare::Current) => {
                comparison = true;
                match self.comparison_with_current(id, &mut result.coverage) {
                    Ok(ids) => ids,
                    Err(error) => {
                        result.error = Some(error);
                        return result;
                    }
                }
            }
        };
        for (index, id) in ids.into_iter().enumerate() {
            match self.read(id) {
                Err(reason) => {
                    result.coverage.issue(reason, Some(index));
                    result.error.get_or_insert(reason.error());
                }
                Ok(record) => {
                    let Some(item) = self.show_item(id, record, lines.as_ref()) else {
                        return Report::failure(QueryError::InvalidArgument);
                    };
                    result.data.push(item);
                }
            }
        }
        if result.error.is_some() {
            if comparison {
                result.data.clear();
            } else if !result.data.is_empty() {
                result.error = Some(QueryError::PartialResult);
            }
        } else {
            result.error = result.coverage.partial_error();
        }
        result
    }

    fn comparison_with_current(
        &self,
        id: VersionId,
        coverage: &mut Coverage,
    ) -> Result<Vec<VersionId>, QueryError> {
        // 名指ししたバージョンを読めないときは、そのファイルの情報も展開しない。
        let record = self.read(id).map_err(|reason| {
            coverage.issue(reason, Some(0));
            reason.error()
        })?;
        let current = self.current(record.file);
        if current.visible.is_empty() {
            let reason = current
                .skipped
                .first()
                .copied()
                .unwrap_or(Reason::RefNotFound);
            coverage.issue(reason, None);
            return Err(reason.error());
        }
        for reason in current.skipped {
            coverage.skip(reason);
        }
        let mut ids = vec![id];
        ids.extend(current.visible);
        Ok(ids)
    }

    fn show_item<'a>(
        &'a self,
        id: VersionId,
        record: &'a Record,
        lines: Option<&std::ops::RangeInclusive<usize>>,
    ) -> Option<ShowItem<'a>> {
        let (text, next_line, location) = match (&record.body, lines) {
            (Body::Text(text), Some(range)) => {
                let (slice, next) = line_range(text, *range.start(), *range.end())?;
                (Some(slice), next, None)
            }
            (Body::Text(text), None) => (Some(text.as_str()), None, None),
            (Body::Image(path) | Body::Pdf(path), None) => (None, None, Some(path)),
            (Body::Deleted, None) => (None, None, None),
            _ => return None,
        };
        let history = &self.files[&record.file];
        let previous_refs = history
            .parents(id)
            .filter(|&p| history.can_excerpt(p, id) && self.read(p).is_ok())
            .collect();
        let next_refs = history
            .children(id)
            .filter(|&c| history.can_excerpt(id, c) && self.read(c).is_ok())
            .collect();
        Some(ShowItem {
            item: record.item(id, self.current(record.file)),
            text,
            is_excerpt: lines.is_some(),
            start_line: lines.map_or(1, |r| *r.start()),
            next_line,
            location,
            attachments: self
                .visible_attachments(id, record)
                .map(|(a, _)| a)
                .collect(),
            previous_refs,
            next_refs,
        })
    }
}

// 元の改行と空行を保ち、指定範囲の末尾の改行だけを外す。
fn line_range(text: &str, start: usize, end: usize) -> Option<(&str, Option<usize>)> {
    let mut from = 0;
    let mut until = 0;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let n = index + 1;
        if n < start {
            from += line.len();
        }
        until += line.len();
        if n == end {
            break;
        }
    }
    if from == until {
        return None;
    }
    let slice = &text[from..until];
    let slice = slice
        .strip_suffix("\r\n")
        .or_else(|| slice.strip_suffix('\n'))
        .unwrap_or(slice);
    Some((slice, (until < text.len()).then(|| end + 1)))
}
