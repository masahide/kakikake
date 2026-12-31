# Install Kakikake on Windows x64.
& {
    # Shared checks for the two standalone release scripts.
    $ErrorActionPreference = 'Stop'
    Set-StrictMode -Version Latest
    $platformError = 'Kakikake requires 64-bit PowerShell on native Windows x64.'
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or
        [IntPtr]::Size -ne 8 -or $PSVersionTable.PSVersion -lt [version]'5.1') {
        throw $platformError
    }
    try {
        if (!('KakikakePreview.NativePlatform' -as [type])) {
            Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
namespace KakikakePreview {
    public static class NativePlatform {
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
        $detected = [KakikakePreview.NativePlatform]::Query([ref]$processMachine, [ref]$nativeMachine)
    } catch {
        throw "Could not query the Windows machine type with IsWow64Process2. $platformError"
    }
    # IMAGE_FILE_MACHINE_UNKNOWN means a native process on a successful call.
    # Require IMAGE_FILE_MACHINE_AMD64 on the host, even for an x64 process.
    if (!$detected -or $processMachine -ne 0 -or $nativeMachine -ne 0x8664) {
        throw $platformError
    }
    $version = 'v0.1.0-preview.1'
    # The unfilled preview template predates the English guide.
    $englishGuideHash = ''
    $hashes = [ordered]@{
        'README-ja.md' = '3cbd8c2fa3a31d1f5993b628257fbb092d56d009d5583afd9fca6fadd7bf82cf'
        'THIRD-PARTY-NOTICES.txt' = 'e340d09a864c433bd5b5765e33a951b761543cbb05d87934eab601bdbc8b8f89'
        'kakikake.exe' = '0c3674c154daae013e3d889bd27e95eb737bd6e478cb364628f1f7d540c1cced'
    }
    if ($englishGuideHash) { $hashes['README.md'] = $englishGuideHash }
    $packages = @{ $version = $hashes }
    $previous = @'
# Previous release hashes
'@
    foreach ($row in $previous.Split([char]10)) {
        if ($row.StartsWith('#')) { continue }
        $fields = $row.Trim().Split(' ')
        if ($fields[0] -eq $version) { continue }
        $files = [ordered]@{
            'README-ja.md' = $fields[3]
            'THIRD-PARTY-NOTICES.txt' = $fields[2]
            'kakikake.exe' = $fields[1]
        }
        if ($fields[4] -ne '-') { $files['README.md'] = $fields[4] }
        $packages[$fields[0]] = $files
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
            throw 'Kakikake requires a local NTFS drive.'
        }
    }

    $default = $null -eq $env:KAKIKAKE_INSTALL_DIR
    if ($default) {
        if (!$env:LOCALAPPDATA) { throw 'LOCALAPPDATA is missing. Set KAKIKAKE_INSTALL_DIR.' }
        $dest = ConvertTo-LocalPath "$env:LOCALAPPDATA\KakikakePreview\$version"
    } else {
        $dest = ConvertTo-LocalPath $env:KAKIKAKE_INSTALL_DIR
    }
    if ($env:LOCALAPPDATA) {
        $previewRoot = ConvertTo-LocalPath "$env:LOCALAPPDATA\KakikakePreview"
        $bin = [IO.Path]::Combine($previewRoot, 'bin')
        if (!$default -and ($dest -ieq "$previewRoot\$version" -or $dest -ieq $previewRoot -or
            ($dest + '\').StartsWith($bin + '\', [StringComparison]::OrdinalIgnoreCase))) {
            throw 'Unset KAKIKAKE_INSTALL_DIR for the default installation and PATH.'
        }
        if ($default -and ($bin.Contains(';') -or $bin.Contains('%'))) { throw 'Unsupported PATH characters.' }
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
        if ($default -and (($bin + '\').StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
            $prefix.StartsWith($bin + '\', [StringComparison]::OrdinalIgnoreCase))) {
            throw 'Keep the command directory separate from Kakikake data storage.'
        }
        if (($dest + '\').StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
            $prefix.StartsWith($dest + '\', [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Keep installation and Kakikake data storage in separate folders. Neither can contain the other.'
        }
    }
    $drive = $dest.Substring(0, 3)
    Assert-LocalDrive $drive

    # Pin every directory from the drive root down, without following links.
    if (!('KakikakePreview.FilesV2' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;
namespace KakikakePreview {
    public static class FilesV2 {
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
            return Open(path, dir, remove, false, false);
        }
        public static SafeFileHandle Open(string path, bool dir, bool remove, bool metadataOnly) {
            return Open(path, dir, remove, metadataOnly, false);
        }
        public static SafeFileHandle Open(string path, bool dir, bool remove, bool metadataOnly, bool writing) {
            // OPEN_REPARSE_POINT, OPEN_NO_RECALL, BACKUP_SEMANTICS.
            uint access = metadataOnly ? 0x80u : (dir ? 0x81u : 0x80000000u);
            if (writing) access |= 0x40000000u; // GENERIC_WRITE excludes running images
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
            $base = [KakikakePreview.FilesV2]::Open($path, $true, $false, $true)
            if (!$base) { throw 'The storage drive is unavailable.' }
            $storagePins.Add($base)
            foreach ($part in $homePath.Substring(3).Split('\')) {
                if (!$part) { continue }
                $path = [IO.Path]::Combine($path, $part)
                $pin = [KakikakePreview.FilesV2]::Open($path, $true, $false, $true)
                if (!$pin) { break }
                $storagePins.Add($pin)
            }
        }
        $parent = $drive
        $root = [KakikakePreview.FilesV2]::Open($parent, $true, $false)
        if (!$root) { throw 'The local drive is unavailable.' }
        $pins.Add($root)
        for ($index = 0; $index -lt $parts.Length - 1; $index++) {
            $parent = [IO.Path]::Combine($parent, $parts[$index])
            $pin = [KakikakePreview.FilesV2]::Open($parent, $true, $false)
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
        $prefix = "Kakikake $version windows-x64"
        $identity = $dest.ToUpperInvariant() + '|' + [KakikakePreview.FilesV2]::Identity($Directory, $true)
        foreach ($name in $names) {
            $identity += '|' + [KakikakePreview.FilesV2]::Identity($streams[$name].SafeFileHandle, $false)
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
            $handle = [KakikakePreview.FilesV2]::Open($path, $false, $Remove)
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

    # The command receipt binds the NTFS files, directory and PATH ownership.
    $binNames = @('kakikake.exe', '.kakikake-path')
    $plan = @{ Directory = $null; Streams = [ordered]@{}; Key = $null }

    function Get-TextDigest([string]$Text) {
        $sha = [Security.Cryptography.SHA256]::Create()
        try { [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($Text))).Replace('-', '') }
        finally { $sha.Dispose() }
    }

    function Get-PathReceipt([string]$Ownership) {
        $identity = $bin.ToUpperInvariant() + '|' + [KakikakePreview.FilesV2]::Identity($plan.Directory, $true)
        foreach ($name in $binNames) {
            $identity += '|' + [KakikakePreview.FilesV2]::Identity($plan.Streams[$name].SafeFileHandle, $false)
        }
        $header = 'Kakikake PATH 1 ' + $Ownership
        $proof = Get-TextDigest ($header + '|' + $identity)
        return $header + [char]10 + $proof + [char]10
    }

    function Assert-BinMembers {
        $names = $binNames
        $dest = $bin
        Assert-Members
    }

    function Get-PackagePath([string]$Release) {
        if (!$packages.ContainsKey($Release)) { throw 'Unsupported Kakikake release.' }
        $path = ConvertTo-LocalPath "$previewRoot\$Release"
        foreach ($homePath in $storage) {
            if (($path + '\').StartsWith($homePath + '\', [StringComparison]::OrdinalIgnoreCase) -or
                ($homePath + '\').StartsWith($path + '\', [StringComparison]::OrdinalIgnoreCase)) {
                throw 'Keep installation and Kakikake data storage in separate folders.'
            }
        }
        return $path
    }

    function Open-Bin([bool]$Remove, [bool]$Updating = $false) {
        $plan.Directory = [KakikakePreview.FilesV2]::Open($bin, $true, $Remove)
        if (!$plan.Directory) { return }
        Assert-BinMembers
        foreach ($name in $binNames) {
            $handle = [KakikakePreview.FilesV2]::Open([IO.Path]::Combine($bin, $name), $false, $Remove, $false, $Updating)
            try { $plan.Streams[$name] = [IO.FileStream]::new($handle, [IO.FileAccess]::Read) }
            catch { $handle.Dispose(); throw }
        }
        $mark = $plan.Streams['.kakikake-path']
        if ($mark.Length -gt 256) { throw 'Unexpected command receipt size.' }
        $bytes = [byte[]]::new($mark.Length)
        if ($mark.Read($bytes, 0, $bytes.Length) -ne $bytes.Length) { throw 'Incomplete command receipt.' }
        $text = [Text.Encoding]::ASCII.GetString($bytes)
        if ($text -cnotmatch '\AKakikake PATH 1 ((Missing|String|ExpandString):[AK]:[AKT]:[A-F0-9]{64})\n[A-F0-9]{64}\n\z') {
            throw 'Invalid command receipt. Preserve the bin directory.'
        }
        $plan.Ownership = $Matches[1]
        if ($text -cne (Get-PathReceipt $plan.Ownership)) { throw 'Command receipt mismatch.' }
        $exe = $plan.Streams['kakikake.exe']
        if ($exe.Length -gt 16MB) { throw 'Unexpected command size.' }
        $sha = [Security.Cryptography.SHA256]::Create()
        try { $actual = [BitConverter]::ToString($sha.ComputeHash($exe)).Replace('-', '') }
        finally { $sha.Dispose() }
        $versions = @($packages.Keys | Where-Object { $packages[$_]['kakikake.exe'] -eq $actual })
        if ($versions.Count -ne 1) { throw 'Unknown or changed command. Keep the existing installation.' }
        $plan.Active = $versions[0]
        Assert-BinMembers
    }

    function Close-CommandPath {
        foreach ($stream in $plan.Streams.Values) { $stream.Dispose() }
        if ($plan.Directory) { $plan.Directory.Dispose() }
        if ($plan.Key) { $plan.Key.Dispose() }
    }

    function Read-UserPath {
        $value = $plan.Key.GetValue('Path', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        if ($null -eq $value) { return @{ Kind = 'Missing'; Raw = '' } }
        $kind = [string]$plan.Key.GetValueKind('Path')
        if ($kind -notin 'String','ExpandString' -or $value -isnot [string]) {
            throw 'Unsupported user PATH value. Keep the original setting.'
        }
        return @{ Kind = $kind; Raw = $value }
    }

    function Find-CommandEntry([string]$Raw, [bool]$CheckOther) {
        $found = -1
        $items = $Raw.Split(';')
        for ($i = 0; $i -lt $items.Length; $i++) {
            $item = $items[$i].Trim()
            if (!$item) { continue }
            if ($item -match '^"[^"]*"$') { $item = $item.Trim('"') }
            if ($item.Contains('"')) { throw 'Cannot distinguish quoted PATH entries.' }
            $item = [Environment]::ExpandEnvironmentVariables($item).Replace('/', '\')
            if ($item -notmatch '^[a-zA-Z]:\\') { continue }
            $item = [IO.Path]::GetFullPath($item).TrimEnd('\')
            if ($item.Equals($bin, [StringComparison]::OrdinalIgnoreCase)) {
                if ($found -ge 0) { throw 'Multiple Kakikake bin entries in PATH. Keep the current settings.' }
                $found = $i
            } elseif ($CheckOther) {
                foreach ($suffix in '.exe','.cmd','.bat','.ps1','.com') {
                    if ([IO.File]::Exists([IO.Path]::Combine($item, 'kakikake' + $suffix))) {
                        throw 'Another kakikake command is already on the user PATH.'
                    }
                }
            }
        }
        return $found
    }

    function Add-CommandEntry([string]$Raw) {
        if (!$Raw -or $Raw.EndsWith(';')) { return $Raw + $bin }
        return $Raw + ';' + $bin
    }

    function Get-CommandPathPlan([bool]$Ready, [bool]$Remove) {
        if (!$default) { return }
        if ($Ready) {
            Open-Bin $false
            if ($plan.Directory -and $Remove) {
                $active = $plan.Active
                Close-CommandPath
                $plan.Streams = [ordered]@{}
                $plan.Directory = $null
                if ($env:KAKIKAKE_UNINSTALL_VERSION -and $active -cne $env:KAKIKAKE_UNINSTALL_VERSION) {
                    return
                }
                Open-Bin $true
                if (!$plan.Directory -or $plan.Active -cne $active) { throw 'Command changed during removal.' }
            }
        }
        if ($Remove -and !$plan.Directory) { return }
        if (!$Remove) {
            foreach ($cmd in Get-Command -Name 'kakikake','kakikake.exe' -All -ErrorAction SilentlyContinue) {
                if ($cmd.CommandType -ne 'Application' -or !$plan.Directory -or
                    $cmd.Path -ine [IO.Path]::Combine($bin, 'kakikake.exe')) {
                    throw 'Another kakikake command already exists. Keep it or use a separate KAKIKAKE_INSTALL_DIR.'
                }
            }
        }
        $hive = Get-Item -LiteralPath 'Registry::HKEY_CURRENT_USER'
        try { $plan.Key = $hive.OpenSubKey('Environment', $true) }
        finally { $hive.Dispose() }
        if (!$plan.Key) { throw 'Cannot open the user environment. No PATH change was made.' }
        $plan.Before = Read-UserPath
        $raw = $plan.Before.Raw
        $kind = $plan.Before.Kind
        $process = [string]$env:PATH
        $userIndex = Find-CommandEntry $raw (!$Remove)
        $processIndex = Find-CommandEntry $process $false
        if (!$plan.Directory) {
            $userMode = if ($userIndex -lt 0) { 'A' } else { 'K' }
            $processMode = if ($processIndex -ge 0) { 'K' } elseif ($process.EndsWith(';')) { 'T' } else { 'A' }
            $plan.Ownership = $kind + ':' + $userMode + ':' + $processMode + ':' + (Get-TextDigest $raw)
        }
        $originalKind, $userMode, $processMode, $prefixDigest = $plan.Ownership.Split(':')
        $writtenKind = if ($originalKind -eq 'Missing') { 'ExpandString' } else { $originalKind }
        $plan.After = @{ Kind = $kind; Raw = $raw }
        $plan.Process = $process
        if ($userMode -eq 'A') {
            if ($userIndex -ge 0) {
                $tokens = $raw.Split(';')
                if ($tokens[$userIndex] -cne $bin -or $kind -ne $writtenKind) { throw 'User PATH entry was changed.' }
                $prefix = if ($userIndex) { $tokens[0..($userIndex - 1)] -join ';' } else { '' }
                $original = $prefix
                if ((Get-TextDigest $original) -cne $prefixDigest) { $original += ';' }
                if ((Get-TextDigest $original) -cne $prefixDigest) { throw 'User PATH before the entry was changed.' }
                if ($Remove) {
                    $remaining = $original
                    if ($userIndex + 1 -lt $tokens.Length) {
                        if ($remaining -and !$remaining.EndsWith(';')) { $remaining += ';' }
                        $remaining += $tokens[($userIndex + 1)..($tokens.Length - 1)] -join ';'
                    }
                    $plan.After.Raw = $remaining
                    if (!$remaining -and $originalKind -eq 'Missing') { $plan.After.Kind = 'Missing' }
                }
            } elseif ((Get-TextDigest $raw) -cne $prefixDigest -or $kind -ne $originalKind) {
                throw 'Cannot identify the original user PATH. Keep the current settings.'
            } elseif (!$Remove) {
                $plan.After = @{ Kind = $writtenKind; Raw = Add-CommandEntry $raw }
            }
        } elseif (!$Remove -and $userIndex -lt 0) {
            throw 'A pre-existing user PATH entry is missing.'
        }
        # If the user entry already existed, a new shell inherited their
        # entry. Only the shell that added a temporary copy may remove it.
        $plan.SessionKey = 'KakikakePreview.PATH.' + (Get-TextDigest $bin.ToUpperInvariant())
        $sessionMode = [AppDomain]::CurrentDomain.GetData($plan.SessionKey)
        if (!$Remove -and $processIndex -lt 0) {
            $plan.Process = Add-CommandEntry $process
            $plan.AddedHere = if ($process.EndsWith(';')) { 'T' } else { 'A' }
        } elseif ($Remove -and $processIndex -ge 0 -and
                  ($sessionMode -or ($userMode -eq 'A' -and $processMode -ne 'K'))) {
            $tokens = $process.Split(';')
            if ($tokens[$processIndex] -cne $bin) { throw 'Current PATH entry was changed.' }
            $plan.Process = ($tokens | Where-Object { $_ -cne $bin }) -join ';'
            if ($sessionMode -eq 'T' -and $processIndex -eq $tokens.Length - 1) { $plan.Process += ';' }
        }
        $plan.Removing = $Remove
        if ($plan.Process.Length -gt 32766 -or $plan.After.Raw.Length -gt 32766) { throw 'PATH is too long.' }
    }

    function Set-CommandPath {
        if (!$plan.Key) { return }
        $now = Read-UserPath
        if ($now.Kind -ne $plan.Before.Kind -or $now.Raw -cne $plan.Before.Raw) {
            throw 'User PATH changed during setup. No PATH change was made.'
        }
        $changed = $now.Kind -ne $plan.After.Kind -or $now.Raw -cne $plan.After.Raw
        if ($changed) {
            if ($plan.After.Kind -eq 'Missing') {
                $plan.Key.DeleteValue('Path')
            } else {
                $plan.Key.SetValue('Path', $plan.After.Raw, [Microsoft.Win32.RegistryValueKind]$plan.After.Kind)
            }
            $now = Read-UserPath
            if ($now.Kind -ne $plan.After.Kind -or $now.Raw -cne $plan.After.Raw) {
                throw 'Could not verify the user PATH update.'
            }
        }
        if ($env:PATH -cne $plan.Process) { $env:PATH = $plan.Process }
        if ($plan.Removing) { [AppDomain]::CurrentDomain.SetData($plan.SessionKey, $null) }
        elseif ($plan.ContainsKey('AddedHere')) { [AppDomain]::CurrentDomain.SetData($plan.SessionKey, $plan.AddedHere) }
        if ($changed -and $plan.Key -is [Microsoft.Win32.RegistryKey]) {
            try {
                if (!('KakikakePreview.PathChange' -as [type])) {
                    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
namespace KakikakePreview {
    public static class PathChange {
        [DllImport("user32.dll", CharSet=CharSet.Unicode)]
        static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr wParam,
            string lParam, uint flags, uint timeout, out IntPtr result);
        public static void Notify() {
            IntPtr result;
            SendMessageTimeout(new IntPtr(0xffff), 0x1a, IntPtr.Zero, "Environment", 2, 1000, out result);
        }
    }
}
'@
                }
                [KakikakePreview.PathChange]::Notify()
            } catch { Write-Warning 'Sign out and back in to refresh PATH in other applications.' }
        }
    }
    # End of shared checks.

    $guideName = if ($englishGuideHash) { 'README.md' } else { 'README-ja.md' }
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
            throw 'Kakikake download failed. Check the release and HTTPS connection.'
        } finally {
            $client.Dispose()
        }
        throw 'The Kakikake release was unavailable or redirected unsafely.'
    }

    function Get-Payload {
        Add-Type -AssemblyName System.IO.Compression
        $memory = [IO.MemoryStream]::new((Get-ReleaseBytes), $false)
        try {
            Assert-Digest $memory $archiveHash 'ZIP'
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

    if (!('KakikakePreview.Create' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;
namespace KakikakePreview {
    public static class Create {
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

    function Confirm-PreviousPackage([string]$version) {
        $dest = Get-PackagePath $version
        $hashes = $packages[$version]
        $names = @($hashes.Keys) + $receipt
        $streams = [ordered]@{}
        $directory = [KakikakePreview.FilesV2]::Open($dest, $true, $false)
        if (!$directory) { throw 'Missing previous installation. Keep the current command.' }
        try { Open-Installation $directory $false }
        finally {
            foreach ($item in $streams.Values) { $item.Dispose() }
            $directory.Dispose()
        }
    }

    function Write-CommandFiles {
        foreach ($name in $binNames) {
            $tmp = '.kk-' + [guid]::NewGuid().ToString('N') + '.tmp'
            $handle = [KakikakePreview.Create]::NewChild($plan.Directory, $tmp, $false)
            try { $plan.Streams[$name] = [IO.FileStream]::new($handle, [IO.FileAccess]::ReadWrite) }
            catch {
                $null = [KakikakePreview.FilesV2]::Disposition($handle, $true)
                $handle.Dispose()
                throw
            }
        }
        $copy = $plan.Streams['kakikake.exe']
        $streams['kakikake.exe'].Position = 0
        $streams['kakikake.exe'].CopyTo($copy)
        $copy.Flush($true)
        Assert-Digest $copy $hashes['kakikake.exe'] 'command'
    }

    function Write-CommandReceipt {
        # NTFS can restore a former creation timestamp when a name is reused.
        # Bind the receipt to both objects only after their final renames.
        $mark = $plan.Streams['.kakikake-path']
        $record = Get-PathReceipt $plan.Ownership
        $bytes = [Text.Encoding]::ASCII.GetBytes($record)
        $mark.Write($bytes, 0, $bytes.Length)
        $mark.Flush($true)
        Assert-Digest $mark (Get-TextDigest $record) 'command receipt'
    }

    function Suspend-Recording {
        # The versioned helper has already passed Open-Installation. The old
        # executable might not have the installer protocol yet.
        $helper = [IO.Path]::Combine($dest, 'kakikake.exe')
        $rows = @(& $helper watch upgrade-list "$bin\kakikake.exe")
        if ($LASTEXITCODE -ne 0) { throw 'Cannot identify active Kakikake watchers. Update cancelled.' }
        foreach ($row in $rows) {
            if ($row -cnotmatch '^([a-f0-9]{64}):([0-9]+):([0-9]+):((?:\\0[0-3][0-7]{2})+)$') {
                throw 'Invalid watcher information. Update cancelled.'
            }
            $session = $Matches[1]
            $interval = $Matches[2]
            $sync = $Matches[3]
            $raw = $Matches[4]
            $bytes = [byte[]]::new($raw.Length / 5)
            for ($i = 0; $i -lt $bytes.Length; $i++) {
                $bytes[$i] = [Convert]::ToByte($raw.Substring(5*$i+2,3),8)
            }
            $folder = [Text.UTF8Encoding]::new($false,$true).GetString($bytes)
            $null = & $helper --vault $folder watch upgrade-stop $session --json
            $exitCode = $LASTEXITCODE
            # A partial final scan means the process stopped but we must
            # restart the old watcher instead of committing the upgrade.
            if ($exitCode -in 0,8) {
                $paused.Add(@{ Folder = $folder; Interval = $interval; Sync = $sync })
            }
            if ($exitCode -ne 0) { throw 'Cannot stop recording cleanly. Update cancelled.' }
        }
        if ($paused.Count) { "Paused $($paused.Count) Kakikake watcher(s)." }
    }

    function Resume-Recording {
        # Revalidate the actual command after both a switch and a rollback.
        foreach ($item in $plan.Streams.Values) { $item.Dispose() }
        if ($plan.Directory) { $plan.Directory.Dispose() }
        $plan.Streams = [ordered]@{}
        Open-Bin $false
        if (!$plan.Directory -or $plan.Active -cne $expected) { throw 'Unexpected command after update.' }
        $failed = 0
        foreach ($job in $paused) {
            try {
                $null = & "$bin\kakikake.exe" --vault $job.Folder watch start --interval-ms $job.Interval --sync-interval-secs $job.Sync --json
                if ($LASTEXITCODE -ne 0) { $failed++ }
            } catch { $failed++ }
        }
        if ($failed) { throw "Could not restart $failed watcher(s). Check kakikake watch status and run kakikake watch start in the affected folders." }
        "Resumed $($paused.Count) Kakikake watcher(s) on $expected."
    }

    function Update-Command {
        $expected = $plan.Active
        Confirm-PreviousPackage $expected
        $paused = [Collections.Generic.List[object]]::new()
        try {
            Suspend-Recording
            Switch-Command
            $expected = $version
        } finally {
            if ($paused.Count) { Resume-Recording }
        }
    }

    function Switch-Command {
        # Reopen with exclusive delete access and revalidate before switching.
        $active = $plan.Active
        foreach ($item in $plan.Streams.Values) { $item.Dispose() }
        $plan.Directory.Dispose()
        $plan.Streams = [ordered]@{}
        # The IPC stop reply can precede Windows releasing the image mapping.
        for ($attempt = 0; ; $attempt++) {
            try { Open-Bin $true $true; break }
            catch {
                $cause = $_.Exception.GetBaseException()
                if ($attempt -ge 40 -or $cause -isnot [ComponentModel.Win32Exception] -or
                    $cause.NativeErrorCode -notin 32,33) { throw }
                foreach ($item in $plan.Streams.Values) { $item.Dispose() }
                if ($plan.Directory) { $plan.Directory.Dispose() }
                $plan.Streams = [ordered]@{}
                Start-Sleep -Milliseconds 100
            }
        }
        if (!$plan.Directory -or $plan.Active -cne $active) { throw 'Command changed during update.' }
        $old = $plan.Streams
        $new = [ordered]@{}
        $saved = @()
        $complete = $false
        try {
            $plan.Streams = $new
            Write-CommandFiles
            # Rename only pinned objects. Never replace a competing entry.
            foreach ($name in $binNames) {
                [KakikakePreview.Create]::Publish($old[$name].SafeFileHandle, ('.kk-' + [guid]::NewGuid().ToString('N') + '.bak'))
                $saved += $name
            }
            foreach ($name in '.kakikake-path','kakikake.exe') {
                [KakikakePreview.Create]::Publish($new[$name].SafeFileHandle, $name)
            }
            Write-CommandReceipt
            Set-CommandPath
            $complete = $true
        } finally {
            try {
                if (!$complete) {
                    foreach ($item in $new.Values) {
                        $null = [KakikakePreview.FilesV2]::Disposition($item.SafeFileHandle, $true)
                        $item.Dispose()
                    }
                    foreach ($name in $saved) {
                        [KakikakePreview.Create]::Publish($old[$name].SafeFileHandle, $name)
                    }
                } else {
                    foreach ($item in $old.Values) {
                        if (![KakikakePreview.FilesV2]::Disposition($item.SafeFileHandle, $true)) {
                            throw 'Command updated, but a backup remains in bin.'
                        }
                    }
                }
            } finally {
                foreach ($item in $old.Values) { $item.Dispose() }
            }
        }
        Assert-BinMembers
        "Updated Kakikake $active to $version. The earlier version folder was retained."
    }

    function Install-Command {
        if (!$default) { return }
        if ($plan.Directory -and $plan.Active -cne $version) {
            Update-Command
            return
        }
        if (!$plan.Directory) {
            $parent = $pins[$parts.Length - 1]
            $plan.Directory = [KakikakePreview.Create]::NewChild($parent, 'bin', $true)
            $verified = $false
            try {
                Write-CommandFiles
                $mark = $plan.Streams['.kakikake-path']
                $copy = $plan.Streams['kakikake.exe']
                [KakikakePreview.Create]::Publish($mark.SafeFileHandle, '.kakikake-path')
                [KakikakePreview.Create]::Publish($copy.SafeFileHandle, 'kakikake.exe')
                Write-CommandReceipt
                Assert-BinMembers
                $verified = $true
            } finally {
                if (!$verified) {
                    foreach ($item in $plan.Streams.Values) {
                        $null = [KakikakePreview.FilesV2]::Disposition($item.SafeFileHandle, $true)
                        $item.Dispose()
                    }
                    $null = [KakikakePreview.FilesV2]::Disposition($plan.Directory, $true)
                }
            }
        }
        Set-CommandPath
        'Run kakikake --help here. Restart other terminals to refresh PATH.'
    }

    $created = $null
    $preview = $null
    $published = $false
    try {
        $ready = Open-Parents
        Get-CommandPathPlan $ready $false
        if ($ready) {
            $existing = [KakikakePreview.FilesV2]::Open($dest, $true, $false)
            if ($existing) {
                $pins.Add($existing)
                try {
                    Open-Installation $existing $false
                } catch {
                    throw "Cannot verify $dest. Nothing was overwritten. Close Kakikake, check the files or select a new KAKIKAKE_INSTALL_DIR. $($_.Exception.GetBaseException().Message)"
                }
                Install-Command
                "Kakikake $version already verified in $dest"
                "Open $guideName for usage instructions."
                return
            }
        } elseif (!$default -or $pins.Count -ne $parts.Length - 1) {
            throw 'The installation parent must exist.'
        }

        $payload = Get-Payload
        if (!$ready) {
            $preview = [KakikakePreview.Create]::NewChild($pins[-1], $parts[-2], $true)
            $pins.Add($preview)
        }
        $created = [KakikakePreview.Create]::NewChild($pins[-1], $parts[-1], $true)
        foreach ($name in $names) {
            $temporary = '.kk-' + [guid]::NewGuid().ToString('N') + '.tmp'
            $handle = [KakikakePreview.Create]::NewChild($created, $temporary, $false)
            try {
                $streams[$name] = [IO.FileStream]::new($handle, [IO.FileAccess]::ReadWrite)
            } catch {
                $null = [KakikakePreview.FilesV2]::Disposition($handle, $true)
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
        foreach ($name in @($names -cne 'kakikake.exe') + 'kakikake.exe') {
            [KakikakePreview.Create]::Publish($streams[$name].SafeFileHandle, $name)
        }
        Assert-Members
        $published = $true
        if ($default -and $plan.Directory -and $plan.Active -cne $version) {
            # Release exclusive staging handles, then pin the verified package
            # for reading while its upgrade helper runs.
            foreach ($item in $streams.Values) { $item.Dispose() }
            $streams = [ordered]@{}
            Open-Installation $created $false
        }
        Install-Command
    } finally {
        Close-CommandPath
        foreach ($stream in $streams.Values) {
            if ($created -and !$published) {
                $null = [KakikakePreview.FilesV2]::Disposition($stream.SafeFileHandle, $true)
            }
            $stream.Dispose()
        }
        if ($created) {
            if (!$published -and ![KakikakePreview.FilesV2]::Disposition($created, $true)) {
                Write-Warning "Check the unfinished installation at $dest"
            }
            $created.Dispose()
        }
        if ($preview -and !$published) { $null = [KakikakePreview.FilesV2]::Disposition($preview, $true) }
        foreach ($pin in $pins) { $pin.Dispose() }
        foreach ($pin in $storagePins) { $pin.Dispose() }
    }
    "Kakikake $version installed in $dest"
    "Open $guideName for usage instructions."
}
