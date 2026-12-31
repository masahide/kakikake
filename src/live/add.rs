use super::{
    super::Output,
    Error, Result,
    error::{safe, success},
    fs,
    ledger::Vault,
    model::*,
    scan,
};
use crate::cli::i18n::{common, setup as msg};
use serde_json::json;
use std::{fmt::Write as _, io::ErrorKind};

#[derive(clap::Args)]
pub struct Add {
    #[arg(long, conflicts_with = "new")]
    pub to: Option<String>,
    #[arg(long)]
    pub new: Option<String>,
    #[arg(conflicts_with = "stdin", required_unless_present = "stdin")]
    pub text: Option<String>,
    #[arg(long)]
    pub stdin: bool,
    #[arg(long, conflicts_with = "confirm")]
    pub preview: bool,
    #[arg(long)]
    pub confirm: Option<String>,
    #[arg(long)]
    pub request_id: Option<String>,
}

pub fn valid_request(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 128
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && scan::detect_text(v).is_none()
}
fn append(before: &[u8], input: &str) -> Vec<u8> {
    let eol = if before.windows(2).any(|w| w == b"\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut after = before.to_vec();
    if !before.is_empty()
        && before != b"\xef\xbb\xbf"
        && !before.ends_with(b"\n")
        && !before.ends_with(b"\r")
    {
        after.extend_from_slice(eol.as_bytes());
    }
    let normalized = input.replace("\r\n", "\n");
    if eol == "\n" {
        after.extend_from_slice(normalized.as_bytes());
    } else {
        after.extend_from_slice(normalized.replace('\n', eol).as_bytes());
    }
    after
}

impl Vault {
    // 暗号化した確認票には入力そのものを含めない。確定時に現在の条件から同じ要約を計算する。
    pub fn preview(&self, action: &str, binding: &str) -> Result<String> {
        let cipher = self.local.seal(
            &[
                "preview-v1",
                &self.state.vault,
                &self.state.epoch,
                action,
                binding,
            ],
            &now().to_be_bytes(),
        )?;
        let mut token = String::from("p1-");
        for b in cipher {
            write!(token, "{b:02x}").unwrap();
        }
        Ok(token)
    }
    pub fn confirm(&self, action: &str, binding: &str, token: &str) -> Result<()> {
        let s = token
            .strip_prefix("p1-")
            .filter(|s| is_hex(s) && s.len().is_multiple_of(2) && s.len() <= 512)
            .ok_or(Error::Confirm)?;
        let data = (0..s.len())
            .step_by(2)
            .map(|p| u8::from_str_radix(&s[p..p + 2], 16).map_err(|_| Error::Confirm))
            .collect::<Result<Vec<u8>>>()?;
        let then = self
            .local
            .open(
                &[
                    "preview-v1",
                    &self.state.vault,
                    &self.state.epoch,
                    action,
                    binding,
                ],
                &data,
            )
            .map_err(|_| Error::Confirm)?;
        let start = i64::from_be_bytes(then.try_into().map_err(|_| Error::Confirm)?);
        if !(0..=300_000).contains(&now().saturating_sub(start)) {
            return Err(Error::Confirm);
        }
        Ok(())
    }
    pub fn add(&mut self, args: Add, input: Option<&str>, json: bool) -> Result<Output> {
        let text = if args.stdin {
            input
        } else {
            args.text.as_deref()
        }
        .ok_or(Error::Invalid)?;
        if text.trim().is_empty() || text.len() > fs::MAX_BYTES || text.contains('\0') {
            return Err(Error::Invalid);
        }
        if scan::detect_text(text).is_some() {
            return Err(Error::Withheld);
        }
        let request = match args.request_id.as_deref() {
            Some(r) if valid_request(r) => r.to_owned(),
            Some(_) => return Err(Error::Invalid),
            None => id()?,
        };
        let fingerprint = digest(&serde_json::to_vec(&(
            &args.new,
            &args.to,
            if args.new.is_none() && args.to.is_none() {
                self.state.settings.default_path.as_ref()
            } else {
                None
            },
            text,
            &args.confirm,
        ))?);
        if !args.preview
            && let Some(w) = self.state.writes.get(&request)
        {
            if self.state.sync.retired.contains(&w.h.file)
                || self
                    .state
                    .entry(&w.h.id)
                    .is_some_and(|v| !self.state.visible(v))
            {
                return Err(Error::Withheld);
            }
            if w.fingerprint != fingerprint {
                return Err(Error::Reused);
            }
            match w.step {
                Step::Done => return self.receipt(&request, true, json),
                Step::Blocked | Step::Writing => return Err(Error::InDoubt),
                Step::Cancelled => return Err(Error::Stale),
                Step::Prepared => {
                    self.perform(&request)?;
                    return self.receipt(&request, true, json);
                }
            }
        }
        let (path, to) = if let Some(p) = args.new {
            (fs::relative(&p)?, None)
        } else if let Some(key) = args.to {
            let h = self.visible_header(&key)?;
            (h.path.clone(), Some(key))
        } else {
            let path = self
                .state
                .settings
                .default_path
                .clone()
                .ok_or(Error::NeedInput)?;
            let key = if let Some((file, _)) = self.state.binding_by_path(&path) {
                Some(self.representative(&self.head_set(file)?)?)
            } else {
                None
            };
            (path, key)
        };
        scan::check_text(&path, text.as_bytes())?;
        self.state.ignore.require_tracked(&path)?;
        let (file, heads, before, base) = if let Some(key) = to.as_ref() {
            let h = self.visible_header(key)?;
            let file = h.file.clone();
            let heads = self.head_set(&file)?;
            if self.state.waiting(&file)
                || h.change == Change::Deleted
                || self.representative(&heads)? != *key
            {
                return Err(Error::Stale);
            }
            if self.state.pending(&file) {
                return Err(Error::InDoubt);
            }
            if self.state.candidates.contains_key(&file)
                || self.state.missing.contains(&file)
                || self.state.holds.contains_key(&file)
            {
                return Err(Error::Conflict);
            }
            let b = self.state.bindings.get(&file).ok_or(Error::Stale)?;
            let before = self.check_binding(b)?;
            if b.path != path || before != self.bytes(h)? {
                return Err(Error::Stale);
            }
            scan::check_text(&path, &before)?;
            (file, heads, before, Some(b.clone()))
        } else {
            if self.state.binding_by_path(&path).is_some()
                || self
                    .state
                    .sync
                    .awaiting
                    .values()
                    .any(|h| same_path(&h.path, &path))
                || self.state.versions.iter().any(|e| {
                    same_path(&e.h.path, &path) && self.state.heads(&e.h.file).contains(&e.h.id)
                })
            {
                return Err(Error::Exists);
            }
            match fs::read(&self.root, &path) {
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Ok(_) => return Err(Error::Exists),
                Err(e) => return Err(e.into()),
            }
            (id()?, vec![], Vec::new(), None)
        };
        let data = append(&before, text);
        scan::check_text(&path, &data)?;
        let hash = digest(&data);
        let mut private = !self.state.in_scope(&path);
        if base.is_some()
            && let Some(previous) = self.state.protections(&file).remove(&hash)
        {
            if previous.detection.is_some() {
                return Err(Error::Withheld);
            }
            private |= previous.private;
        }
        let binding = digest(&serde_json::to_vec(&(
            &path,
            &to,
            &heads,
            &base,
            &self.state.settings,
            &self.state.devices,
            digest(&before),
            &hash,
            private,
            digest(text.as_bytes()),
        ))?);
        if args.preview {
            let token = self.preview("add", &binding)?;
            let targets = self
                .state
                .devices
                .iter()
                .filter(|(id, _)| **id != self.state.device)
                .map(|(_, s)| s)
                .collect::<Vec<_>>();
            let mut holds = vec![];
            if self.state.settings.paused {
                holds.push("paused");
            }
            if self.state.settings.remote.is_none() {
                holds.push("local_only");
            }
            if private {
                holds.push("excluded");
            }
            let diff = text
                .lines()
                .map(|s| format!("+{s}"))
                .collect::<Vec<_>>()
                .join("\n");
            let summary = diff.lines().map(safe).collect::<Vec<_>>().join("\n");
            let message = msg::add_preview(safe(&path), summary, &token);
            return Ok(success(
                "add",
                json,
                json!({"base_ref":to,"path":path,"confirmation_id":token,
                "diff":diff,"sync_targets":targets,"holds":holds,"expires_in_seconds":300}),
                message,
            ));
        }
        if let Some(token) = &args.confirm {
            self.confirm("add", &binding, token)?;
        }
        let h = Header {
            id: id()?,
            file,
            path,
            author: self.state.device.clone(),
            at: now(),
            size: data.len(),
            digest: hash,
            parents: direct(&heads),
            change: if base.is_some() {
                Change::Appended
            } else {
                Change::Created
            },
        };
        let w = Write {
            private,
            generation: self.state.settings.generation,
            observed_identity: None,
            h,
            request: request.clone(),
            fingerprint,
            step: Step::Prepared,
            identity: None,
            before: base,
            expected_heads: heads,
            incoming: false,
            observed: None,
        };
        self.prepare(w, Some(&data))?;
        self.perform(&request)?;
        self.receipt(&request, false, json)
    }
    fn receipt(&self, request: &str, replayed: bool, json: bool) -> Result<Output> {
        let w = self.state.writes.get(request).ok_or(Error::Corrupt)?;
        let h = self.visible_header(&w.h.id)?;
        let e = self.state.entry(&h.id).ok_or(Error::Corrupt)?;
        let (state, note) = if e.sent.is_some() {
            ("sent", common::sent())
        } else if self.state.settings.remote.is_none() {
            ("local_only", common::local_only())
        } else if e.private || !self.state.in_scope(&h.path) {
            ("excluded", msg::excluded())
        } else {
            ("pending", common::pending())
        };
        let message = msg::receipt(
            safe(&h.path),
            &h.id,
            if replayed {
                msg::already_saved()
            } else {
                msg::saved()
            },
            note,
            request,
        );
        Ok(success(
            "add",
            json,
            json!({"ref":h.id,"recorded_at":stamp(h.at),"device":self.state.device_name(),
            "path":h.path,"cloud":{"state":state,"at":e.sent.map(stamp)},"request_id":request,"replayed":replayed}),
            message,
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn newlines_and_bom() {
        assert_eq!(append(b"", "a"), b"a");
        assert_eq!(append(b"a", "b"), b"a\nb");
        assert_eq!(append(b"\xef\xbb\xbf", "a"), b"\xef\xbb\xbfa");
        assert_eq!(append(b"a\r\nb", "c\nd\r\n"), b"a\r\nb\r\nc\r\nd\r\n");
        assert_eq!(append(b"a\n", "b\r\n"), b"a\nb\n");
    }
}
