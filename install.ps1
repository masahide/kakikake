# Install or update Kakikake on Windows x64. Rendered once per release.
& {
    $ErrorActionPreference = 'Stop'
    Set-StrictMode -Version Latest
    $platformError = 'Kakikake requires 64-bit PowerShell on native Windows x64.'
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or
        [IntPtr]::Size -ne 8 -or $PSVersionTable.PSVersion -lt [version]'5.1') {
        throw $platformError
    }
    try {
        if (!('KakikakeInstall.NativePlatform' -as [type])) {
            Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
namespace KakikakeInstall {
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
        $detected = [KakikakeInstall.NativePlatform]::Query([ref]$processMachine, [ref]$nativeMachine)
    } catch {
        throw "Could not query the Windows machine type with IsWow64Process2. $platformError"
    }
    # IMAGE_FILE_MACHINE_UNKNOWN means a native process on a successful call.
    # Require IMAGE_FILE_MACHINE_AMD64 on the host, even for an x64 process.
    if (!$detected -or $processMachine -ne 0 -or $nativeMachine -ne 0x8664) {
        throw $platformError
    }
    $version = '@VERSION@'
    $archiveHash = '@WINDOWS_ARCHIVE@'
    $binaryHash = '@WINDOWS_BINARY@'
    if (!$version.StartsWith('v')) { throw 'Use install.ps1 from a published Kakikake release.' }
    if (!$env:USERPROFILE -or $env:USERPROFILE -notmatch '^[A-Za-z]:\\') {
        throw 'A local Windows user profile is required.'
    }
    $bin = [IO.Path]::Combine($env:USERPROFILE, '.local', 'bin')
    $dest = [IO.Path]::Combine($bin, 'kakikake.exe')

    function Show-KakikakePath {
        $command = Get-Command -Name kakikake -ErrorAction SilentlyContinue
        if (!$command -or $command.CommandType -ne 'Application' -or $command.Source -ne $dest) {
            Write-Output "To use kakikake, put this directory first on your user PATH: $bin"
            Write-Output ("Run now: & '" + $dest.Replace("'", "''") + "' setup")
        }
    }

    function Get-KakikakeArchive {
        Add-Type -AssemblyName System.Net.Http
        $handler = [Net.Http.HttpClientHandler]::new()
        $handler.AllowAutoRedirect = $false
        $handler.UseCookies = $false
        $handler.UseDefaultCredentials = $false
        $client = [Net.Http.HttpClient]::new($handler)
        try {
            $client.Timeout = [TimeSpan]::FromSeconds(90)
            $client.MaxResponseContentBufferSize = 6MB
            $client.DefaultRequestHeaders.UserAgent.ParseAdd('KakikakeInstaller')
            $uri = [uri]'@WINDOWS_URL@'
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

    # A repeat install performs no writes and sends no commands to watch.
    foreach ($part in @($env:USERPROFILE, [IO.Path]::GetDirectoryName($bin), $bin, $dest)) {
        $item = Get-Item -LiteralPath $part -Force -ErrorAction SilentlyContinue
        if ($item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "A link is not a valid installation path: $part"
        }
    }
    if ([IO.File]::Exists($dest)) {
        $user = [Security.Principal.WindowsIdentity]::GetCurrent().User
        $owner = (Get-Acl -LiteralPath $dest).GetOwner([Security.Principal.SecurityIdentifier])
        if (!$user.Equals($owner) -or (Get-Item -LiteralPath $dest -Force).LinkType) {
            throw "Expected an unlinked file owned by the current user: $dest"
        }
        if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -eq $binaryHash) {
            Write-Output "Already installed: kakikake $version ($dest)"
            Show-KakikakePath
            return
        }
    }

    Add-Type -AssemblyName System.IO.Compression
    $bytes = Get-KakikakeArchive
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        if ([BitConverter]::ToString($hash.ComputeHash($bytes)).Replace('-', '') -ne $archiveHash) {
            throw 'Kakikake ZIP checksum mismatch.'
        }
    } finally { $hash.Dispose() }

    $stage = [IO.Path]::Combine([IO.Path]::GetTempPath(), 'kakikake-' + [Guid]::NewGuid().ToString('N'))
    $exe = [IO.Path]::Combine($stage, 'kakikake.exe')
    $null = New-Item -ItemType Directory -Path $stage -ErrorAction Stop
    try {
        $memory = [IO.MemoryStream]::new($bytes, $false)
        try {
            $zip = [IO.Compression.ZipArchive]::new($memory, [IO.Compression.ZipArchiveMode]::Read)
            try {
                $entry = $zip.GetEntry('kakikake.exe')
                if (!$entry -or $entry.Length -gt 16MB) { throw 'Invalid Kakikake ZIP.' }
                $inputStream = $entry.Open()
                try {
                    $output = [IO.File]::Open($exe, 'CreateNew', 'Write', 'None')
                    try { $inputStream.CopyTo($output) } finally { $output.Dispose() }
                } finally { $inputStream.Dispose() }
            } finally { $zip.Dispose() }
        } finally { $memory.Dispose() }
        if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $binaryHash) {
            throw 'Kakikake executable checksum mismatch.'
        }
        & $exe self-install --sha256 $binaryHash
        if ($LASTEXITCODE -ne 0) { throw "Kakikake installer exited with code $LASTEXITCODE." }
    } finally {
        [IO.File]::Delete($exe)
        [IO.Directory]::Delete($stage)
    }
    Show-KakikakePath
}
