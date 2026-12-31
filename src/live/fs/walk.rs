//! 自動記録で読み取るときは、親の書き込み共有を許したまま、開いた親から
//! 末尾の1要素だけをたどる。列挙のために原本を個別に開くと置換を妨げる。
//! https://learn.microsoft.com/windows-hardware/drivers/ddi/ntifs/nf-ntifs-ntqueryinformationbyname
use super::{component, denied, handle, invalid};
use std::{
    fs::File,
    io,
    mem::offset_of,
    os::windows::io::{AsRawHandle, FromRawHandle},
    ptr::{null, null_mut},
};
use windows_sys::{
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            FILE_NON_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_NO_RECALL, FILE_OPEN_REPARSE_POINT,
            FILE_OPEN_REQUIRING_OPLOCK, FILE_STAT_INFORMATION, FILE_SYNCHRONOUS_IO_NONALERT,
            FileStatInformation, NtCreateFile, NtQueryInformationByName,
        },
    },
    Win32::{
        Foundation::{
            ERROR_NO_MORE_FILES, OBJ_CASE_INSENSITIVE, OBJ_DONT_REPARSE, RtlNtStatusToDosError,
            UNICODE_STRING,
        },
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ID_BOTH_DIR_INFO, FILE_LIST_DIRECTORY,
            FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_SHARE_READ, FILE_SHARE_WRITE,
            FileIdBothDirectoryInfo, GetFileInformationByHandleEx, SYNCHRONIZE,
        },
        System::IO::IO_STATUS_BLOCK,
    },
};

fn relative_to<T>(
    parent: &File,
    name: &str,
    operation: impl FnOnce(&OBJECT_ATTRIBUTES) -> io::Result<T>,
) -> io::Result<T> {
    component(name)?;
    let mut name: Vec<u16> = name.encode_utf16().collect();
    let length = u16::try_from(name.len() * 2).map_err(|_| invalid())?;
    let leaf = UNICODE_STRING {
        Length: length,
        MaximumLength: length,
        Buffer: name.as_mut_ptr(),
    };
    operation(&OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: &leaf,
        Attributes: OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
        ..Default::default()
    })
}

fn check(status: i32) -> io::Result<()> {
    if status == 0 {
        return Ok(());
    }
    // SAFETY: OS が返した NTSTATUS を変換。
    let code = unsafe { RtlNtStatusToDosError(status) };
    Err(io::Error::from_raw_os_error(code as i32))
}

fn open(parent: &File, name: &str, directory: bool) -> io::Result<File> {
    let (access, share, flags) = if directory {
        (
            FILE_LIST_DIRECTORY,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            // FILE_DIRECTORY_FILE と FILE_OPEN_NO_RECALL は併用できない。
            // 再取得の抑止を維持し、開いた直後にハンドルで種類を確かめる。
            FILE_SYNCHRONOUS_IO_NONALERT,
        )
    } else {
        (
            FILE_READ_DATA,
            FILE_SHARE_READ,
            FILE_NON_DIRECTORY_FILE | FILE_OPEN_REQUIRING_OPLOCK,
        )
    };
    relative_to(parent, name, |object| {
        let mut raw = null_mut();
        let mut iosb = IO_STATUS_BLOCK::default();
        // SAFETY: 検査済みの末尾1要素だけを開く。親・名前・出力先は呼び出し中有効。
        check(unsafe {
            NtCreateFile(
                &mut raw,
                access | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
                object,
                &mut iosb,
                null(),
                0,
                share,
                FILE_OPEN,
                flags | FILE_OPEN_REPARSE_POINT | FILE_OPEN_NO_RECALL,
                null(),
                0,
            )
        })?;
        // SAFETY: 成功した NtCreateFile が返したハンドルの所有権を受け取る。
        Ok(unsafe { File::from_raw_handle(raw) })
    })
}

pub(super) fn child(parent: &File, name: &str) -> io::Result<File> {
    let dir = open(parent, name, true)?;
    handle::info(&dir, true)?;
    handle::check_case_mode(&dir)?;
    Ok(dir)
}

