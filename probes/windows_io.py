"""Windows/NTFS experiments. The trusted root is a private temporary directory."""
import ctypes as ct
import msvcrt
import os
from contextlib import ExitStack, contextmanager
from ctypes import wintypes as w
from pathlib import Path

from model import Stop

kernel = ct.WinDLL("kernel32", use_last_error=True)
create = kernel.CreateFileW
create.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, ct.c_void_p, w.DWORD, w.DWORD, w.HANDLE]
create.restype = w.HANDLE
close = kernel.CloseHandle
close.argtypes = [w.HANDLE]
close.restype = w.BOOL
READ_WRITE = 0x80000000 | 0x40000000
OPEN_EXISTING, CREATE_NEW = 3, 1
OPEN_REPARSE_POINT, BACKUP_SEMANTICS = 0x00200000, 0x02000000
ATTR_DIRECTORY, ATTR_REPARSE_POINT = 0x10, 0x400


class Info(ct.Structure):
    _fields_ = [
        ("attrs", w.DWORD), ("created", w.FILETIME), ("accessed", w.FILETIME),
        ("modified", w.FILETIME), ("volume", w.DWORD), ("high", w.DWORD),
        ("low", w.DWORD), ("links", w.DWORD), ("index_high", w.DWORD),
        ("index_low", w.DWORD),
    ]


get_info = kernel.GetFileInformationByHandle
get_info.argtypes = [w.HANDLE, ct.POINTER(Info)]
get_info.restype = w.BOOL


def components(name):
    parts = name.replace("\\", "/").split("/")
    if any(p in ("", ".", "..") or ":" in p or os.path.isreserved(p) or "\0" in p
           for p in parts):
        raise Stop("invalid_path")
    return parts


def checked_handle(path: Path, *, directory=False, new=False, readonly=False):
    access = 0x80 if directory else (0x80000000 if readonly else READ_WRITE)
    share = 3 if directory else (1 if readonly else 0)  # deny rename of each parent
    flags = OPEN_REPARSE_POINT | (BACKUP_SEMANTICS if directory else 0)
    h = create(str(path), access, share, None, CREATE_NEW if new else OPEN_EXISTING, flags, None)
    if h == w.HANDLE(-1).value:
        code = ct.get_last_error()
        if new and code in (80, 183):
            raise Stop("already_exists")
        raise ct.WinError(code)
    try:
        info = Info()
        if not get_info(h, ct.byref(info)):
            raise ct.WinError(ct.get_last_error())
        if info.attrs & ATTR_REPARSE_POINT or bool(info.attrs & ATTR_DIRECTORY) != directory:
            raise Stop("invalid_path")
        if not directory and info.links != 1:
            raise Stop("multiple_links")
        return h, [info.volume, info.index_high, info.index_low]
    except BaseException:
        close(h)
        raise


@contextmanager
def guarded(root: Path, name: str, *, new=False, readonly=False):
    *folders, filename = components(name)
    with ExitStack() as stack:
        folder = root
        for part in ["", *folders]:
            folder = folder / part
            h, _ = checked_handle(folder, directory=True)
            stack.callback(close, h)
        h, identity = checked_handle(folder / filename, new=new, readonly=readonly)
        try:
            fd = msvcrt.open_osfhandle(h, os.O_BINARY | (os.O_RDONLY if readonly else os.O_RDWR))
        except BaseException:
            close(h)
            raise
        # The fd owns the Win32 handle until the DB transaction has committed.
        with os.fdopen(fd, "rb" if readonly else "r+b", buffering=0) as f:
            yield f, identity


def write_checked(f, before, after, checkpoint):
    """Inject interruption between two writes, even for very short input."""
    append = after.startswith(before)
    data = after[len(before):] if append else after
    f.seek(len(before) if append else 0)
    cut = len(data) // 2
    for index, chunk in enumerate((data[:cut], data[cut:])):
        if f.write(chunk) != len(chunk):
            raise OSError("short_write")
        if index == 0:
            checkpoint("partial")
    f.truncate(len(after))
    os.fsync(f.fileno())
    f.seek(0)
    if f.read() != after:
        raise Stop("verify_failed")
    checkpoint("flushed")
