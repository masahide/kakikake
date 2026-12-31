//! A new process can reconstruct a page from a prefix of the append-only ledger.
//! Bind query and Vault to the authentication tag, never persist search terms.
use super::{Error, Ledger, Result, model};
use jiff::{fmt::temporal::DateTimePrinter, tz::TimeZone};
use kakikake::query::{Issue, QueryError, Reason, Report};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use zeroize::Zeroizing;

const PREFIX: &str = "p1-";
// Keep the length independent of the number of withheld entries or pages.
const PAYLOAD: usize = 384;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    pub count: usize,
    tail: Option<String>,
    pub now: i64,
    pub pages: usize,
    visibility: String,
    pub waiting: bool,
    pub paused: bool,
    pub unverified: bool,
    pub checked: Option<i64>,
    pending: bool,
    incomplete: bool,
}

impl Snapshot {
    pub fn new(state: &model::State) -> Self {
        Self {
            count: state.versions.len(),
            tail: state.versions.last().map(|e| e.h.id.clone()),
            now: model::now(),
            pages: 0,
            visibility: String::new(),
            waiting: !state.sync.awaiting.is_empty(),
            paused: state.settings.paused,
            unverified: state.sync.failed.is_some(),
            checked: state.sync.last_check,
            pending: state.candidates.keys().any(|file| !state.suppressed(file)),
            incomplete: state.incomplete,
        }
    }

    pub fn coverage<T>(&self, report: &mut Report<T>) {
        if !matches!(report.error, None | Some(QueryError::PartialResult)) {
            return;
        }
        // Unclassified replacements are not accepted versions. Do not invent
        // parent links or include their paths, IDs or number in the response.
        if self.pending {
            report.coverage.exclusions.insert(Reason::ScanPending);
        }
        if self.incomplete {
            let issue = Issue {
                code: Reason::Unreadable,
                request_index: None,
            };
            if !report.coverage.issues.contains(&issue) {
                report.coverage.issues.push(issue);
            }
            report.error = Some(QueryError::PartialResult);
        }
    }

    fn valid(&self, state: &model::State) -> bool {
        self.pages > 0
            && self.pages < self.count
            && state
                .versions
                .get(..self.count)
                .and_then(|entries| entries.last())
                .map(|e| &e.h.id)
                == self.tail.as_ref()
            && self.tail.is_some()
    }
}

pub(super) struct Page {
    pub snapshot: Snapshot,
    binding: String,
}

impl Page {
    pub fn start(
        v: &Ledger<'_>,
        zone: &TimeZone,
        command: &str,
        filters: &impl Serialize,
        token: Option<&str>,
    ) -> Result<Self> {
        let zone = DateTimePrinter::new()
            .time_zone_to_string(zone)
            .unwrap_or_else(|_| format!("{zone:?}"));
        let query = Zeroizing::new(serde_json::to_vec(&(command, filters, zone))?);
        let binding = model::digest(&query);
        let snapshot = match token {
            None => Snapshot::new(v.state),
            Some(token) => {
                let cipher = decode(token)?;
                let data = Zeroizing::new(
                    v.local
                        .open(&context(v, &binding), &cipher)
                        .map_err(|_| Error::Cursor)?,
                );
                let snapshot: Snapshot =
                    serde_json::from_slice(&data).map_err(|_| Error::Cursor)?;
                if !snapshot.valid(v.state) {
                    return Err(Error::Cursor);
                }
                snapshot
            }
        };
        Ok(Self { snapshot, binding })
    }

    pub fn verify(&self, visibility: &str) -> Result<()> {
        if self.snapshot.pages != 0 && self.snapshot.visibility != visibility {
            return Err(Error::Cursor);
        }
        Ok(())
    }

    pub fn next(
        mut self,
        v: &Ledger<'_>,
        visibility: String,
        more: bool,
    ) -> Result<Option<String>> {
        if !more {
            return Ok(None);
        }
        self.snapshot.pages += 1;
        self.snapshot.visibility = visibility;
        let mut data = Zeroizing::new(serde_json::to_vec(&self.snapshot)?);
        if data.len() > PAYLOAD {
            return Err(Error::Limit);
        }
        data.resize(PAYLOAD, b' ');
        let cipher = v.local.seal(&context(v, &self.binding), &data)?;
        let mut token = String::from(PREFIX);
        for byte in cipher {
            write!(token, "{byte:02x}").unwrap();
        }
        Ok(Some(token))
    }
}

fn context<'a>(v: &'a Ledger<'_>, binding: &'a str) -> [&'a str; 4] {
    ["read-page-v1", &v.state.vault, &v.state.epoch, binding]
}

fn decode(token: &str) -> Result<Vec<u8>> {
    let hex = token.strip_prefix(PREFIX).ok_or(Error::Cursor)?;
    if hex.len() > 2 * (PAYLOAD + 64) || !hex.len().is_multiple_of(2) || !model::is_hex(hex) {
        return Err(Error::Cursor);
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| Error::Cursor))
        .collect()
}
