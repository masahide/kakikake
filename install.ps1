# Windows install script v0.1.0-preview.2 for the unchanged preview.1 package.
# Kakikake v0.1.0-preview.1 / Windows x64 M4. No startup, profile or PATH changes.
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

    $archiveHash = 'c3714eab7c2e1705422d321dab496d3dbec0b1580e2d799f906ecb4a9c734ca7'
    function Get-ReleaseBytes {
        Add-Type -AssemblyName System.Net.Http
        $handler = [Net.Http.HttpClientHandler]::new()
        $handler.AllowAutoRedirect = $false
        $handler.UseCookies = $false
        $handler.UseDefaultCredentials = $false
        $client = [Net.Http.HttpClient]::new($handler)
        try {
            $client.Timeout = [TimeSpan]::FromSeconds(90)
            $client.MaxResponseContentBufferSize = 6MB
            $client.DefaultRequestHeaders.UserAgent.ParseAdd('KakikakePreview/0.1')
            $uri = [uri]'https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.1/kakikake-v0.1.0-preview.1-windows-x64.zip'
            for ($i = 0; $i -lt 6; $i++) {
                $response = $client.GetAsync($uri).GetAwaiter().GetResult()
                try {
                    if ([int]$response.StatusCode -eq 200) {
                        return ,$response.Content.ReadAsByteArrayAsync().GetAwaiter().GetResult()
                    }
                    $location = $response.Headers.Location
                    if ([int]$response.StatusCode -notin 301,302,303,307,308 -or !$location) { break }
                    $uri = [uri]::new($uri, $location)
                    if ($uri.Scheme -ne 'https' -or $uri.UserInfo) { break }
                } finally {
                    $response.Dispose()
                }
            }
        } catch {
            throw 'Kakikake M4 download failed. Check the release and HTTPS connection.'
        } finally {
            $client.Dispose()
        }
        throw 'The Kakikake M4 release was unavailable or redirected unsafely.'
    }

    function Get-Payload {
        Add-Type -AssemblyName System.IO.Compression
        $memory = [IO.MemoryStream]::new((Get-ReleaseBytes), $false)
        try {
            Assert-Digest $memory $archiveHash 'M4 ZIP'
            $memory.Position = 0
            $zip = [IO.Compression.ZipArchive]::new($memory, [IO.Compression.ZipArchiveMode]::Read)
            try {
                if ($zip.Entries.Count -ne $hashes.Count) { throw 'Unexpected ZIP entries.' }
                $result = @{}
                foreach ($name in $hashes.Keys) {
                    $entry = $zip.GetEntry($name)
                    if (!$entry -or $entry.Length -gt 16MB) { throw "Unexpected ZIP entry for $name." }
                    $buffer = [IO.MemoryStream]::new()
                    $data = $entry.Open()
                    try {
                        $data.CopyTo($buffer)
                        Assert-Digest $buffer $hashes[$name] $name
                        $result[$name] = $buffer.ToArray()
                    } finally {
                        $data.Dispose()
                        $buffer.Dispose()
                    }
                }
                return $result
            } finally {
                $zip.Dispose()
            }
        } finally {
            $memory.Dispose()
        }
    }

    if (!('KakikakePreview.M4Create' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;
namespace KakikakePreview {
    public static class M4Create {
        [StructLayout(LayoutKind.Sequential)]
        struct UnicodeName {
            public ushort Length, MaximumLength;
            public IntPtr Buffer;
        }
        [StructLayout(LayoutKind.Sequential)]
        struct Attributes {
            public int Length;
            public IntPtr RootDirectory, ObjectName;
            public uint Flags;
            public IntPtr SecurityDescriptor, SecurityQualityOfService;
        }
        [DllImport("ntdll.dll")]
        static extern int NtCreateFile(out SafeFileHandle file, uint access, ref Attributes name,
            [Out] IntPtr[] status, IntPtr size, uint attributes, uint share, uint disposition,
            uint options, IntPtr ea, uint eaSize);
        [DllImport("ntdll.dll")]
        static extern int NtSetInformationFile(SafeFileHandle file, [Out] IntPtr[] status,
            byte[] buffer, uint length, uint kind);
        [DllImport("ntdll.dll")]
        static extern int RtlNtStatusToDosError(int status);

        // FILE_CREATE relative to a pinned directory. Keep the new object
        // open, including the destination directory itself, until commit.
        public static SafeFileHandle NewChild(SafeFileHandle parent, string leaf, bool dir) {
            UnicodeName name = new UnicodeName();
            Attributes a = new Attributes();
            try {
                name.Length = checked((ushort)(leaf.Length * 2));
                name.MaximumLength = checked((ushort)(name.Length + 2));
                name.Buffer = Marshal.StringToHGlobalUni(leaf);
                a.Length = Marshal.SizeOf(a);
                a.RootDirectory = parent.DangerousGetHandle();
                a.Flags = 64; // OBJ_CASE_INSENSITIVE
                a.ObjectName = Marshal.AllocHGlobal(Marshal.SizeOf(name));
                Marshal.StructureToPtr(name, a.ObjectName, false);
                SafeFileHandle h;
                int result = NtCreateFile(out h, dir ? 0x110081u : 0xc0110000u, ref a,
                    new IntPtr[2], IntPtr.Zero, 0x80, dir ? 1u : 0u, 2,
                    dir ? 0x200021u : 0x200060u, IntPtr.Zero, 0);
                if (result != 0) throw new Win32Exception(RtlNtStatusToDosError(result));
                return h;
            } finally {
                GC.KeepAlive(parent);
                Marshal.FreeHGlobal(a.ObjectName);
                Marshal.FreeHGlobal(name.Buffer);
            }
        }
        public static void Publish(SafeFileHandle file, string leaf) {
            // x64 FILE_RENAME_INFORMATION, same directory, no replacement.
            byte[] bytes = Encoding.Unicode.GetBytes(leaf);
            byte[] info = new byte[22 + bytes.Length];
            Buffer.BlockCopy(BitConverter.GetBytes(bytes.Length), 0, info, 16, 4);
            Buffer.BlockCopy(bytes, 0, info, 20, bytes.Length);
            int result = NtSetInformationFile(file, new IntPtr[2], info, (uint)info.Length, 10);
            if (result != 0) throw new Win32Exception(RtlNtStatusToDosError(result));
        }
    }
}
'@
    }

    $created = $null
    $preview = $null
    $published = $false
    try {
        $ready = Open-Parents
        if ($ready) {
            $existing = [KakikakePreview.M4Files]::Open($dest, $true, $false)
            if ($existing) {
                $pins.Add($existing)
                try {
                    Open-Installation $existing $false
                } catch {
                    throw "Cannot verify $dest. Nothing was overwritten. Close Kakikake, check the files or select a new KAKIKAKE_INSTALL_DIR. $($_.Exception.GetBaseException().Message)"
                }
                "Kakikake $version (M4) already verified in $dest"
                'Open README-ja.md for the isolated PowerShell 7 trial. No recording, watcher or sync was started.'
                return
            }
        } elseif (!$default -or $pins.Count -ne $parts.Length - 1) {
            throw 'The installation parent must exist.'
        }

        $payload = Get-Payload
        if (!$ready) {
            $preview = [KakikakePreview.M4Create]::NewChild($pins[-1], $parts[-2], $true)
            $pins.Add($preview)
        }
        $created = [KakikakePreview.M4Create]::NewChild($pins[-1], $parts[-1], $true)
        foreach ($name in $names) {
            $temporary = '.kk-' + [guid]::NewGuid().ToString('N') + '.tmp'
            $handle = [KakikakePreview.M4Create]::NewChild($created, $temporary, $false)
            try {
                $streams[$name] = [IO.FileStream]::new($handle, [IO.FileAccess]::ReadWrite)
            } catch {
                $null = [KakikakePreview.M4Files]::Disposition($handle, $true)
                $handle.Dispose()
                throw
            }
        }
        foreach ($name in $names) {
            if ($name -eq $receipt) {
                $bytes = Get-ReceiptBytes $created
            } else {
                $bytes = $payload[$name]
            }
            $stream = $streams[$name]
            $stream.Write($bytes, 0, $bytes.Length)
            $stream.Flush($true)
            if ($name -eq $receipt) {
                $stream.Position = 0
                $test = [byte[]]::new($bytes.Length)
                if ($stream.Read($test, 0, $test.Length) -ne $bytes.Length -or
                    [BitConverter]::ToString($test) -cne [BitConverter]::ToString($bytes)) {
                    throw 'Cannot verify installation receipt.'
                }
            } else {
                Assert-Digest $stream $hashes[$name] $name
            }
        }
        # Only publish the executable when all four private files are verified.
        foreach ($name in 'README-ja.md', 'THIRD-PARTY-NOTICES.txt', $receipt, 'kakikake.exe') {
            [KakikakePreview.M4Create]::Publish($streams[$name].SafeFileHandle, $name)
        }
        Assert-Members
        $published = $true
    } finally {
        foreach ($stream in $streams.Values) {
            if ($created -and !$published) {
                $null = [KakikakePreview.M4Files]::Disposition($stream.SafeFileHandle, $true)
            }
            $stream.Dispose()
        }
        if ($created) {
            if (!$published -and ![KakikakePreview.M4Files]::Disposition($created, $true)) {
                Write-Warning "Check the unfinished installation at $dest"
            }
            $created.Dispose()
        }
        if ($preview -and !$published) { $null = [KakikakePreview.M4Files]::Disposition($preview, $true) }
        foreach ($pin in $pins) { $pin.Dispose() }
        foreach ($pin in $storagePins) { $pin.Dispose() }
    }
    "Kakikake $version (M4) installed in $dest"
    'Open README-ja.md for the isolated PowerShell 7 trial. No recording, watcher or sync was started.'
}
