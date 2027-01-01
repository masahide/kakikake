use super::super::Output;
use crate::cli::i18n::errors as msg;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Io,
    ManagementPathTooLong,
    ForegroundWatch,
    ConfirmUninstall,
    Invalid,
    InvalidLanguage,
    Cursor,
    Locked,
    Withheld,
    Corrupt,
    NeedInput,
    JoinCommandRemote,
    SharedPrune,
    SharedPruneChanged,
    Confirm,
    QuarantineChanged,
    InDoubt,
    IncompleteOutput,
    NotFound,
    HistoryPruned,
    NotDownloaded,
    Path,
    Stale,
    Conflict,
    Exists,
    GitHubRepositoryNotEmpty,
    GitHubMissing,
    GitHubCliMissing,
    GitHubLogin,
    GitHubStatus,
    GitHubUnavailable,
    GitHubPrivate,
    GitHubSyncExists,
    GitHubNoSync,
    GitHubChanged,
    Reused,
    Busy,
    Offline,
    Paused,
    Quota,
    Auth,
    OpUnavailable,
    OpUncertain,
    Raced,
    Scope,
    Limit,
    Partial,
    InvalidRoot,
    NotReady,
    NoVault,
    AmbiguousVault,
    IgnoreFile,
    Ignored,
}
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn info(self) -> (u8, &'static str, &'static str) {
        match self {
            Self::Io => (1, "io_error", msg::io()),
            Self::ManagementPathTooLong => (1, "io_error", msg::management_path_too_long()),
            Self::IncompleteOutput => (1, "io_error", msg::incomplete_output()),
            Self::InDoubt => (1, "io_error", msg::write_in_doubt()),
            Self::Busy => (1, "io_error", msg::busy()),
            Self::ForegroundWatch => (6, "conflict", msg::foreground_watch()),
            Self::ConfirmUninstall => (5, "confirmation_required", msg::confirm_uninstall()),
            Self::InvalidLanguage => (2, "invalid_argument", msg::invalid_language()),
            Self::Invalid => (2, "invalid_argument", msg::invalid_argument()),
            Self::Cursor => (2, "invalid_cursor", msg::invalid_cursor()),
            Self::NoVault => (2, "invalid_argument", msg::no_vault()),
            Self::AmbiguousVault => (5, "needs_input", msg::ambiguous_vault()),
            Self::IgnoreFile => (1, "io_error", msg::ignore_file()),
            Self::Ignored => (2, "invalid_argument", msg::ignored()),
            Self::InvalidRoot => (4, "access_denied", msg::invalid_root()),
            Self::NotFound => (3, "ref_not_found", msg::version_not_found()),
            Self::HistoryPruned => (3, "history_pruned", msg::history_pruned()),
            Self::NotDownloaded => (3, "not_downloaded", msg::not_downloaded()),
            Self::Path => (3, "path_not_found", msg::path_not_found()),
            Self::Locked => (4, "vault_locked", msg::locked()),
            Self::Corrupt => (4, "verification_failed", msg::corrupt()),
            Self::Withheld => (4, "content_withheld", msg::withheld()),
            Self::QuarantineChanged => (5, "confirmation_required", msg::quarantine_changed()),
            Self::NeedInput => (5, "needs_input", msg::needs_input()),
            Self::JoinCommandRemote => (5, "needs_input", msg::join_command_remote()),
            Self::SharedPrune => (5, "needs_input", msg::shared_prune()),
            Self::SharedPruneChanged => (5, "confirmation_required", msg::shared_prune_changed()),
            Self::Scope => (5, "needs_input", msg::scope()),
            Self::Confirm => (5, "confirmation_required", msg::confirmation_required()),
            Self::Stale => (6, "stale_ref", msg::stale()),
            Self::Conflict => (6, "conflict", msg::conflict()),
            Self::Exists => (6, "already_exists", msg::exists()),
            Self::GitHubMissing => (3, "ref_not_found", msg::github_missing()),
            Self::GitHubCliMissing => (7, "gh_unavailable", msg::github_cli_missing()),
            Self::GitHubLogin => (7, "auth_expired", msg::github_login()),
            Self::GitHubStatus => (7, "sync_unavailable", msg::github_status()),
            Self::GitHubUnavailable => (7, "sync_unavailable", msg::github_unavailable()),
            Self::GitHubPrivate => (5, "needs_input", msg::github_private()),
            Self::GitHubSyncExists => (6, "already_exists", msg::github_sync_exists()),
            Self::GitHubNoSync => (3, "ref_not_found", msg::github_no_sync()),
            Self::GitHubChanged => (6, "stale_ref", msg::github_changed()),
            Self::GitHubRepositoryNotEmpty => (
                5,
                "confirmation_required",
                msg::github_repository_not_empty(),
            ),
            Self::Reused => (6, "request_id_reused", msg::request_id_reused()),
            Self::Offline => (7, "sync_unavailable", msg::offline()),
            Self::Auth => (7, "auth_expired", msg::auth()),
            Self::OpUnavailable => (7, "op_unavailable", msg::op_unavailable()),
            Self::OpUncertain => (7, "op_unconfirmed", msg::op_unconfirmed()),
            Self::Quota => (7, "quota_exceeded", msg::quota()),
            Self::Raced => (7, "sync_unavailable", msg::raced()),
            Self::Paused => (7, "sync_paused", msg::paused()),
            Self::Limit => (7, "limit_exceeded", msg::limit()),
            Self::Partial => (8, "partial_result", msg::partial()),
            Self::NotReady => (5, "needs_input", msg::not_ready()),
        }
    }
    pub fn output(self, cmd: &str, as_json: bool) -> Output {
        self.output_with(cmd, as_json, Value::Null, String::new(), |_| {})
    }

    pub(super) fn output_with(
        self,
        cmd: &str,
        as_json: bool,
        data: Value,
        text: String,
        amend: impl FnOnce(&mut Value),
    ) -> Output {
        let (code, key, message) = self.info();
        let mut error = json!({"code":key,"message":message});
        if self == Self::ManagementPathTooLong {
            error["reason"] = json!("management_path_too_long");
        }
        if self == Self::IgnoreFile {
            error["reason"] = json!("invalid_ignore_file");
        }
        if self == Self::Ignored {
            error["reason"] = json!("ignored_path");
        }
        if let Some(reason) = match self {
            Self::GitHubMissing => Some("github_repository_missing"),
            Self::GitHubCliMissing => Some("github_cli_missing"),
            Self::GitHubLogin => Some("github_host_login_required"),
            Self::GitHubStatus => Some("github_auth_status_unavailable"),
            Self::GitHubUnavailable => Some("github_repository_unavailable"),
            Self::GitHubPrivate => Some("github_private_required"),
            Self::GitHubSyncExists => Some("github_sync_exists"),
            Self::GitHubNoSync => Some("github_sync_missing"),
            Self::GitHubChanged => Some("github_repository_changed"),
            Self::GitHubRepositoryNotEmpty => Some("github_repository_not_empty"),
            _ => None,
        } {
            error["reason"] = json!(reason);
        }
        if self == Self::SharedPruneChanged {
            error["reason"] = json!("shared_catalog_changed");
            error["next"] = json!(["sync", "vault prune --shared --preview"]);
        }
        Output {
            stdout: stdout(cmd, as_json, data, text, |reply| {
                reply["error"] = error;
                amend(reply);
            }),
            stderr: if as_json {
                String::new()
            } else {
                msg::diagnostic(message, key)
            },
            code,
        }
    }
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::AlreadyExists => Self::Exists,
            std::io::ErrorKind::InvalidInput => Self::Invalid,
            _ => Self::Io,
        }
    }
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Io
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::Corrupt
    }
}
impl From<super::crypto::CryptoError> for Error {
    fn from(e: super::crypto::CryptoError) -> Self {
        use super::crypto::CryptoError;
        match e {
            CryptoError::Invalid => Self::Corrupt,
            CryptoError::Io => Self::Io,
            CryptoError::Locked => Self::Locked,
        }
    }
}

fn stdout(
    command: &str,
    as_json: bool,
    data: Value,
    text: String,
    amend: impl FnOnce(&mut Value),
) -> String {
    if !as_json {
        return text;
    }
    let mut base = json!({"command":command,"schema_version":1,"items":[],"coverage":{"scope":"local_vault","last_cloud_check":null,"exclusions":[],"issues":[]}});
    if let Value::Object(fields) = data {
        base.as_object_mut().unwrap().extend(fields);
    }
    amend(&mut base);
    format!("{base}\n")
}

pub fn success(command: &str, as_json: bool, data: Value, text: String) -> Output {
    Output {
        stdout: stdout(command, as_json, data, text, |_| {}),
        stderr: String::new(),
        code: 0,
    }
}
pub fn safe(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                '�'
            } else {
                c
            }
        })
        .collect()
}
