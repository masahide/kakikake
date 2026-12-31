# Windows uninstall script v0.1.0-preview.2 for the unchanged preview.1 package.
# Kakikake v0.1.0-preview.1 / Windows x64 M4. Remove only a verified installation.
& {
    # Shared checks for the two standalone release scripts.
    $ErrorActionPreference = 'Stop'
    Set-StrictMode -Version Latest
    $platformError = 'Kakikake M4 requires 64-bit PowerShell on native Windows x64.'
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or
        [IntPtr]::Size -ne 8 -or $PSVersionTable.PSVersion -lt [version]'5.1') {
        throw $platformError
    }
    # Keep this separate from the file helpers that preview.1 may have loaded.
    try {
        if (!('KakikakePreview.M4PlatformV2' -as [type])) {
            Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
namespace KakikakePreview {
    public static class M4PlatformV2 {
        [DllImport("kernel32.dll", ExactSpelling=true)]
        static extern IntPtr GetCurrentProcess();
        [DllImport("kernel32.dll", ExactSpelling=true)]
        static extern bool IsWow64Process2(IntPtr process, out ushort machine, out ushort native);

        public static bool Query(out ushort machine, out ushort native) {
            return IsWow64Process2(GetCurrentProcess(), out machine, out native);
        }
    }
}
'@
        }
        [uint16]$processMachine = 0xffff
        [uint16]$nativeMachine = 0
        $detected = [KakikakePreview.M4PlatformV2]::Query([ref]$processMachine, [ref]$nativeMachine)
    } catch {
        throw "Could not query the Windows machine type with IsWow64Process2. $platformError"
    }
    # IMAGE_FILE_MACHINE_UNKNOWN means a native process on a successful call.
    # Require IMAGE_FILE_MACHINE_AMD64 on the host, even for an x64 process.
    if (!$detected -or $processMachine -ne 0 -or $nativeMachine -ne 0x8664) {
        throw $platformError
    }
    $version = 'v0.1.0-preview.1'
    $hashes = [ordered]@{
        'README-ja.md' = '3cbd8c2fa3a31d1f5993b628257fbb092d56d009d5583afd9fca6fadd7bf82cf'
        'THIRD-PARTY-NOTICES.txt' = 'e340d09a864c433bd5b5765e33a951b761543cbb05d87934eab601bdbc8b8f89'
        'kakikake.exe' = '0c3674c154daae013e3d889bd27e95eb737bd6e478cb364628f1f7d540c1cced'
    }
    $receipt = '.kakikake-install'
    $names = @($hashes.Keys) + $receipt
    # Compare components before opening anything, including absent directories.
    # Do not let GetFullPath collapse a ".." that Kakikake itself would reject.
    function ConvertTo-LocalPath([string]$Path) {
        $path = $Path.Replace('/', '\')
        if ($path -notmatch '^(?-i:[a-zA-Z]):\\') {
            throw 'Use absolute local drive paths for installation and data storage.'
        }
        $pieces = foreach ($piece in $path.Substring(3).Split('\')) {
            if (!$piece -or $piece.Equals('.')) { continue }
            if ($piece.Equals('..') -or $piece.Length -gt 255 -or
                $piece.IndexOfAny([IO.Path]::GetInvalidFileNameChars()) -ge 0 -or
                $piece -match '[\x7f-\x9f\u202a-\u202e\u2066-\u2069]|[. ]$' -or
                $piece -match '^.{1,6}~[0-9]+(\..{0,3})?$' -or
                $piece -match '^(CON|AUX|NUL|PRN|CONIN\$|CONOUT\$|COM[0-9\u00b9\u00b2\u00b3]|LPT[0-9\u00b9\u00b2\u00b3]) *(\.|$)') {
                throw 'Invalid path. Use ordinary directory names without aliases or parent references.'
            }
            $piece
        }
        return $path.Substring(0, 3) + ($pieces -join '\')
    }

    function Assert-LocalDrive([string]$RootPath) {
        $volume = [IO.DriveInfo]::new($RootPath)
        if ($volume.DriveType -notin 'Fixed','Removable' -or $volume.DriveFormat -ne 'NTFS') {
            throw 'Kakikake M4 requires a local NTFS drive.'
        }
    }

    $default = $null -eq $env:KAKIKAKE_INSTALL_DIR
    if ($default) {
        if (!$env:LOCALAPPDATA) { throw 'LOCALAPPDATA is missing. Set KAKIKAKE_INSTALL_DIR.' }
        $dest = ConvertTo-LocalPath "$env:LOCALAPPDATA\KakikakePreview\$version"
    } else {
        $dest = ConvertTo-LocalPath $env:KAKIKAKE_INSTALL_DIR
    }
    if ($dest.Length -le 3 -or $dest.Length -gt 235) {
        throw 'Use a short, absolute local drive path for KAKIKAKE_INSTALL_DIR.'
    }
    $parts = $dest.Substring(3).Split('\')
    $storage = @(
        if ($env:LOCALAPPDATA) { ConvertTo-LocalPath "$env:LOCALAPPDATA\Kakikake" }
        if ($null -ne $env:KAKIKAKE_HOME) { ConvertTo-LocalPath $env:KAKIKAKE_HOME }
    )
    if (!$storage.Count) { throw 'Cannot determine the local data storage path.' }
    foreach ($homePath in $storage) {
        $prefix = $homePath.TrimEnd('\') + '\'
        if (($dest + '\').StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
            $prefix.StartsWith($dest + '\', [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Keep installation and Kakikake data storage in separate folders. Neither can contain the other.'
        }
    }
    $drive = $dest.Substring(0, 3)
    Assert-LocalDrive $drive

    # Pin every directory from the drive root down, without following links.
    if (!('KakikakePreview.M4Files' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;
namespace KakikakePreview {
    public static class M4Files {
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern SafeFileHandle CreateFile(string path, uint access, uint share,
            IntPtr security, uint mode, uint flags, IntPtr template);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool GetFileInformationByHandle(SafeFileHandle file, [Out] uint[] info);
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern uint GetFinalPathNameByHandle(SafeFileHandle file, StringBuilder name, uint length, uint flags);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool SetFileInformationByHandle(SafeFileHandle file, int kind, byte[] data, uint size);

        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool GetFileInformationByHandleEx(SafeFileHandle file, int kind, [Out] byte[] data, uint size);

        public static SafeFileHandle Open(string path, bool dir, bool remove) {
            return Open(path, dir, remove, false);
        }
        public static SafeFileHandle Open(string path, bool dir, bool remove, bool metadataOnly) {
            // OPEN_REPARSE_POINT, OPEN_NO_RECALL, BACKUP_SEMANTICS.
            uint access = metadataOnly ? 0x80u : (dir ? 0x81u : 0x80000000u);
            if (remove) access |= 0x10000u; // DELETE
            SafeFileHandle h = CreateFile(path, access, remove && !dir ? 0u : 1u,
                IntPtr.Zero, 3, 0x02300000u, IntPtr.Zero);
            if (h.IsInvalid) {
                int error = Marshal.GetLastWin32Error();
                h.Dispose();
                if (dir && error == 2) return null;
                throw new Win32Exception(error);
            }
            try {
                uint[] info = new uint[13];
                if (!GetFileInformationByHandle(h, info)) throw new Win32Exception();
                // Reject reparse points, devices, offline/recall files and hard links.
                if ((info[0] & 0x441440u) != 0 || ((info[0] & 16u) != 0) != dir ||
                    (!dir && info[10] != 1))
                    throw new IOException("Unsafe link or unexpected object at installation path.");
                if (remove && (info[0] & 1u) != 0) throw new IOException("Read-only object.");
                if (dir) {
                    byte[] mode = new byte[4];
                    if (!GetFileInformationByHandleEx(h, 23, mode, 4)) throw new Win32Exception();
                    if (BitConverter.ToUInt32(mode, 0) != 0)
                        throw new IOException("Use a case-insensitive NTFS directory.");
                }
                StringBuilder name = new StringBuilder(512);
                uint n = GetFinalPathNameByHandle(h, name, 512, 0);
                if (n == 0 || n >= 512 || !String.Equals(name.ToString(), @"\\?\" + path,
                    StringComparison.OrdinalIgnoreCase))
                    throw new IOException("Installation path is an alias or changed.");
                return h;
            } catch {
                h.Dispose();
                throw;
            }
        }

        // A receipt is specific to these NTFS objects, even after a copy
        // back to the original path. Named data streams count as user data.
        public static string Identity(SafeFileHandle h, bool dir) {
            uint[] info = new uint[13];
            if (!GetFileInformationByHandle(h, info)) throw new Win32Exception();
            if (!dir && info[10] != 1) throw new IOException("Unexpected hard link.");
            byte[] streams = new byte[1024];
            if (!GetFileInformationByHandleEx(h, 7, streams, (uint)streams.Length)) {
                int error = Marshal.GetLastWin32Error();
                if (!dir || error != 38) throw new Win32Exception(error);
            } else if (dir || BitConverter.ToUInt32(streams, 0) != 0 ||
                       BitConverter.ToUInt32(streams, 4) != 14 ||
                       Encoding.Unicode.GetString(streams, 24, 14) != "::$DATA") {
                throw new IOException("Unexpected NTFS stream.");
            }
            return info[7].ToString("X8") + info[11].ToString("X8") + info[12].ToString("X8") +
                   info[2].ToString("X8") + info[1].ToString("X8");
        }

        public static bool Disposition(SafeFileHandle h, bool delete) {
            return SetFileInformationByHandle(h, 4, BitConverter.GetBytes(delete ? 1 : 0), 4);
        }
    }
}
'@
    }

    function Open-Parents {
        # Only metadata on the named directories, never a listing or file data.
        # Stop at the first missing component. Never follow junctions or links.
        foreach ($homePath in $storage) {
            $path = $homePath.Substring(0, 3)
            Assert-LocalDrive $path
            $base = [KakikakePreview.M4Files]::Open($path, $true, $false, $true)
            if (!$base) { throw 'The storage drive is unavailable.' }
            $storagePins.Add($base)
            foreach ($part in $homePath.Substring(3).Split('\')) {
                if (!$part) { continue }
                $path = [IO.Path]::Combine($path, $part)
                $pin = [KakikakePreview.M4Files]::Open($path, $true, $false, $true)
                if (!$pin) { break }
                $storagePins.Add($pin)
            }
        }
        $parent = $drive
        $root = [KakikakePreview.M4Files]::Open($parent, $true, $false)
        if (!$root) { throw 'The local drive is unavailable.' }
        $pins.Add($root)
        for ($index = 0; $index -lt $parts.Length - 1; $index++) {
            $parent = [IO.Path]::Combine($parent, $parts[$index])
            $pin = [KakikakePreview.M4Files]::Open($parent, $true, $false)
            if (!$pin) { return $false }
            $pins.Add($pin)
        }
        return $true
    }

    function Assert-Members {
        $entries = [IO.Directory]::GetFileSystemEntries($dest)
        if ($entries.Length -ne $names.Count) { throw 'Unexpected folder contents.' }
        foreach ($entry in $entries) {
            if ($names -cnotcontains [IO.Path]::GetFileName($entry)) { throw 'Unexpected file name.' }
        }
    }

    function Get-ReceiptBytes($Directory) {
        $prefix = "Kakikake $version M4 windows-x64"
        $identity = $dest.ToUpperInvariant() + '|' + [KakikakePreview.M4Files]::Identity($Directory, $true)
        foreach ($name in $names) {
            $identity += '|' + [KakikakePreview.M4Files]::Identity($streams[$name].SafeFileHandle, $false)
        }
        $sha = [Security.Cryptography.SHA256]::Create()
        try {
            $digest = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($identity)))
            return ,[Text.Encoding]::ASCII.GetBytes($prefix + [char]10 + $digest.Replace('-', '') + [char]10)
        } finally {
            $sha.Dispose()
        }
    }

    function Assert-Digest([IO.Stream]$Stream, [string]$Expected, [string]$Name) {
        $sha = [Security.Cryptography.SHA256]::Create()
        try {
            $Stream.Position = 0
            $actual = [BitConverter]::ToString($sha.ComputeHash($Stream)).Replace('-', '')
            if ($actual -ne $Expected) { throw "SHA-256 mismatch for $Name. Keep existing files." }
        } finally {
            $sha.Dispose()
        }
    }

    function Open-Installation($Directory, [bool]$Remove) {
        Assert-Members
        foreach ($name in $names) {
            $path = [IO.Path]::Combine($dest, $name)
            $handle = [KakikakePreview.M4Files]::Open($path, $false, $Remove)
            try {
                $streams[$name] = [IO.FileStream]::new($handle, [IO.FileAccess]::Read)
            } catch {
                $handle.Dispose()
                throw
            }
        }
        $expected = Get-ReceiptBytes $Directory
        $mark = $streams[$receipt]
        $actual = [byte[]]::new($expected.Length)
        if ($mark.Length -ne $expected.Length -or
            $mark.Read($actual, 0, $actual.Length) -ne $actual.Length -or
            [BitConverter]::ToString($actual) -cne [BitConverter]::ToString($expected)) {
            throw 'Installation receipt mismatch.'
        }
        foreach ($name in $hashes.Keys) {
            if ($streams[$name].Length -gt 16MB) { throw 'Unexpected file size.' }
            Assert-Digest $streams[$name] $hashes[$name] $name
        }
        Assert-Members
    }

    $pins = [Collections.Generic.List[IDisposable]]::new()
    $storagePins = [Collections.Generic.List[IDisposable]]::new()
    $streams = [ordered]@{}
    # End of shared checks.

    # Report only the known release names. Additional entries may be private.
    function Get-Remainder {
        if ($directory -and !$directory.IsClosed) {
            try {
                $entries = [IO.Directory]::GetFileSystemEntries($dest)
                $known = @(foreach ($entry in $entries) {
                    $leaf = [IO.Path]::GetFileName($entry)
                    if ($names -ccontains $leaf) { $leaf }
                })
                $message = "The folder remains with $($entries.Length) item(s)."
                if ($known.Count) { $message += " Recognized names include $($known -join ', ')." }
                return $message
            } catch { }
        }
        return 'The remaining contents could not be checked.'
    }

    $directory = $null
    $started = $false
    try {
        if (Open-Parents) { $directory = [KakikakePreview.M4Files]::Open($dest, $true, $true) }
        if (!$directory) {
            "Kakikake $version (M4) is not installed at $dest. Nothing removed."
            return
        }
        Open-Installation $directory $true
        $started = $true

        # Keep all handles open. Check the executable first, including image
        # mappings. If any mark fails, withdraw earlier marks before closing.
        $marked = [Collections.Generic.List[IO.FileStream]]::new()
        $complete = $false
        try {
            foreach ($name in 'kakikake.exe', 'README-ja.md', 'THIRD-PARTY-NOTICES.txt', $receipt) {
                $stream = $streams[$name]
                if (![KakikakePreview.M4Files]::Disposition($stream.SafeFileHandle, $true)) {
                    throw 'A file is in use or cannot be removed.'
                }
                $marked.Add($stream)
            }
            # A late extra entry can still be detected before handles close.
            Assert-Members
            $complete = $true
        } finally {
            if (!$complete) {
                foreach ($stream in $marked) {
                    $null = [KakikakePreview.M4Files]::Disposition($stream.SafeFileHandle, $false)
                }
            }
        }
        foreach ($stream in $streams.Values) { $stream.Dispose() }
        if (![KakikakePreview.M4Files]::Disposition($directory, $true)) {
            throw 'The installation folder is busy or not empty.'
        }
        $directory.Dispose()
        $remaining = [KakikakePreview.M4Files]::Open($dest, $true, $false)
        if ($remaining) {
            $remaining.Dispose()
            throw 'The destination still exists.'
        }
    } catch {
        $reason = $_.Exception.GetBaseException().Message
        foreach ($stream in $streams.Values) { $stream.Dispose() }
        $left = Get-Remainder
        if (!$started) {
            throw "No removal started at $dest. $reason $left Close Kakikake and check the original files. Keep any changes."
        }
        throw "Removal incomplete at $dest. $reason $left Close Kakikake, check the folder and keep other files."
    } finally {
        foreach ($stream in $streams.Values) { $stream.Dispose() }
        if ($directory) { $directory.Dispose() }
        foreach ($pin in $pins) { $pin.Dispose() }
        foreach ($pin in $storagePins) { $pin.Dispose() }
    }
    "Removed Kakikake $version (M4) from $dest"
    'The parent folder, notes, history, keys, processes and settings are unchanged.'
}
