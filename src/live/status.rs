//! 状態の確認だけを行う。履歴データベースのバージョン、作業ファイル、公開、他端末の受信を区別する。
use super::super::Output;
use super::error::{safe, success};
use super::ledger::Vault;
use super::model::{Detection, Entry, State, stamp, valid_device, valid_id};
use super::{Error, Result, fs, scan};
use crate::cli::i18n::{common, errors, status as msg};
use serde_json::{Value, json};
use std::fmt::Write;

mod overview;
mod path;
mod review;

// 削除の応答を交換する仕組みはまだない。配布停止後も全端末の消去を未確認とする。
pub(super) fn erasure(s: &State) -> Value {
    erasure_details(s, false)
}

pub(super) fn erasure_details(s: &State, planned_stop: bool) -> Value {
    use super::storage::Remote;
    let mut reasons = vec![];
    if !s.sync.stopping.is_subset(&s.sync.retired) {
        reasons.push("stop_unconfirmed");
    }
    if !s.quarantines().is_empty() {
        reasons.push("quarantine_pending");
    }
    if planned_stop || !s.sync.retired.is_empty() || !s.sync.stopping.is_empty() {
        reasons.extend([
            "working_files_retained",
            "ledger_retained",
            "device_erasure_unverified",
        ]);
        match &s.settings.remote {
            Some(Remote::Git(_)) => {
                reasons.extend(["git_history_retained", "git_cache_unverified"])
            }
            Some(Remote::Gcs { .. }) => reasons.extend([
                "gcs_objects_unverified",
                "gcs_generations_unverified",
                "gcs_retention_unverified",
            ]),
            None => {}
        }
    }
    json!({
        "erased":false, "reasons":reasons, "device_acks":null,
        "known_devices":s.devices.len(),
        "outside_scope":["independent_copies","physical_media"]
    })
}
#[cfg(test)]
mod tests;

pub(super) fn run(
    v: &Vault,
    reference: Option<&str>,
    path: Option<&str>,
    json: bool,
) -> Result<Output> {
    let report = match (reference, path) {
        (None, None) => overview::summary(v)?,
        (Some(id), None) if valid_id(id) => version(&v.state, id)?,
        (None, Some(path)) => path::check(v, &fs::relative(path)?)?,
        _ => return Err(Error::Invalid),
    };
    Ok(report.finish(&v.state, json))
}

struct Report {
    data: Value,
    text: String,
    failure: Option<(u8, &'static str, &'static str)>,
}

impl Report {
    fn new(data: Value) -> Self {
        Self {
            data,
            text: String::new(),
            failure: None,
        }
    }

    fn finish(mut self, state: &State, json: bool) -> Output {
        let mut issues = vec![];
        if state.sync.failed.is_some() {
            issues.push(json!({"code":"sync_unverified"}));
        }
        if state.incomplete {
            issues.push(json!({"code":"unreadable"}));
        }
        let checked = state.sync.last_check.map(stamp);
        self.data["coverage"] = json!({
            "scope":"local_vault", "last_cloud_check":checked, "exclusions":[], "issues":issues
        });
        writeln!(self.text, "{}", msg::checked(when(&checked))).unwrap();
        if let Some((_, key, message)) = self.failure {
            self.data["error"] = json!({"code":key, "message":message});
        }
        let mut out = success("status", json, self.data, self.text);
        if let Some((code, key, message)) = self.failure {
            out.code = code;
            if !json {
                out.stderr = errors::diagnostic(message, key);
            }
        }
        out
    }
}

fn when(time: &Option<String>) -> &str {
    time.as_deref().unwrap_or(common::unconfirmed())
}

// Only the purge overview may show these file IDs. Do not disclose their
// paths, version IDs, earlier transfer receipts, authors or scan notices.
fn suppressed(s: &State, file: &str) -> bool {
    s.suppressed(file)
}

fn device(state: &State, id: &str) -> String {
    state
        .devices
        .get(id)
        .filter(|name| valid_device(name))
        .map_or_else(|| common::hidden_device().into(), |s| safe(s))
}

fn visible_path(state: &State, e: &Entry) -> Option<String> {
    (state.visible(e) && scan::detect_text(&e.h.path).is_none()).then(|| safe(&e.h.path))
}

// 保留通知に保存済みの自由文、パスや検出値を含めない。
fn notice(d: &Detection) -> (Value, String) {
    let (kind, label) = match d.category.as_str() {
        "vault_key" => ("vault_key", msg::possible_key()),
        "credential" | "bearer" | "token" | "url" | "private_key" | "binary_marker" => {
            ("credential", msg::possible_credentials())
        }
        "encoding" => ("encoding", msg::encoding()),
        "format" => ("format", msg::unsupported_format()),
        "test" => ("test", msg::test_rule()),
        _ => ("other", msg::detected()),
    };
    let line = (d.line > 0).then_some(d.line);
    let location = line.map(msg::line).unwrap_or_default();
    (
        json!({"state":"held", "kind":kind, "line":line}),
        format!("{label}{location}"),
    )
}

