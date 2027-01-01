//! Vault 内の相対名と、親を固定したファイル操作。
use std::io;

pub const MAX_BYTES: usize = 16 * 1024 * 1024;
pub const SAVE_QUIET_TIME: std::time::Duration = std::time::Duration::from_millis(70);

// Windows の実体IDはボリューム番号・ファイル番号・作成日時の順。
// 作成日時だけが変化した場合にも、保留中のファイルを新規の原本と扱わない。
pub fn file_number(identity: &str) -> &str {
    identity
        .rsplit_once(':')
        .map_or(identity, |(number, _)| number)
}

#[derive(Default, PartialEq, Eq)]
pub struct Listing {
    pub paths: Vec<String>,
    /// 列挙した階層では無視した一時名も番号だけ残し、旧ファイルの別名を見逃さない。
    /// 無視したディレクトリには入らない。番号だけでは同じ文書と判断しない。
    pub numbers: std::collections::BTreeMap<String, String>,
    /// 列挙できなかった領域がある。見当たらないファイルの消失を確定しない。
    pub incomplete: bool,
}

pub struct Snapshot {
    pub identity: String,
    pub parent_id: String,
    pub bytes: Vec<u8>,
}

fn internal(name: &str) -> bool {
    matches!(name.to_uppercase().as_str(), ".GIT" | ".KAKIKAKE")
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

fn component(name: &str) -> io::Result<()> {
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name.encode_utf16().count() > 255
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || internal(name)
    {
        return Err(invalid());
    }
    // DOS デバイス名は拡張子を付けても、拡張子の前に空白を入れても予約名。
    let stem = name
        .split('.')
        .next()
        .unwrap()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    if matches!(
        stem.as_str(),
        "NUL" | "PRN" | "AUX" | "CON" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || port.is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
    {
        return Err(invalid());
    }
    Ok(())
}

/// Windows で解釈が変わる名前を拒否する。正規化は区切り文字の統一だけ。
pub fn relative(path: &str) -> io::Result<String> {
    if path.encode_utf16().count() >= 32767 {
        return Err(invalid());
    }
    let path = path.replace('\\', "/");
    for name in path.split('/') {
        component(name)?;
    }
    Ok(path)
}

#[cfg(windows)]
#[path = "fs/windows.rs"]
mod platform;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "fs/unix.rs"]
mod platform;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
#[path = "fs/unsupported.rs"]
mod platform;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub use platform::observe;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use platform::observe_for_scan;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub use platform::read as observe;
#[cfg(windows)]
pub use platform::{executable_id, keep_output, rename_executable};
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn observe_for_scan(
    root: &std::path::Path,
    rel: &str,
    _changed_to_empty: impl FnOnce(&str) -> bool,
) -> io::Result<Snapshot> {
    observe(root, rel)
}
pub use platform::{
    Guard, IncompleteNotice, PendingOutput, PinnedDir, available_bytes, create, list_filtered,
    open, pin_read, publish_directory, read, root, root_identity,
};

/// 置換・隔離解除の安全確認では、対象外の場所に元の実体がある場合も検出する。
pub fn list(root: &std::path::Path) -> io::Result<Listing> {
    list_filtered(root, |_, _| false)
}

#[cfg(test)]
#[path = "fs/tests.rs"]
mod tests;