/// 戻った直後、ファイルに他の操作を行う前に必ず oplock を要求すること。
pub(super) fn for_oplock(parent: &File, name: &str) -> io::Result<File> {
    open(parent, name, false)
}

pub(super) struct Entry {
    pub name: String,
    pub directory: bool,
    pub file_id: i64,
}

impl Entry {
    pub fn inspect(&self, parent: &File) -> io::Result<()> {
        relative_to(parent, &self.name, |object| {
            let mut info = FILE_STAT_INFORMATION::default();
            let mut iosb = IO_STATUS_BLOCK::default();
            // SAFETY: 1要素の相対名と FileStatInformation に対応する出力領域を渡す。
            check(unsafe {
                NtQueryInformationByName(
                    object,
                    &mut iosb,
                    (&raw mut info).cast(),
                    size_of_val(&info) as u32,
                    FileStatInformation,
                )
            })?;
            if info.FileId != self.file_id
                || info.FileAttributes & (handle::UNSAFE_ATTRIBUTES | FILE_ATTRIBUTE_DIRECTORY) != 0
                || info.NumberOfLinks != 1
            {
                return Err(denied());
            }
            Ok(())
        })
    }
}

fn field<const N: usize>(page: &[u8], offset: usize) -> io::Result<[u8; N]> {
    page.get(offset..offset + N)
        .and_then(|v| v.try_into().ok())
        .ok_or_else(invalid)
}

fn entry(data: &[u8]) -> io::Result<Entry> {
    type Info = FILE_ID_BOTH_DIR_INFO;
    let attrs = u32::from_le_bytes(field(data, offset_of!(Info, FileAttributes))?);
    if attrs & handle::UNSAFE_ATTRIBUTES != 0 {
        return Err(denied());
    }
    let bytes = u32::from_le_bytes(field(data, offset_of!(Info, FileNameLength))?) as usize;
    if bytes == 0 || !bytes.is_multiple_of(2) {
        return Err(invalid());
    }
    let words = data
        .get(offset_of!(Info, FileName)..)
        .and_then(|v| v.get(..bytes))
        .ok_or_else(invalid)?
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes);
    let name = char::decode_utf16(words)
        .collect::<Result<String, _>>()
        .map_err(|_| invalid())?;
    Ok(Entry {
        name,
        directory: attrs & FILE_ATTRIBUTE_DIRECTORY != 0,
        file_id: i64::from_le_bytes(field(data, offset_of!(Info, FileId))?),
    })
}

fn entries(mut page: &[u8], result: &mut Vec<io::Result<Entry>>) -> io::Result<()> {
    loop {
        let next = u32::from_le_bytes(field(page, 0)?) as usize;
        let len = if next == 0 {
            page.len()
        } else if next.is_multiple_of(8) && next >= size_of::<FILE_ID_BOTH_DIR_INFO>() {
            next
        } else {
            return Err(invalid());
        };
        let item = entry(page.get(..len).ok_or_else(invalid)?);
        if !matches!(&item, Ok(e) if e.name == "." || e.name == "..") {
            result.push(item);
        }
        if next == 0 {
            return Ok(());
        }
        page = &page[next..];
    }
}

pub(super) fn names(parent: &File) -> io::Result<std::vec::IntoIter<io::Result<Entry>>> {
    #[repr(align(8))]
    struct Page([u8; 32 * 1024]);
    let mut page = Box::new(Page([0; 32 * 1024]));
    let mut result = Vec::new();
    loop {
        // SAFETY: 有効な同期ハンドルを使い、8バイト境界の書き込み可能な領域に
        // 次のまとまりを取得する。長さとオフセットは上で領域内か検査する。
        let ok = unsafe {
            GetFileInformationByHandleEx(
                parent.as_raw_handle(),
                FileIdBothDirectoryInfo,
                page.0.as_mut_ptr().cast(),
                page.0.len() as u32,
            )
        };
        if ok == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
                return Ok(result.into_iter());
            }
            return Err(error);
        }
        entries(&page.0, &mut result)?;
    }
}
