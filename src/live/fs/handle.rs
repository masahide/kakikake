//! Windows の照会はすべて呼び出し元が所有するハンドルを借りて行う。
use super::denied;
use std::{
    ffi::OsString,
    fs::File,
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::Storage::FileSystem::*;

// ドキュメントと同じディレクトリに排他作成した空ファイルを、同じハンドルで改名する。
// 置換は許さない。親のハンドルは呼び出し元がこの間もすべて保持している。
pub(super) fn rename_new(file: &File, leaf: &str) -> io::Result<()> {
    use std::mem::{align_of, offset_of, size_of};
    use windows_sys::{
        Wdk::Storage::FileSystem::{
            FILE_RENAME_INFORMATION, FileRenameInformation, NtSetInformationFile,
        },
        Win32::{Foundation::RtlNtStatusToDosError, System::IO::IO_STATUS_BLOCK},
    };
    const { assert!(align_of::<FILE_RENAME_INFORMATION>() <= align_of::<usize>()) }
    super::component(leaf)?;
    let name = leaf.encode_utf16().collect::<Vec<_>>();
    let offset = offset_of!(FILE_RENAME_INFORMATION, FileName);
    let bytes = name.len() * size_of::<u16>();
    let len = (offset + bytes + size_of::<u16>()).max(size_of::<FILE_RENAME_INFORMATION>());
    // 全体をゼロで初期化。ReplaceIfExists=false、RootDirectory=NULL とファイル名のみを
    // 渡すため、親をパスから開き直すことなく、同じディレクトリの中でだけ改名する。
    let mut storage = vec![0usize; len.div_ceil(size_of::<usize>())];
    let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
    let mut iosb = IO_STATUS_BLOCK::default();
    // SAFETY: storage は構造体のアラインメントと可変長末尾を含むサイズを満たす。
    // コピー先と入力は重ならない。file は同期I/O用ハンドルで、呼び出し中は両バッファも生存する。
    let status = unsafe {
        (*info).FileNameLength = bytes as u32;
        let dest = info.cast::<u8>().add(offset).cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), dest, name.len());
        NtSetInformationFile(
            file.as_raw_handle(),
            &mut iosb,
            info.cast(),
            len as u32,
            FileRenameInformation,
        )
    };
    if status < 0 {
        // SAFETY: OS が返した NTSTATUS を標準のエラーコードに変換する。
        let code = unsafe { RtlNtStatusToDosError(status) };
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    Ok(())
}

// CREATE_NEW で排他作成した空の作業用ファイルまたは専用の未完了表示だけを解放する。
pub(super) fn discard_new(file: &File) -> io::Result<()> {
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    // SAFETY: 呼び出し元が CREATE_NEW と排他で作成したハンドルを保持している。
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const disposition).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// 新規出力は作成時から DELETE_ON_CLOSE にする。読み戻しを終えた
// 同じハンドルで閉じる際の削除を取り消す。失敗時は自動削除のままにする。
pub fn keep_output(file: &File) -> io::Result<()> {
    let disposition = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_ON_CLOSE | FILE_DISPOSITION_FLAG_DO_NOT_DELETE,
    };
    // SAFETY: 呼び出し中は同期ハンドルと入力の構造体を保持している。
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfoEx,
            (&raw const disposition).cast(),
            size_of_val(&disposition) as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn local_drive(path: &Path) -> io::Result<()> {
    let drive: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: drive は末尾に \ と NUL のあるドライブ名。
    match unsafe { GetDriveTypeW(drive.as_ptr()) } {
        2 | 3 => Ok(()), // DRIVE_REMOVABLE / DRIVE_FIXED
        _ => Err(io::ErrorKind::Unsupported.into()),
    }
}

pub(super) fn require_ntfs(file: &File) -> io::Result<()> {
    let mut name = [0u16; 32];
    // SAFETY: 最後の2引数に書き込み可能な UTF-16 バッファと要素数を渡す。
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if !name[..5].iter().copied().eq("NTFS\0".encode_utf16()) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(())
}

/// 大小文字を区別するディレクトリでは同じ扱いになる2名を新規作成し得る。
pub(super) fn check_case_mode(file: &File) -> io::Result<()> {
    let mut info = FILE_CASE_SENSITIVE_INFO::default();
    // SAFETY: 情報クラスと出力構造体・バイト数は一致する。
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileCaseSensitiveInfo,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.Flags != 0 {
        return Err(denied());
    }
    Ok(())
}

/// 短い別名や大小文字違いを検出するため、開いた実体から通常の DOS パスを得る。
pub(super) fn path(file: &File) -> io::Result<PathBuf> {
    let mut name = vec![0u16; 512];
    loop {
        // SAFETY: name の長さをそのまま書き込み可能な要素数として渡す。
        let n = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                name.as_mut_ptr(),
                name.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        } as usize;
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        if n < name.len() {
            let name = OsString::from_wide(&name[..n]);
            let dos = name
                .to_str()
                .and_then(|s| s.strip_prefix(r"\\?\"))
                .ok_or_else(denied)?;
            if dos.as_bytes().get(1..3) != Some(br":\") {
                return Err(denied());
            }
            return Ok(PathBuf::from(dos));
        }
        if n <= name.len() || n > 32768 {
            return Err(denied());
        }
        name.resize(n, 0);
    }
}

pub(super) const UNSAFE_ATTRIBUTES: u32 = FILE_ATTRIBUTE_REPARSE_POINT
    | FILE_ATTRIBUTE_DEVICE
    | FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
    | FILE_ATTRIBUTE_RECALL_ON_OPEN;

pub(super) fn info(file: &File, directory: bool) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file が所有するハンドルは呼び出し中有効。
    if unsafe { GetFileType(file.as_raw_handle()) } != FILE_TYPE_DISK {
        return Err(denied());
    }
    // SAFETY: info は API に対応する書き込み可能な構造体。
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let attrs = info.dwFileAttributes;
    if attrs & UNSAFE_ATTRIBUTES != 0
        || (attrs & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
    {
        return Err(denied());
    }
    Ok(info)
}

/// 番号の再利用に備えて作成時刻も含める。これだけで保存操作の由来は判定しない。
pub(super) fn identity(file: &File, info: &BY_HANDLE_FILE_INFORMATION) -> io::Result<String> {
    let mut id = FILE_ID_INFO::default();
    // SAFETY: FileIdInfo に対応する出力構造体を指定し、ハンドルは file が保持する。
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut id).cast(),
            size_of_val(&id) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let number = u128::from_le_bytes(id.FileId.Identifier);
    let created = super::pair(
        info.ftCreationTime.dwHighDateTime,
        info.ftCreationTime.dwLowDateTime,
    );
    if number == 0 || created == 0 {
        return Err(super::changed());
    }
    Ok(format!(
        "{:016x}:{number:032x}:{created:016x}",
        id.VolumeSerialNumber
    ))
}