fn cloud(state: &State, e: &Entry) -> &'static str {
    if e.detection.is_some() {
        "held"
    } else if e.sent.is_some() {
        // 後で同期対象から外しても、確認済みの公開実績は残る。
        "sent"
    } else if state.sync.reserved(&e.h.id) || e.received.is_some() {
        "unconfirmed"
    } else if state.settings.remote.is_none() {
        "local_only"
    } else if e.private || !state.in_scope(&e.h.path) {
        "excluded"
    } else {
        "pending"
    }
}

fn version(state: &State, id: &str) -> Result<Report> {
    if state.sync.pruned.contains(id)
        && state
            .entry(id)
            .map(|e| &e.h)
            .or_else(|| state.sync.awaiting.get(id))
            .is_some_and(|h| !suppressed(state, &h.file))
    {
        let mut report = Report::new(
            json!({"ref":id,"path":null,"local":{"state":"history_pruned"},
            "cloud":{"state":"unconfirmed","at":null},"peers":[],"attachments":[]}),
        );
        report.text.push_str(msg::pruned());
        return Ok(report);
    }
    if let Some(e) = state.entry(id).filter(|e| !suppressed(state, &e.h.file)) {
        let mut report = delivery(state, e, e.detection.as_ref());
        report.text.insert_str(0, &msg::recorded_version(id));
        return Ok(report);
    }
    if let Some(h) = state
        .sync
        .awaiting
        .get(id)
        .filter(|h| !suppressed(state, &h.file))
    {
        let reason = if !state.in_scope(&h.path) {
            "scope_excluded"
        } else if state.blocked_downloads().contains(id) {
            "excluded_parent"
        } else {
            "pending_download"
        };
        // ヘッダしか取得していないバージョンには、保存時刻や他端末の配布状況を補わない。
        let mut report = Report::new(json!({
            "path":null, "ref":id, "local":{"device":null,"state":"not_downloaded","reason":reason,"at":null},
            "cloud":{"state":"unconfirmed","at":null}, "peers":[], "attachments":[]
        }));
        writeln!(
            report.text,
            "{}",
            msg::version(id, overview::explain(reason))
        )
        .unwrap();
        return Ok(report);
    }
    Err(Error::NotFound)
}

fn delivery(state: &State, e: &Entry, detected: Option<&Detection>) -> Report {
    let id = &e.h.id;
    let at = e
        .received
        .or_else(|| (e.h.author == state.device).then_some(e.h.at))
        .map(stamp);
    if let Some(detection) = detected {
        let (scan, label) = notice(detection);
        let mut report = Report::new(json!({
            "path":null, "ref":id, "scan":scan,
            "local":{"device":null,"state":"saved","at":at},
            "cloud":{"state":"held","at":null}, "peers":[], "attachments":[]
        }));
        writeln!(report.text, "{}", msg::held(id, label)).unwrap();
        return report;
    }
    let local = device(state, &state.device);
    let path = visible_path(state, e);
    let status = cloud(state, e);
    let sent = e.sent.map(stamp);
    let mut text = String::new();
    if let Some(path) = &path {
        writeln!(text, "{path}").unwrap();
    }
    let saved = if e.received.is_some() {
        msg::received()
    } else {
        msg::recorded()
    };
    writeln!(text, "{}", msg::local(&local, saved, when(&at))).unwrap();
    let label = match status {
        "sent" => common::sent(),
        "pending" => common::pending(),
        "local_only" => common::local_only(),
        "excluded" => msg::excluded(),
        _ => msg::unconfirmed_upload(),
    };
    write!(text, "{}", msg::remote(id, label)).unwrap();
    if let Some(t) = &sent {
        write!(text, "  {t}").unwrap();
    }
    text.push('\n');
    let mut peers = Vec::new();
    for peer in state.devices.keys().filter(|p| *p != &state.device) {
        let name = device(state, peer);
        let at = state
            .sync
            .receipts
            .get(id)
            .and_then(|r| r.get(peer))
            .copied()
            .map(stamp);
        let receipt = if let Some(t) = &at {
            writeln!(text, "{}", msg::receipt(&name, t)).unwrap();
            "received"
        } else {
            writeln!(text, "{}", msg::no_receipt(&name)).unwrap();
            "unconfirmed"
        };
        peers
            .push(json!({"device":name,"scope":"unknown","scope_at":null,"state":receipt,"at":at}));
    }
    if peers.is_empty() && state.settings.remote.is_some() {
        text.push_str(msg::no_peers());
    }
    let mut report = Report::new(json!({
        "path":path, "ref":id, "local":{"device":local,"state":"saved","at":at},
        "cloud":{"state":status,"at":sent}, "peers":peers, "attachments":[]
    }));
    report.text = text;
    report
}
