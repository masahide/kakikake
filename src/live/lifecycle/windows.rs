//! Windows locks a running image. Detach it by verified handle, then let the
//! system PowerShell remove that unique file after exit. Never pass the install
//! path to the helper, even when the user immediately reinstalls the same build.
use super::*;
use std::os::windows::{ffi::OsStringExt, process::CommandExt};
use std::process::{Command, Stdio};
use windows_sys::Win32::System::{
    SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW,
};

const CLEANUP: &str = r#"
$ErrorActionPreference = 'Stop'
try {
    $parent = [Diagnostics.Process]::GetProcessById([int]$env:KK_PARENT_ID)
    if (-not $parent.WaitForExit(60000)) { exit 1 }
} catch [ArgumentException] {}
$file = $env:KK_PENDING_FILE
for ($i = 0; $i -lt 50; $i++) {
    try {
        if ([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReparsePoint) { exit 1 }
        $stream = [IO.File]::OpenRead($file)
        try {
            $hash = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($stream)).Replace('-', '')
            if ($hash -ne $env:KK_PENDING_HASH) { exit 1 }
        } finally { $stream.Dispose() }
        [IO.File]::Delete($file)
        exit 0
    } catch [IO.IOException] { [Threading.Thread]::Sleep(100) }
}
exit 1
"#;

pub(super) fn defer_remove(file: &fs::File, path: &Path, hash: &str) -> Result<PathBuf> {
    let mut buf = [0u16; 32768];
    // SAFETY: the writable buffer length is in UTF-16 code units.
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return Err(Error::Io);
    }
    let system = PathBuf::from(std::ffi::OsString::from_wide(&buf[..len]));
    let leaf = format!(".kakikake-remove-{}.tmp", super::super::model::id()?);
    let pending = path.with_file_name(&leaf);
    // Start the helper first. If it cannot be started the install stays intact.
    let mut child = Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            CLEANUP,
        ])
        .current_dir(&system)
        .env("KK_PARENT_ID", std::process::id().to_string())
        .env("KK_PENDING_FILE", &pending)
        .env("KK_PENDING_HASH", hash)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Err(e) = super::super::fs::rename_executable(file, &leaf) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.into());
    }
    Ok(pending)
}
