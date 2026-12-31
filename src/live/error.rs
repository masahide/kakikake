use super::super::Output;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Io,
    ManagementPathTooLong,
    Invalid,
    Cursor,
    Locked,
    Withheld,
    Corrupt,
    NeedInput,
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
            Self::Io => (
                1,
                "io_error",
                "ファイルまたはデータフォルダにアクセスできません。保存先と権限を確認してください。",
            ),
            Self::ManagementPathTooLong => (
                1,
                "io_error",
                "データフォルダのパスが長すぎるため、登録を中止しました。作業ファイル、未送信の変更、元のデータフォルダ、同期キーを残して、KAKIKAKE_HOME に別の短いパスを指定してください。参加時は同じ同期キーを使います。",
            ),
            Self::IncompleteOutput => (
                1,
                "io_error",
                "救出先に出力未完了の印があります。隔離は解除せず、新しい場所へ救出し直してください。",
            ),
            Self::InDoubt => (
                1,
                "io_error",
                "書き込み結果が未確認です。再度追記せず、status で保留を確認してください。",
            ),
            Self::Busy => (
                1,
                "io_error",
                "別の処理が実行中です。少し待ってから再試行してください。",
            ),
            Self::Invalid => (
                2,
                "invalid_argument",
                "引数またはパスが正しくありません。--help で指定方法を確認してください。",
            ),
            Self::Cursor => (
                2,
                "invalid_cursor",
                "このカーソルは使えません。最初のページからやり直してください。",
            ),
            Self::NoVault => (
                2,
                "invalid_argument",
                "vault init または vault join で準備し、--vault で対象を指定してください。",
            ),
            Self::AmbiguousVault => (
                5,
                "needs_input",
                "登録が複数あります。kakikake vault list で確認し、登録フォルダに移動するか --vault で指定してください。",
            ),
            Self::IgnoreFile => (
                1,
                "io_error",
                "作業フォルダ直下の .kakikakeignore を読み取れないか、書式が正しくありません。UTF-8 の通常ファイルとルールを確認してください。",
            ),
            Self::Ignored => (
                2,
                "invalid_argument",
                "指定先は記録対象外です。標準の無視設定と .kakikakeignore を確認してください。",
            ),
            Self::InvalidRoot => (
                4,
                "access_denied",
                "登録時と同じフォルダか確認できません。ファイルの変更と同期を停止しました。",
            ),
            Self::NotFound => (
                3,
                "ref_not_found",
                "指定したバージョンがこのPCに見つかりません。",
            ),
            Self::HistoryPruned => (
                3,
                "history_pruned",
                "このバージョンの内容は履歴の整理で削除されました。バックアップを確認してください。",
            ),
            Self::NotDownloaded => (
                3,
                "not_downloaded",
                "このPCにはまだ本文がありません。status で同期範囲と受信状況を確認してください。",
            ),
            Self::Path => (3, "path_not_found", "指定のファイルが見つかりません。"),
            Self::Locked => (
                4,
                "vault_locked",
                "データフォルダの保護設定または暗号化キーを確認できません。",
            ),
            Self::Corrupt => (
                4,
                "verification_failed",
                "保存形式、キーまたは暗号文を検証できません。上書きせず停止しました。",
            ),
            Self::Withheld => (
                4,
                "content_withheld",
                "認証情報の可能性があるため、表示や送信、追記を止めました。",
            ),
            Self::QuarantineChanged => (
                5,
                "confirmation_required",
                "隔離中の作業ファイルが変更されました。scan で記録してから、救出先と対象を再確認してください。",
            ),
            Self::NeedInput => (
                5,
                "needs_input",
                "対象や保存先の指定が必要です。--help で設定手順を確認してください。",
            ),
            Self::SharedPrune => (
                5,
                "needs_input",
                "同期先の履歴の整理はすべての端末に影響します。各端末で対応バージョンを使い、--shared --preview で確認してください。",
            ),
            Self::SharedPruneChanged => (
                5,
                "confirmation_required",
                "同期先の一覧が変わり、端末や対象を確認できません。整理は行っていません。sync を実行し、同じ日数で vault prune --shared --preview をやり直してください。",
            ),
            Self::Scope => (
                5,
                "needs_input",
                "対象を確認してください。既存ファイルの取り込みには --include-existing、GitHubには --private を明示します。",
            ),
            Self::Confirm => (
                5,
                "confirmation_required",
                "--preview で変更内容を確認し、新しい確認IDを取得してください。",
            ),
            Self::Stale => (
                6,
                "stale_ref",
                "作業ファイルか現在のバージョンが変わりました。status で再確認してください。",
            ),
            Self::Conflict => (
                6,
                "conflict",
                "競合または保留中の変更があります。status で確認してください。",
            ),
            Self::Exists => (
                6,
                "already_exists",
                "同じ名前のファイルまたは設定がすでにあります。",
            ),
            Self::Reused => (
                6,
                "request_id_reused",
                "同じリクエストIDに異なる入力が指定されました。",
            ),
            Self::Offline => (
                7,
                "sync_unavailable",
                "同期先を確認できません。手元の記録を保持し、接続回復後に再試行します。",
            ),
            Self::Auth => (
                7,
                "auth_expired",
                "同期先の認証または権限を確認してから再試行してください。",
            ),
            Self::OpUnavailable => (
                7,
                "op_unavailable",
                "1Password CLI で操作できません。実行ファイル、ロック解除、指定した ID と権限を確認してください。キーファイルへの切り替えは行っていません。",
            ),
            Self::OpUncertain => (
                7,
                "op_unconfirmed",
                "1Password への保存を確認できません。作成を繰り返さず、指定した保管庫で対応する Document を確認してください。",
            ),
            Self::Quota => (
                7,
                "quota_exceeded",
                "保存先の容量または割り当てを確認してください。",
            ),
            Self::Raced => (
                7,
                "sync_unavailable",
                "同期先の一覧が変わりました。新しい一覧を取得して再試行してください。",
            ),
            Self::Paused => (
                7,
                "sync_paused",
                "同期は停止中です。範囲を確認して sync resume で再開してください。",
            ),
            Self::Limit => (
                7,
                "limit_exceeded",
                "安全に扱える大きさまたは暗号化回数の上限に達しました。",
            ),
            Self::Partial => (
                8,
                "partial_result",
                "一部の記録を確認できませんでした。status で保留を確認してください。",
            ),
            Self::NotReady => (
                5,
                "needs_input",
                "初期設定が中断されています。vault retry で同じ設定を再確認してください。",
            ),
        }
    }
    pub fn output(self, cmd: &str, as_json: bool) -> Output {
        let (code, key, msg) = self.info();
        let mut error = json!({"code":key,"message":msg});
        if self == Self::ManagementPathTooLong {
            error["reason"] = json!("management_path_too_long");
        }
        if self == Self::IgnoreFile {
            error["reason"] = json!("invalid_ignore_file");
        }
        if self == Self::Ignored {
            error["reason"] = json!("ignored_path");
        }
        if self == Self::SharedPruneChanged {
            error["reason"] = json!("shared_catalog_changed");
            error["next"] = json!(["sync", "vault prune --shared --preview"]);
        }
        let mut out = success(cmd, as_json, json!({"error":error}), String::new());
        out.code = code;
        if !as_json {
            out.stderr = format!("{msg}（{key}）\n");
        }
        out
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

pub fn success(command: &str, as_json: bool, data: Value, text: String) -> Output {
    let stdout = if as_json {
        let mut base = json!({"command":command,"schema_version":1,"items":[],"coverage":{"scope":"local_vault","last_cloud_check":null,"exclusions":[],"issues":[]}});
        if let Some(obj) = data.as_object() {
            base.as_object_mut().unwrap().extend(obj.clone());
        }
        format!("{base}\n")
    } else {
        text
    };
    Output {
        stdout,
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
