# Windows only. Run in a fresh, ordinary PowerShell process with -NoProfile.
# The release URL must never be contacted by this regression.
param(
    [Parameter(Mandatory)][string]$ReleaseDir,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$ManifestSha256,
    [string]$PreviousArchive
)
& {
    $ErrorActionPreference = 'Stop'
    Set-StrictMode -Version Latest
    $repo = [IO.Directory]::GetParent($PSScriptRoot).FullName
    $target = [IO.Path]::Combine($repo, 'target')
    $distribution = (Get-Item -LiteralPath $ReleaseDir).FullName
    $manifest = [IO.Path]::Combine($PSScriptRoot, 'Cargo.toml')
    & cargo run --locked --manifest-path $manifest -- verify --version $Version --verify-dir $distribution --manifest-sha256 $ManifestSha256
    if ($LASTEXITCODE -ne 0) { throw 'Release verification failed.' }
    $archive = [IO.Path]::Combine($distribution, "kakikake-$Version-windows-x64.zip")
    $source = [IO.Path]::Combine($distribution, 'install.ps1')
    $remove = [IO.Path]::Combine($distribution, 'uninstall.ps1')
    $receipt = '.kakikake-install'
    function Assert-Trial([bool]$Ok, [string]$Label) {
        if (!$Ok) { throw "Failed check - $Label" }
    }
    function Get-Digest([string]$Path) {
        $hash = [Security.Cryptography.SHA256]::Create()
        $reader = [IO.File]::OpenRead($Path)
        try { [BitConverter]::ToString($hash.ComputeHash($reader)).Replace('-', '') }
        finally { $reader.Dispose(); $hash.Dispose() }
    }
    function Get-DigestText([string]$Text) {
        $sha = [Security.Cryptography.SHA256]::Create()
        try { [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($Text))).Replace('-', '') }
        finally { $sha.Dispose() }
    }
    $zipHash = (Get-Digest $archive).ToLowerInvariant()
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    $files = @{}
    try {
        foreach ($entry in $zip.Entries) {
            $stream = $entry.Open()
            $hash = [Security.Cryptography.SHA256]::Create()
            try { $files[$entry.FullName] = [BitConverter]::ToString($hash.ComputeHash($stream)).Replace('-', '').ToLowerInvariant() }
            finally { $stream.Dispose(); $hash.Dispose() }
        }
    } finally { $zip.Dispose() }
    $sourceHash = Get-Digest $source
    $removeHash = Get-Digest $remove
    $code = [IO.File]::ReadAllText($source)
    $removeCode = [IO.File]::ReadAllText($remove)
    Assert-Trial (!$code.Contains([char]13) -and !$removeCode.Contains([char]13)) 'release scripts use LF'
    Assert-Trial (($code + $removeCode) -notmatch 'RuntimeInformation|OSArchitecture|PROCESSOR_ARCHITECTURE') 'independent of runtime properties and environment'
    Assert-Trial ($code.Contains($zipHash) -and $removeCode.Contains($files['THIRD-PARTY-NOTICES.txt'])) 'release input and notices'
    $common = '(?s)# Shared checks.+?# End of shared checks\.'
    $shared = [regex]::Match($code, $common).Value
    Assert-Trial ($shared.Length -gt 0 -and $shared -ceq [regex]::Match($removeCode, $common).Value) 'same installation checks'
    # Fail closed before evaluating any script. No regression, including the
    # separate child shell, may open the real user's environment for writing.
    $registry = "Get-Item -LiteralPath 'Registry::HKEY_CURRENT_USER'"
    foreach ($body in $code, $removeCode) {
        Assert-Trial ([regex]::Matches($body, [regex]::Escape($registry)).Count -eq 1) 'one registry seam'
    }
    $code = $code.Replace($registry, '$trial.Hive')
    $removeCode = $removeCode.Replace($registry, '$trial.Hive')
    Assert-Trial (($code + $removeCode) -notmatch 'HKEY_|Registry::|HKCU:|::CurrentUser|SetEnvironmentVariable') 'isolated persistence'
    $transport = '$client.GetAsync($uri).GetAwaiter().GetResult()'
    Assert-Trial ([regex]::Matches($code, [regex]::Escape($transport)).Count -eq 1) 'transport seam'
    $offline = $code.Replace($transport, '(Get-TrialResponse $client $uri)')
    Assert-Trial (($offline + $removeCode) -notmatch '\.GetAsync\(|Invoke-WebRequest|Invoke-RestMethod|DownloadString\(|DownloadData\(') 'offline substitution'
    $installer = [scriptblock]::Create($offline)
    $uninstaller = [scriptblock]::Create($removeCode)
    # Build an offline fixture using the prior zip and the pinned member hashes.
    # Never run a second installer from the supplied directory.
    if ($PreviousArchive) {
        $previousZip = (Get-Item -LiteralPath $PreviousArchive).FullName
        Assert-Trial ([IO.Path]::GetFileName($previousZip) -cmatch '^kakikake-(v[0-9]+\.[0-9]+\.[0-9]+)-windows-x64\.zip$') 'previous archive name'
        $previousTag = $Matches[1]
        $line = @($offline.Split([char]10) | Where-Object { $_.StartsWith("$previousTag ") })
        Assert-Trial ($line.Count -eq 1) 'supported previous release'
        $parts = $line[0].Split(' ')
        $prior = $offline.Replace($Version, $previousTag).Replace($zipHash, (Get-Digest $previousZip))
        $prior = $prior.Replace($files['kakikake.exe'], $parts[1]).Replace($files['THIRD-PARTY-NOTICES.txt'], $parts[2])
        $prior = $prior.Replace($files['README-ja.md'], $parts[3]).Replace($files['README.md'], $parts[4].Trim('-'))
        $previousInstaller = [scriptblock]::Create($prior)
    }
    $trial = @{ requests = 0; scenario = 'good'; checks = 0 }
    $trial.Key = [pscustomobject]@{ Raw = ''; Kind = 'Missing'; Writes = 0; Denied = $false }
    $trial.Hive = [pscustomobject]@{ Key = $trial.Key }
    $trial.Hive | Add-Member ScriptMethod OpenSubKey {
        param($Name, $Writable)
        if ($Name -cne 'Environment' -or !$Writable) { throw 'wrong test subkey' }
        return $this.Key
    }
    $trial.Key | Add-Member ScriptMethod GetValue {
        param($Name, $Fallback, $Options)
        if ($Name -cne 'Path' -or $Options -ne 'DoNotExpandEnvironmentNames') { throw 'wrong test read' }
        if ($this.Kind -eq 'Missing') { return $Fallback }
        return $this.Raw
    }
    $trial.Key | Add-Member ScriptMethod GetValueKind { param($Name) return $this.Kind }
    $trial.Key | Add-Member ScriptMethod SetValue {
        param($Name, $Value, $Kind)
        if ($this.Denied -or $Name -cne 'Path') { throw 'test write denied' }
        $this.Raw = $Value
        $this.Kind = [string]$Kind
        $this.Writes++
    }
    $trial.Key | Add-Member ScriptMethod DeleteValue {
        param($Name)
        if ($this.Denied -or $Name -cne 'Path') { throw 'test delete denied' }
        $this.Raw = ''
        $this.Kind = 'Missing'
        $this.Writes++
    }
    $trial.Key | Add-Member ScriptMethod Dispose { }
    $trial.Hive | Add-Member ScriptMethod Dispose { }
    function Get-TrialResponse($Client, [uri]$Uri) {
        $trial.requests++
        $release = "https://github.com/masahide/kakikake/releases/download/$Version/kakikake-$Version-windows-x64.zip"
        $next = 'https://fixture.invalid/asset.zip'
        Assert-Trial ($Uri.AbsoluteUri -ceq $release -or
            ($trial.scenario -eq 'redirect' -and $Uri.AbsoluteUri -ceq $next)) 'release URL'
        $reply = [Net.Http.HttpResponseMessage]::new([Net.HttpStatusCode]::OK)
        if ($trial.scenario -eq 'down') { throw 'simulated transport error' }
        if ($trial.scenario -eq 'missing') { $reply.StatusCode = [Net.HttpStatusCode]::NotFound }
        if ($trial.scenario -eq 'race') {
            $null = [IO.Directory]::CreateDirectory($env:KAKIKAKE_INSTALL_DIR)
            [IO.File]::WriteAllText([IO.Path]::Combine($env:KAKIKAKE_INSTALL_DIR, 'keep'), 'other')
        }
        if ($trial.scenario -eq 'parent') {
            $ancestor = [IO.Path]::GetDirectoryName($env:KAKIKAKE_INSTALL_DIR)
            try { [IO.Directory]::Move($ancestor, $ancestor + '-other') }
            catch [IO.IOException] { $trial.pinned = $true }
        }
        if ($trial.scenario -eq 'http' -or ($trial.scenario -eq 'redirect' -and $Uri.AbsoluteUri -ceq $release)) {
            $reply.StatusCode = [Net.HttpStatusCode]::Found
            if ($trial.scenario -eq 'http') { $next = 'http://fixture.invalid/asset.zip' }
            $reply.Headers.Location = [uri]$next
            return $reply
        }
        $data = [IO.File]::ReadAllBytes($archive)
        if ($trial.scenario -eq 'corrupt') { $data[100] = $data[100] -bxor 1 }
        $reply.Content = [Net.Http.ByteArrayContent]::new($data)
        return $reply
    }
    function Test-Installation([string]$Path) {
        Assert-Trial ([IO.Directory]::GetFileSystemEntries($Path).Count -eq 5) 'four entries and installation receipt'
        Assert-Trial ([IO.File]::Exists([IO.Path]::Combine($Path, $receipt))) 'receipt'
        foreach ($name in $files.Keys) {
            Assert-Trial ((Get-Digest ([IO.Path]::Combine($Path, $name))) -eq $files[$name]) $name
        }
    }
    function Invoke-Trial([string]$Label, [bool]$Success, [int]$Requests, [switch]$Uninstall,
                          [scriptblock]$Variant, [string]$Message) {
        $count = $trial.requests
        $failure = $null
        $action = if ($Variant) { $Variant } elseif ($Uninstall) { $uninstaller } else { $installer }
        $oldPath = $env:PATH
        $oldLocation = $PWD.Path
        $oldData = $env:KAKIKAKE_HOME
        $oldLocal = $env:LOCALAPPDATA
        $oldTarget = $env:KAKIKAKE_INSTALL_DIR
        try {
            $report = & $action
        } catch { $failure = $_ }
        Assert-Trial ((!$oldTarget -or $oldPath -ceq $env:PATH) -and $oldLocation -ceq $PWD.Path -and
            $oldData -ceq $env:KAKIKAKE_HOME -and $oldLocal -ceq $env:LOCALAPPDATA -and
            $oldTarget -ceq $env:KAKIKAKE_INSTALL_DIR) 'process settings retained'
        if ($Success -and $failure) { throw $failure }
        Assert-Trial (($null -eq $failure) -eq $Success) $Label
        Assert-Trial (($trial.requests - $count) -eq $Requests) "$Label download count"
        if ($Message) {
            $observed = if ($failure) { $failure.Exception.Message } else { $report -join ' ' }
            Assert-Trial ($observed -match $Message) "$Label message"
        }
        $trial.checks++
        Write-Output "OK $Label"
    }

    function Get-Variant([string]$Body, [string]$Find, [string]$Replace) {
        Assert-Trial ([regex]::Matches($Body, [regex]::Escape($Find)).Count -eq 1) 'one injected condition'
        [scriptblock]::Create($Body.Replace($Find, $Replace))
    }
    function Get-Fingerprint([string]$Folder) {
        $rows = foreach ($path in [IO.Directory]::GetFileSystemEntries($Folder)) {
            $attr = [IO.File]::GetAttributes($path)
            $identity = $path + '|' + $attr + '|' + [IO.File]::GetLastWriteTimeUtc($path).Ticks
            if (!($attr -band ([IO.FileAttributes]::Directory -bor [IO.FileAttributes]::ReparsePoint))) {
                $identity += '|' + (Get-Digest $path)
            }
            $identity
        }
        ($rows | Sort-Object) -join '|'
    }
    function Test-Refusal([string]$Label, [string]$Folder) {
        $env:KAKIKAKE_INSTALL_DIR = $Folder
        $before = Get-Fingerprint $Folder
        Invoke-Trial "$Label install" $false 0
        Assert-Trial ((Get-Fingerprint $Folder) -ceq $before) "$Label install preservation"
        Invoke-Trial "$Label uninstall" $false 0 -Uninstall
        Assert-Trial ((Get-Fingerprint $Folder) -ceq $before) "$Label uninstall preservation"
    }
    function New-HistoryTrial([string]$Program) {
        # No shared registration, even when checking the default installation.
        $area = [IO.Path]::Combine($root, [guid]::NewGuid().ToString('N'))
        $notes = [IO.Path]::Combine($area, 'notes')
        $file = [IO.Path]::Combine($notes, 'plan.txt')
        $null = [IO.Directory]::CreateDirectory($notes)
        $priorHome = $env:KAKIKAKE_HOME
        try {
            $env:KAKIKAKE_HOME = [IO.Path]::Combine($area, 'history')
            $old = "plan" + [char]10 + "north" + [char]10 + ("recorded text" + [char]10) * 10000
            [IO.File]::WriteAllText($file, $old)
            $null = & $Program vault init $notes --device Windows --include-existing --json
            Assert-Trial ($LASTEXITCODE -eq 0) 'register existing file'
            [IO.File]::WriteAllText($file, "plan" + [char]10 + "south")
            $null = & $Program --vault $notes scan --json
            Assert-Trial ($LASTEXITCODE -eq 0) 'record changed file'
            $result = & $Program --vault $notes search north --history --json | ConvertFrom-Json
            Assert-Trial ($LASTEXITCODE -eq 0 -and $result.items.Count -eq 1) 'search previous revision'
            $id = $result.items[0].ref
            Assert-Trial ($id -cmatch '^[a-f0-9]{32}$') 'revision ID'
            $line = & $Program --vault $notes show $id --lines 2-2
            Assert-Trial ($LASTEXITCODE -eq 0 -and ($line -join [char]10) -match '(?m)^2  north$') 'original second line'
            Assert-Trial ([IO.File]::ReadAllText($file).EndsWith('south')) 'latest file untouched'
            return @{ Home = $env:KAKIKAKE_HOME; Ref = $id; Original = $old }
        } finally {
            $env:KAKIKAKE_HOME = $priorHome
        }
    }

    function Test-Launch([string]$Folder, [switch]$CommandCopy) {
        $program = [IO.Path]::Combine($Folder, 'kakikake.exe')
        $fingerprint = Get-Fingerprint $Folder
        $history = New-HistoryTrial $program
        foreach ($command in '--help', "show $($history.Ref) --json") {
            $info = [Diagnostics.ProcessStartInfo]::new($program, $command)
            $info.WorkingDirectory = $Folder
            $info.UseShellExecute = $false
            $info.CreateNoWindow = $true
            $info.RedirectStandardOutput = $true
            $info.RedirectStandardError = $true
            $info.StandardOutputEncoding = [Text.UTF8Encoding]::new($false, $true)
            $info.EnvironmentVariables.Clear()
            foreach ($key in 'SystemRoot','SystemDrive','WINDIR','TEMP','TMP','KAKIKAKE_HOME','LOCALAPPDATA') {
                $info.EnvironmentVariables[$key] = [Environment]::GetEnvironmentVariable($key)
            }
            if ($command -ne '--help') { $info.EnvironmentVariables['KAKIKAKE_HOME'] = $history.Home }
            $p = [Diagnostics.Process]::Start($info)
            try {
                $err = $p.StandardError.ReadToEndAsync()
                try {
                    if ($command -ne '--help') {
                        # The large original revision fills the stdout pipe.
                        # Drain it even on a failed check. Never stop the process.
                        Assert-Trial (!$p.WaitForExit(250)) 'running image'
                        Invoke-Trial 'running image' $false 0 -Uninstall
                        Assert-Trial (!$p.HasExited) 'uninstaller left process running'
                    }
                } finally {
                    $output = $p.StandardOutput.ReadToEnd()
                    $p.WaitForExit()
                }
                Assert-Trial ($p.ExitCode -eq 0 -and !$err.Result) 'CLI exit'
                if ($command -eq '--help') {
                    Assert-Trial ($output.Contains('vault init')) 'help'
                } else {
                    $shown = $output | ConvertFrom-Json
                    Assert-Trial ($shown.items[0].ref -ceq $history.Ref -and
                                  $shown.items[0].text -ceq $history.Original) 'original revision'
                }
            } finally {
                $p.Dispose()
            }
        }
        if (!$CommandCopy) { Test-Installation $Folder }
        Assert-Trial ((Get-Fingerprint $Folder) -ceq $fingerprint) 'running files preserved'
        Write-Output 'OK help and file history'
    }

    function Test-Paths {
        $env:KAKIKAKE_INSTALL_DIR = [IO.Path]::Combine($root, 'not-yet', 'leaf')
        Invoke-Trial 'missing custom parent' $false 0
        Invoke-Trial 'absent parent on removal' $true 0 -Uninstall -Message 'Nothing removed'
        Assert-Trial (![IO.Directory]::Exists([IO.Path]::Combine($root, 'not-yet'))) 'no parent created'
        foreach ($bad in @('relative', "$root\..\leaf", "$root\CON.txt", "$root\name.",
                            "$root\leaf:stream", "\\?\$root\leaf", "$root\leaf ",
                            "$env:LOCALAPPDATA\Kakikake", "$env:KAKIKAKE_HOME\another")) {
            $env:KAKIKAKE_INSTALL_DIR = $bad
            Invoke-Trial 'invalid or protected path' $false 0
            Invoke-Trial 'invalid or protected path' $false 0 -Uninstall
        }
        $env:KAKIKAKE_INSTALL_DIR = [IO.Path]::Combine($root, 'not-supported')
        foreach ($body in $offline, $removeCode) {
            $wrongCpu = Get-Variant $body '[IntPtr]::Size -ne 8' '4 -ne 8'
            Invoke-Trial 'unsupported process' $false 0 -Variant $wrongCpu -Message 'Windows x64'
            $wrongDrive = Get-Variant $body '$volume.DriveFormat' "'FAT32'"
            Invoke-Trial 'unsupported drive' $false 0 -Variant $wrongDrive -Message 'NTFS'
        }
        Assert-Trial (![IO.Directory]::Exists($env:KAKIKAKE_INSTALL_DIR)) 'unsupported platform retained'
        $existing = [IO.Path]::Combine($root, 'unowned')
        $env:KAKIKAKE_INSTALL_DIR = $existing
        [IO.File]::WriteAllText($existing, 'keep')
        Invoke-Trial 'ordinary file' $false 0
        Invoke-Trial 'ordinary file' $false 0 -Uninstall
        Assert-Trial ([IO.File]::ReadAllText($existing) -ceq 'keep') 'ordinary file retained'
        $empty = [IO.Path]::Combine($root, 'empty')
        $null = [IO.Directory]::CreateDirectory($empty)
        Test-Refusal 'pre-existing empty folder' $empty
    }

    function Test-Links([string]$Folder) {
        $kept = Get-Fingerprint $Folder
        $junc = [IO.Path]::Combine($root, 'junction')
        $originalHome = $env:KAKIKAKE_HOME
        $null = New-Item -ItemType Junction -Path $junc -Target $Folder
        try {
            foreach ($site in $junc, "$junc\child") {
                $env:KAKIKAKE_INSTALL_DIR = $site
                Invoke-Trial 'ancestor or destination junction' $false 0
                Invoke-Trial 'ancestor or destination junction' $false 0 -Uninstall
            }
            foreach ($homePath in $junc, "$junc\not-created") {
                $env:KAKIKAKE_HOME = $homePath
                Test-Refusal 'management junction or its pending child' $Folder
            }
        } finally {
            $env:KAKIKAKE_HOME = $originalHome
            [IO.Directory]::Delete($junc, $false)
        }
        Assert-Trial ((Get-Fingerprint $Folder) -ceq $kept) 'junction target preserved'
        $doc = [IO.Path]::Combine($Folder, 'README-ja.md')
        $aliasFile = [IO.Path]::Combine($root, 'alias-file')
        $null = New-Item -ItemType HardLink -Path $aliasFile -Target $doc
        try { Test-Refusal 'extra hard link' $Folder }
        finally { [IO.File]::Delete($aliasFile) }
        $backup = [IO.Path]::Combine($root, 'doc')
        [IO.File]::Move($doc, $backup)
        $null = New-Item -ItemType Junction -Path $doc -Target $other
        try { Test-Refusal 'junction in place of document' $Folder }
        finally {
            [IO.Directory]::Delete($doc, $false)
            [IO.File]::Move($backup, $doc)
        }
        $streamPaths = @($doc)
        if ($PSVersionTable.PSVersion -ge [version]'7.2') { $streamPaths += $Folder }
        foreach ($itemPath in $streamPaths) {
            Set-Content -LiteralPath $itemPath -Stream trial -Value 'keep' -NoNewline -Encoding Ascii
            try {
                Test-Refusal 'named NTFS stream' $Folder
                Assert-Trial ((Get-Content -LiteralPath $itemPath -Stream trial -Raw) -ceq 'keep') 'named stream preserved'
            } finally {
                if ($itemPath -ceq $Folder) {
                    [IO.File]::Delete($itemPath + ':trial')
                } else {
                    Remove-Item -LiteralPath $itemPath -Stream trial
                }
            }
        }
        $env:KAKIKAKE_INSTALL_DIR = $Folder
        Invoke-Trial 'plain installation after removing test links' $true 0
    }

    function Test-Interruption {
        $env:KAKIKAKE_INSTALL_DIR = [IO.Path]::Combine($root, 'collision')
        $trial.scenario = 'race'
        Invoke-Trial 'destination appeared during download' $false 1
        Assert-Trial ([IO.File]::ReadAllText("$env:KAKIKAKE_INSTALL_DIR\keep") -ceq 'other' -and
            [IO.Directory]::GetFileSystemEntries($env:KAKIKAKE_INSTALL_DIR).Length -eq 1) 'no concurrent overwrite'
        $trial.scenario = 'good'
        $env:KAKIKAKE_INSTALL_DIR = [IO.Path]::Combine($root, 'interrupted')
        $write = '$stream.Write($bytes, 0, $bytes.Length)'
        $badWrite = 'if ($name -eq "THIRD-PARTY-NOTICES.txt") { $bytes[0] = $bytes[0] -bxor 1 }'
        $duringWrite = Get-Variant $offline $write ($badWrite + [char]10 + $write)
        Invoke-Trial 'reject damaged staged notices' $false 1 -Variant $duringWrite -Message 'SHA-256'
        Assert-Trial (![IO.Directory]::Exists($env:KAKIKAKE_INSTALL_DIR)) 'no damaged release installed'
        $publish = '[KakikakePreview.Create]::Publish($streams[$name].SafeFileHandle, $name)'
        $afterDoc = Get-Variant $offline $publish ($publish + [char]10 + 'throw "interrupted"')
        Invoke-Trial 'rollback after first rename' $false 1 -Variant $afterDoc
        Assert-Trial (![IO.Directory]::Exists($env:KAKIKAKE_INSTALL_DIR)) 'no partial installation'
        $collision = 'if ($name -eq "kakikake.exe") { [IO.File]::WriteAllText("$dest\kakikake.exe","other") }'
        $during = Get-Variant $offline $publish ($collision + [char]10 + $publish)
        Invoke-Trial 'keep competing file at final rename' $false 1 -Variant $during
        Assert-Trial ([IO.File]::ReadAllText("$env:KAKIKAKE_INSTALL_DIR\kakikake.exe") -ceq 'other' -and
            [IO.Directory]::GetFileSystemEntries($env:KAKIKAKE_INSTALL_DIR).Length -eq 1) 'only foreign file left'
        $env:KAKIKAKE_INSTALL_DIR = [IO.Path]::Combine($root, 'partial')
        Invoke-Trial 'for removal faults' $true 1
        $prior = Get-Fingerprint $env:KAKIKAKE_INSTALL_DIR
        $mark = '$marked.Add($stream)'
        $afterExe = Get-Variant $removeCode $mark ($mark + [char]10 + 'throw "interrupted"')
        Invoke-Trial 'withdraw deletion marks' $false 0 -Variant $afterExe -Message 'incomplete'
        Assert-Trial ((Get-Fingerprint $env:KAKIKAKE_INSTALL_DIR) -ceq $prior) 'withdrawn delete unchanged'
        $early = 'if ($stream -eq $streams["kakikake.exe"]) { [IO.File]::WriteAllText("$dest\late.txt","keep") }'
        $changed = Get-Variant $removeCode $mark ($mark + [char]10 + $early)
        Invoke-Trial 'new file before commit' $false 0 -Variant $changed -Message 'incomplete'
        Assert-Trial ([IO.File]::ReadAllText("$env:KAKIKAKE_INSTALL_DIR\late.txt") -ceq 'keep') 'foreign file at commit'
        [IO.File]::Delete("$env:KAKIKAKE_INSTALL_DIR\late.txt")
        Assert-Trial ((Get-Fingerprint $env:KAKIKAKE_INSTALL_DIR) -ceq $prior) 'restore marks on concurrent addition'
        $deleteFolder = 'if (![KakikakePreview.FilesV2]::Disposition($directory, $true))'
        $foreign = '[IO.File]::WriteAllText("$dest\late.txt","keep")'
        $late = Get-Variant $removeCode $deleteFolder ($foreign + [char]10 + $deleteFolder)
        Invoke-Trial 'partial removal is not success' $false 0 -Variant $late -Message 'incomplete.*1 item'
        Assert-Trial ([IO.File]::ReadAllText("$env:KAKIKAKE_INSTALL_DIR\late.txt") -ceq 'keep' -and
            [IO.Directory]::GetFileSystemEntries($env:KAKIKAKE_INSTALL_DIR).Length -eq 1) 'late file retained'
        Test-Refusal 'partial folder on retry' $env:KAKIKAKE_INSTALL_DIR
    }

    function Test-Protection {
        $parentDir = [IO.Path]::Combine($root, 'pin')
        $null = [IO.Directory]::CreateDirectory($parentDir)
        $env:KAKIKAKE_INSTALL_DIR = [IO.Path]::Combine($parentDir, 'trial')
        $trial.scenario = 'parent'
        $trial.pinned = $false
        Invoke-Trial 'pin ancestors during transfer' $true 1
        Assert-Trial ($trial.pinned -and [IO.Directory]::Exists($parentDir)) 'parent pinned'
        $trial.scenario = 'good'
        Invoke-Trial 'remove pinned example' $true 0 -Uninstall
        $local = $env:LOCALAPPDATA
        $managed = $env:KAKIKAKE_HOME
        $defaultStorage = [IO.Path]::Combine($local, 'Kakikake')
        foreach ($directory in $defaultStorage, $managed) {
            $null = [IO.Directory]::CreateDirectory($directory)
            [IO.File]::WriteAllText([IO.Path]::Combine($directory, 'user.txt'), 'keep')
        }
        try {
            $env:KAKIKAKE_HOME = $root + '\\.\managed\'
            $env:LOCALAPPDATA = $local + '\'
            foreach ($directory in $defaultStorage, $managed) {
                $env:KAKIKAKE_INSTALL_DIR = [IO.Path]::Combine($directory, 'inside')
                Invoke-Trial 'normalized management location' $false 0
                Invoke-Trial 'normalized management location' $false 0 -Uninstall
                Assert-Trial ([IO.Directory]::GetFileSystemEntries($directory).Length -eq 1 -and
                    [IO.File]::ReadAllText([IO.Path]::Combine($directory, 'user.txt')) -ceq 'keep') 'existing data retained'
            }
        } finally {
            $env:KAKIKAKE_HOME = $managed
            $env:LOCALAPPDATA = $local
        }
    }

    function Test-PlannedHome {
        $prior = $env:KAKIKAKE_HOME
        $site = [IO.Path]::Combine($root, 'trial-home')
        $planned = $site + '\' + [char]0x7ba1 + [char]0x7406
        $env:KAKIKAKE_INSTALL_DIR = $site
        try {
            $env:KAKIKAKE_HOME = $planned
            Invoke-Trial 'never create a pending management parent' $false 0
            Assert-Trial (![IO.Directory]::Exists($site)) 'planned parent stays absent'
            Invoke-Trial 'never remove a pending management parent' $false 0 -Uninstall

            $env:KAKIKAKE_HOME = "$site-sibling"
            Invoke-Trial 'distinct sibling on initial install' $true 1
            Test-Installation $site
            $env:KAKIKAKE_HOME = $planned
            Test-Refusal 'pending child configured after install' $site
            Assert-Trial (![IO.Directory]::Exists($planned)) 'no child created by refusal'
            $null = [IO.Directory]::CreateDirectory($planned)
            $sentinel = [IO.Path]::Combine($planned, 'fixture')
            [IO.File]::WriteAllText($sentinel, 'keep')
            Test-Refusal 'existing management child' $site
            Assert-Trial ([IO.File]::ReadAllText($sentinel) -ceq 'keep' -and
                [IO.Directory]::GetFileSystemEntries($site).Length -eq 6) 'five files and management area intact'
            [IO.File]::Delete($sentinel)
            [IO.Directory]::Delete($planned, $false)
            foreach ($homePath in @(
                $site, $root, "$site\future\history", "$site\\.\missing\\next\",
                ($site.ToUpperInvariant().Replace('\','/') + '//./future/'),
                "$root\unrelated\..\other", "$root\missing\..\trial-home\future",
                'relative', 'C:relative', "$root\bad:stream", "$root\trial-home. \history",
                "$root\TRIAL-~1\future", "\\?\$site\future"
            )) {
                $env:KAKIKAKE_HOME = $homePath
                Test-Refusal 'unsafe or overlapping management location' $site
            }
            $env:KAKIKAKE_HOME = "$root\.\trial-home-longer\\"
            $env:KAKIKAKE_INSTALL_DIR = "$root\\.\trial-home\\"
            $sibling = [IO.Directory]::CreateDirectory("$site-longer").FullName
            $otherData = [IO.Path]::Combine($sibling, 'fixture')
            [IO.File]::WriteAllText($otherData, 'separate')
            $lock = [IO.File]::Open($otherData, 'Open', 'ReadWrite', 'None')
            try {
                Invoke-Trial 'distinct normalized sibling' $true 0
                Invoke-Trial 'remove with distinct normalized sibling' $true 0 -Uninstall
            } finally { $lock.Dispose() }
            Assert-Trial ([IO.File]::ReadAllText($otherData) -ceq 'separate') 'sibling preserved'
            Assert-Trial (![IO.Directory]::Exists($site)) 'only the installation was removed'
            $env:KAKIKAKE_INSTALL_DIR = $null
            $env:KAKIKAKE_HOME = "$env:LOCALAPPDATA\KakikakePreview\$Version\future"
            Invoke-Trial 'pending home under default' $false 0
            Invoke-Trial 'reject removal of default pending parent' $false 0 -Uninstall
            Assert-Trial (![IO.Directory]::Exists("$env:LOCALAPPDATA\KakikakePreview")) 'no preview folder'
        } finally {
            $env:KAKIKAKE_INSTALL_DIR = $null
            $env:KAKIKAKE_HOME = $prior
        }
    }

    function Test-Architecture {
        # Substitute only the API result. A successful call with machine 0
        # means native, not necessarily AMD64. A failed call has no valid pair.
        $query = '$detected = [KakikakePreview.NativePlatform]::Query([ref]$processMachine, [ref]$nativeMachine)'
        $rejected = [ordered]@{
            'native ARM64' = '$detected = $true; $processMachine = 0; $nativeMachine = 0xaa64'
            'emulated x64 on ARM64' = '$detected = $true; $processMachine = 0x8664; $nativeMachine = 0xaa64'
            'emulated x86 on AMD64' = '$detected = $true; $processMachine = 0x14c; $nativeMachine = 0x8664'
            'native x86' = '$detected = $true; $processMachine = 0; $nativeMachine = 0x14c'
            'unknown host' = '$detected = $true; $processMachine = 0; $nativeMachine = 0'
            'unrecognized process' = '$detected = $true; $processMachine = 0xffff; $nativeMachine = 0x8664'
            'API failure' = '$detected = $false; $processMachine = 0; $nativeMachine = 0x8664'
            'unavailable API' = 'throw "missing entry point"'
        }
        foreach ($body in $offline, $removeCode) {
            foreach ($case in $rejected.Keys) {
                $variant = Get-Variant $body $query $rejected[$case]
                Invoke-Trial "reject $case" $false 0 -Variant $variant -Message 'Windows x64'
            }
        }
    }

    function Test-NextShell([string]$ExpectedBin) {
        $shell = if ($PSVersionTable.PSEdition -eq 'Desktop') { 'powershell.exe' } else { 'pwsh.exe' }
        $info = [Diagnostics.ProcessStartInfo]::new([IO.Path]::Combine($PSHOME, $shell))
        $info.Arguments = '-NoProfile -NonInteractive -Command "kakikake --help; exit $LASTEXITCODE"'
        $info.WorkingDirectory = $root
        $info.UseShellExecute = $false
        $info.CreateNoWindow = $true
        $info.RedirectStandardOutput = $true
        $info.RedirectStandardError = $true
        $info.EnvironmentVariables['PATH'] = "$env:SystemRoot\System32;" + [Environment]::ExpandEnvironmentVariables($trial.Key.Raw)
        Assert-Trial ($info.EnvironmentVariables['PATH'].Contains($ExpectedBin)) 'next shell from user setting'
        $child = [Diagnostics.Process]::Start($info)
        try {
            $err = $child.StandardError.ReadToEndAsync()
            $response = $child.StandardOutput.ReadToEnd()
            $child.WaitForExit()
            Assert-Trial ($child.ExitCode -eq 0 -and !$err.Result -and $response.Contains('vault init')) 'new child from another directory'
        } finally { $child.Dispose() }
        $trial.checks++
        Write-Output 'OK next shell command from persisted PATH'
    }

    function Test-CommandPath {
        $local = $env:LOCALAPPDATA
        $initialPath = $env:PATH
        $key = $trial.Key
        $env:LOCALAPPDATA = [IO.Directory]::CreateDirectory("$root\path-test").FullName
        $env:KAKIKAKE_INSTALL_DIR = $null
        $site = "$env:LOCALAPPDATA\KakikakePreview\$Version"
        $bin = "$env:LOCALAPPDATA\KakikakePreview\bin"
        $original = '%LOCALAPPDATA%\prior;'
        $key.Kind = 'ExpandString'
        $key.Raw = $original
        $env:PATH = $initialPath + ';'
        try {
            & {
                function kakikake { throw 'existing command must never be called' }
                Invoke-Trial 'existing function' $false 0 -Message 'Another kakikake'
            }
            $prior = [IO.Directory]::CreateDirectory("$env:LOCALAPPDATA\prior").FullName
            [IO.File]::WriteAllText("$prior\kakikake.cmd", 'existing')
            Invoke-Trial 'other command in unexpanded user PATH' $false 0 -Message 'Another kakikake'
            Assert-Trial ([IO.File]::ReadAllText("$prior\kakikake.cmd") -ceq 'existing') 'other command preserved'
            [IO.File]::Delete("$prior\kakikake.cmd")
            Assert-Trial (![IO.Directory]::Exists($site) -and $key.Raw -ceq $original) 'no conflict writes'
            if ($PreviousArchive) {
                & {
                    $Version = $previousTag
                    $archive = $previousZip
                    Invoke-Trial 'install earlier version' $true 1 -Variant $previousInstaller
                }
                Invoke-Trial 'remove active earlier version' $true 0 -Uninstall
                Assert-Trial (![IO.Directory]::Exists($bin) -and $key.Raw -ceq $original) 'older command removed'
                & {
                    $Version = $previousTag
                    $archive = $previousZip
                    Invoke-Trial 'install earlier version for update' $true 1 -Variant $previousInstaller
                }
                $earlier = "$env:LOCALAPPDATA\KakikakePreview\$previousTag"
                $beforeUpgrade = Get-Fingerprint $earlier
                $oldBin = Get-Fingerprint $bin
                $failSwitch = Get-Variant $offline '            Set-CommandPath' '            throw "switch failed"'
                $watchFolders = @("$root\watch one $([char]0x65e5)", "$root\watch two", "$root\idle")
                $homeBeforeUpgrade = $env:KAKIKAKE_HOME
                $env:KAKIKAKE_HOME = "$root\upgrade-history"
                try {
                    foreach ($folder in $watchFolders) {
                        $null = & "$bin\kakikake.exe" vault init $folder --device Trial --json
                        Assert-Trial ($LASTEXITCODE -eq 0) 'register upgrade folder'
                    }
                    foreach ($folder in $watchFolders[0..1]) {
                        $null = & "$bin\kakikake.exe" --vault $folder watch start --interval-ms 750 --sync-interval-secs 45 --json
                        Assert-Trial ($LASTEXITCODE -eq 0) 'start earlier watcher'
                    }
                    function Assert-RecordingSet {
                        foreach ($folder in $watchFolders) {
                            $status = & "$bin\kakikake.exe" --vault $folder watch status --json | ConvertFrom-Json
                            Assert-Trial ($LASTEXITCODE -eq 0 -and $status.running -eq ($folder -ne $watchFolders[2])) 'only previous watchers run'
                        }
                    }
                    Invoke-Trial 'restore prior command after switch error' $false 1 -Variant $failSwitch -Message 'switch failed'
                    Assert-Trial ((Get-Fingerprint $bin) -ceq $oldBin) 'original command restored'
                    Assert-RecordingSet
                    Invoke-Trial 'upgrade without another download' $true 0
                    Assert-RecordingSet
                    $result = & "$bin\kakikake.exe" watch upgrade-list "$bin\kakikake.exe" --json | ConvertFrom-Json
                    Assert-Trial ($LASTEXITCODE -eq 0 -and $result.items.Count -eq 2) 'both watchers use new command'
                    foreach ($item in $result.items) {
                        Assert-Trial ($item.interval_ms -eq 750 -and $item.sync_interval_secs -eq 45) 'watch options retained'
                    }
                } finally {
                    foreach ($folder in $watchFolders) {
                        $null = & "$bin\kakikake.exe" --vault $folder watch stop --json
                    }
                    $env:KAKIKAKE_HOME = $homeBeforeUpgrade
                }
                Assert-Trial ((Get-Fingerprint $earlier) -ceq $beforeUpgrade) 'old installation retained'
                $env:KAKIKAKE_UNINSTALL_VERSION = $previousTag
                try { Invoke-Trial 'remove inactive earlier version' $true 0 -Uninstall }
                finally { $env:KAKIKAKE_UNINSTALL_VERSION = $null }
                Assert-Trial (![IO.Directory]::Exists($earlier) -and [IO.Directory]::Exists($bin)) 'keep active command'
            } else {
                Invoke-Trial 'default package and command' $true 1
            }
            $before = Get-Fingerprint $site
            Assert-Trial ($key.Kind -eq 'ExpandString' -and $key.Raw -ceq ($original + $bin) -and
                          $env:PATH -ceq ($initialPath + ';' + $bin)) 'expanded raw value and process path'
            Assert-Trial ((Get-Digest "$bin\kakikake.exe") -eq $files['kakikake.exe'] -and
                          [IO.Directory]::GetFileSystemEntries($bin).Length -eq 2) 'verified stable command'
            $binBefore = Get-Fingerprint $bin
            $writes = $key.Writes
            Test-Launch $bin -CommandCopy
            Invoke-Trial 'repeat stable command' $true 0
            Assert-Trial ($key.Writes -eq $writes -and (Get-Fingerprint $site) -ceq $before -and
                          (Get-Fingerprint $bin) -ceq $binBefore) 'reinstall does not rewrite'
            Test-NextShell $bin
            $key.Raw += ';' + $bin
            Invoke-Trial 'duplicate added later' $false 0 -Uninstall -Message 'Multiple'
            Assert-Trial ($key.Raw -ceq ($original + $bin + ';' + $bin)) 'duplicate preserved'
            $key.Raw = $original + $bin
            $key.Denied = $true
            Invoke-Trial 'refuse failed user PATH write' $false 0 -Uninstall -Message 'test write denied'
            $key.Denied = $false
            Assert-Trial ((Get-Fingerprint $site) -ceq $before -and (Get-Fingerprint $bin) -ceq $binBefore -and
                          $key.Raw -ceq ($original + $bin)) 'withdrawn marks preserve both directories'
            [IO.File]::WriteAllText("$bin\other", 'keep')
            Invoke-Trial 'foreign command directory entry' $false 0 -Uninstall
            Assert-Trial ([IO.File]::ReadAllText("$bin\other") -ceq 'keep') 'foreign command file retained'
            [IO.File]::Delete("$bin\other")
            $receiptPath = "$bin\.kakikake-path"
            $savedReceipt = [IO.File]::ReadAllBytes($receiptPath)
            [IO.File]::WriteAllText($receiptPath, 'modified')
            Invoke-Trial 'modified command receipt' $false 0 -Uninstall
            Assert-Trial ([IO.File]::ReadAllText($receiptPath) -ceq 'modified') 'command receipt retained'
            [IO.File]::WriteAllBytes($receiptPath, $savedReceipt)
            $key.Raw += ';%LOCALAPPDATA%\after'
            Invoke-Trial 'remove with unrelated additions' $true 0 -Uninstall
            Assert-Trial ($key.Raw -ceq ($original + '%LOCALAPPDATA%\after') -and $key.Kind -eq 'ExpandString' -and
                          $env:PATH -ceq ($initialPath + ';') -and ![IO.Directory]::Exists($bin)) 'preserve trailing delimiter and user additions'
            $env:PATH = $initialPath
            foreach ($kind in 'String','ExpandString','Missing') {
                $key.Kind = $kind
                $key.Raw = ''
                Invoke-Trial "empty or missing PATH $kind" $true 1
                Assert-Trial ($key.Raw -ceq $bin -and $env:PATH -ceq ($initialPath + ';' + $bin)) 'single entry'
                Invoke-Trial "restore empty or missing PATH $kind" $true 0 -Uninstall
                Assert-Trial ($key.Raw -ceq '' -and $key.Kind -eq $kind -and $env:PATH -ceq $initialPath) 'original kind restored'
            }
            $key.Kind = 'String'
            $key.Raw = "$env:LOCALAPPDATA\prior"
            $key.Denied = $true
            Invoke-Trial 'failed first user PATH update' $false 1 -Message 'test write denied'
            Assert-Trial ($key.Raw -ceq "$env:LOCALAPPDATA\prior" -and $env:PATH -ceq $initialPath) 'failed update leaves PATH unchanged'
            Test-Installation $site
            $before = Get-Fingerprint $bin
            $key.Denied = $false
            Invoke-Trial 'retry after failed first user PATH update' $true 0
            Assert-Trial ((Get-Fingerprint $bin) -ceq $before -and $key.Raw -ceq "$env:LOCALAPPDATA\prior;$bin" -and
                          $key.Kind -eq 'String') 'retry retains command copy and data type'
            $key.Raw += ';' + "$env:LOCALAPPDATA\after"
            $env:PATH += ';' + "$env:LOCALAPPDATA\after"
            Invoke-Trial 'retain later user and process entries' $true 0 -Uninstall
            Assert-Trial ($key.Raw -ceq "$env:LOCALAPPDATA\prior;$env:LOCALAPPDATA\after" -and
                          $env:PATH -ceq "$initialPath;$env:LOCALAPPDATA\after") 'raw and process appends preserved'
            $env:PATH = $initialPath
            $key.Kind = 'ExpandString'
            $key.Raw = '%LOCALAPPDATA%\KakikakePreview\bin'
            $env:PATH = $initialPath + ';' + $bin
            $writes = $key.Writes
            Invoke-Trial 'pre-existing bin PATH' $true 1
            Invoke-Trial 'keep pre-existing bin PATH' $true 0 -Uninstall
            Assert-Trial ($key.Writes -eq $writes -and $key.Raw -ceq '%LOCALAPPDATA%\KakikakePreview\bin' -and
                          $env:PATH -ceq ($initialPath + ';' + $bin)) 'unowned entries preserved'
            $env:PATH = $initialPath
            Invoke-Trial 'pre-existing user entry missing in this shell' $true 1
            Invoke-Trial 'remove temporary entry here only' $true 0 -Uninstall
            Assert-Trial ($key.Writes -eq $writes -and $env:PATH -ceq $initialPath) 'temporary copy removed'
            Invoke-Trial 'pre-existing user entry before new shell' $true 1
            # A separate shell has the pre-existing user entry, without our
            # process-local ownership marker. Model that distinction here.
            $sessionKey = 'KakikakePreview.PATH.' + (Get-DigestText $bin.ToUpperInvariant())
            [AppDomain]::CurrentDomain.SetData($sessionKey, $null)
            Invoke-Trial 'keep pre-existing entry inherited by another shell' $true 0 -Uninstall
            Assert-Trial ($key.Writes -eq $writes -and $env:PATH -ceq ($initialPath + ';' + $bin)) 'inherited entry preserved'
        } finally {
            $env:PATH = $initialPath
            $env:LOCALAPPDATA = $local
            $key.Denied = $false
            $key.Raw = ''
            $key.Kind = 'Missing'
        }
    }

    function Test-GuidePipeline {
        # Only the two response bodies are local. Keep the real pipeline,
        # script evaluation and release checks. Exercise the CLI independently.
        $release = 'https://github.com/masahide/kakikake/releases/latest/download/'
        $guide = [IO.File]::ReadAllText([IO.Path]::Combine($repo, 'docs', 'guide', 'first-use.md'))
        Assert-Trial ($guide.Contains('kakikake vault init') -and $guide.Contains('--include-existing') -and
                      $guide.Contains('kakikake watch start')) 'registration commands'
        $usageGuide = [IO.File]::ReadAllText([IO.Path]::Combine($repo, 'docs', 'guide', 'README.md'))
        Assert-Trial ($usageGuide.Contains('kakikake log') -and $usageGuide.Contains('kakikake show ')) 'history commands'
        $history = [IO.File]::ReadAllText([IO.Path]::Combine($repo, 'docs', 'development', 'trials', 'history.md'))
        Assert-Trial ($history.Contains('--lines 2-2')) 'history regression example'
        $scriptCalls = [Collections.Generic.List[string]]::new()
        function Invoke-RestMethod([switch]$UseBasicParsing, [string]$Uri) {
            Assert-Trial $UseBasicParsing.IsPresent 'basic parsing'
            $scriptCalls.Add($Uri)
            if ($Uri -ceq ($release + 'install.ps1')) { return $offline }
            if ($Uri -ceq ($release + 'uninstall.ps1')) { return $removeCode }
            throw 'Unexpected offline script request'
        }
        Assert-Trial ((Get-Command Invoke-RestMethod).CommandType -eq 'Function' -and
                      (Get-Command irm).Definition -eq 'Invoke-RestMethod' -and
                      (Get-Command irm).ResolvedCommand.CommandType -eq 'Function' -and
                      (Get-Command Invoke-Expression).CommandType -eq 'Cmdlet' -and
                      (Get-Command iex).Definition -eq 'Invoke-Expression') 'offline source only'
        $previousHome = $env:KAKIKAKE_HOME
        $previousLocal = $env:LOCALAPPDATA
        $env:LOCALAPPDATA = [IO.Path]::Combine($root, 'guide')
        $env:KAKIKAKE_HOME = $null
        $env:KAKIKAKE_INSTALL_DIR = $null
        $null = [IO.Directory]::CreateDirectory($env:LOCALAPPDATA)
        $site = [IO.Path]::Combine($env:LOCALAPPDATA, 'KakikakePreview', $Version)
        $priorRequests = $trial.requests
        try {
            foreach ($round in 1,2) {
                $lines = irm -UseBasicParsing ($release + 'install.ps1') | iex
                Assert-Trial (($lines -join ' ').Contains($site) -and ($lines -join ' ').Contains($Version)) 'guide location'
                Test-Installation $site
                if ($round -eq 1) { $before = Get-Fingerprint $site }
                Assert-Trial ($trial.requests -eq ($priorRequests + 1) -and
                    (Get-Fingerprint $site) -ceq $before) 'guide repeat has no rewrite or second ZIP request'
            }
            Push-Location -LiteralPath $root
            try {
                $usage = kakikake --help
                Assert-Trial ($LASTEXITCODE -eq 0 -and ($usage -join [char]10).Contains('vault init')) 'guide help'
                $null = New-HistoryTrial (Get-Command kakikake -CommandType Application).Source
            } finally { Pop-Location }
            $report = irm -UseBasicParsing ($release + 'uninstall.ps1') | iex
            Assert-Trial (($report -join ' ').Contains('Removed Kakikake') -and ![IO.Directory]::Exists($site)) 'guide removal'
            Assert-Trial ($scriptCalls.Count -eq 3 -and $trial.requests -eq ($priorRequests + 1)) 'three script requests, one ZIP'
            Assert-Trial (![IO.Directory]::Exists("$env:LOCALAPPDATA\Kakikake")) 'no guide management area'
            $trial.checks += 4
            Write-Output 'OK README pipeline install, repeat, history and removal'
        } finally {
            $env:KAKIKAKE_HOME = $previousHome
            $env:LOCALAPPDATA = $previousLocal
        }
    }

    function Test-OtherShell {
        $shell = if ($PSVersionTable.PSEdition -eq 'Desktop') { 'pwsh.exe' } else { 'powershell.exe' }
        $app = Get-Command $shell -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (!$app) {
            Write-Output "SKIP $shell unavailable"
            return
        }
        $site = [IO.Path]::Combine($root, 'other-shell')
        $env:KAKIKAKE_INSTALL_DIR = $site
        Invoke-Trial 'install for independent process' $true 1
        Test-Installation $site
        Assert-Trial ((Get-Digest $remove) -ceq $removeHash) 'uninstaller unchanged before process'
        $info = [Diagnostics.ProcessStartInfo]::new($app.Source)
        $isolatedRemoval = [IO.Path]::Combine($root, 'offline-uninstall.ps1')
        [IO.File]::WriteAllText($isolatedRemoval, $removeCode)
        $info.Arguments = '-NoProfile -NonInteractive -File "' + $isolatedRemoval + '"'
        $info.UseShellExecute = $false
        $info.CreateNoWindow = $true
        $info.WorkingDirectory = $root
        $info.RedirectStandardOutput = $true
        $info.RedirectStandardError = $true
        $info.EnvironmentVariables['KAKIKAKE_INSTALL_DIR'] = $site
        $p = [Diagnostics.Process]::Start($info)
        try {
            $err = $p.StandardError.ReadToEndAsync()
            $response = $p.StandardOutput.ReadToEnd()
            $p.WaitForExit()
            Assert-Trial ($p.ExitCode -eq 0 -and !$err.Result -and $response.Contains('Removed Kakikake') -and
                          ![IO.Directory]::Exists($site)) 'fresh shell uninstall'
        } finally {
            $p.Dispose()
        }
        $trial.checks++
        Write-Output "OK fresh $shell removed this installation"
        $env:KAKIKAKE_INSTALL_DIR = $null
    }

    $null = [IO.Directory]::CreateDirectory($target)
    $root = [IO.Path]::Combine($target, ('kki-' + [guid]::NewGuid().ToString('N')))
    Assert-Trial (!([IO.File]::GetAttributes($target) -band [IO.FileAttributes]::ReparsePoint)) 'local target'
    $null = New-Item -Path $root -ItemType Directory
    $saved = @{}
    foreach ($name in 'TEMP','TMP','LOCALAPPDATA','KAKIKAKE_HOME','KAKIKAKE_INSTALL_DIR','KAKIKAKE_UNINSTALL_VERSION','PATH') {
        $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    }
    try {
        $shellDirs = foreach ($shell in 'pwsh.exe','powershell.exe') {
            $app = Get-Command $shell -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($app) { [IO.Path]::GetDirectoryName($app.Source) }
        }
        $env:PATH = (@($shellDirs) + "$env:SystemRoot\System32" + $env:SystemRoot) -join ';'
        $env:TEMP = $root
        $env:KAKIKAKE_UNINSTALL_VERSION = $null
        $env:TMP = $root
        $env:LOCALAPPDATA = [IO.Path]::Combine($root, 'local')
        $env:KAKIKAKE_HOME = [IO.Path]::Combine($root, 'managed')
        $env:KAKIKAKE_INSTALL_DIR = $null
        $null = [IO.Directory]::CreateDirectory($env:LOCALAPPDATA)
        $default = [IO.Path]::Combine($env:LOCALAPPDATA, 'KakikakePreview', $Version)
        Test-CommandPath
        Test-PlannedHome
        Test-GuidePipeline
        Invoke-Trial 'absent default' $true 0 -Uninstall -Message 'Nothing removed'
        foreach ($scenario in 'down', 'missing', 'http', 'corrupt') {
            $trial.scenario = $scenario
            Invoke-Trial "download $scenario" $false 1
            Assert-Trial ([IO.Directory]::GetFileSystemEntries($env:LOCALAPPDATA).Length -eq 0) 'no failed install'
        }
        $trial.scenario = 'good'
        foreach ($name in $files.Keys) {
            $wrong = Get-Variant $offline $files[$name] ('0' * 64)
            Invoke-Trial "member mismatch $name" $false 1 -Variant $wrong -Message 'SHA-256'
            Assert-Trial (![IO.Directory]::Exists($default)) 'no wrong payload'
        }
        $trial.scenario = 'redirect'
        Invoke-Trial 'default via HTTPS redirect' $true 2
        $trial.scenario = 'good'
        Test-Installation $default
        $initial = Get-Fingerprint $default
        Invoke-Trial 'same files without download' $true 0
        Assert-Trial ((Get-Fingerprint $default) -ceq $initial) 'no rewrite'
        Test-Launch $default
        Assert-Trial (![IO.Directory]::Exists($env:KAKIKAKE_HOME)) 'no management on launch'
        Test-Installation $default
        $parent = [IO.Path]::GetDirectoryName($default)
        $other = [IO.Path]::Combine($parent, 'v0-other')
        $null = [IO.Directory]::CreateDirectory($other)
        [IO.File]::WriteAllText([IO.Path]::Combine($other, 'keep'), 'another version')
        Test-Paths
        Test-Interruption
        $manual = [IO.Path]::Combine($root, 'manual')
        $null = [IO.Directory]::CreateDirectory($manual)
        foreach ($name in $files.Keys) {
            [IO.File]::Copy([IO.Path]::Combine($default, $name), [IO.Path]::Combine($manual, $name))
        }
        Test-Refusal 'manual extraction' $manual
        [IO.File]::Copy([IO.Path]::Combine($default, $receipt), [IO.Path]::Combine($manual, $receipt))
        Test-Refusal 'copy with receipt' $manual
        $custom = [IO.Path]::Combine($root, ('custom [test] ' + [char]0x8a66 + [char]0x7528))
        $env:KAKIKAKE_INSTALL_DIR = $custom
        Invoke-Trial 'custom' $true 1
        Test-Installation $custom
        $env:KAKIKAKE_INSTALL_DIR = $custom.Replace('\','/') + '/'
        Invoke-Trial 'same absolute path with forward slashes' $true 0
        $env:KAKIKAKE_INSTALL_DIR = $custom
        foreach ($name in 'README.md','README-ja.md','kakikake.exe','THIRD-PARTY-NOTICES.txt',$receipt) {
            $itemPath = [IO.Path]::Combine($custom, $name)
            $original = [IO.File]::ReadAllBytes($itemPath)
            $original[0] = $original[0] -bxor 1
            [IO.File]::WriteAllBytes($itemPath, $original)
            Test-Refusal "changed content $name" $custom
            $original[0] = $original[0] -bxor 1
            [IO.File]::WriteAllBytes($itemPath, $original)
            $moved = [IO.Path]::Combine($root, 'saved')
            [IO.File]::Move($itemPath, $moved)
            Test-Refusal "missing $name" $custom
            if ($name -eq 'THIRD-PARTY-NOTICES.txt') {
                Invoke-Trial 'remainder after missing notices' $false 0 -Uninstall -Message 'No removal started.*4 item.*kakikake\.exe'
            }
            [IO.File]::Copy($moved, $itemPath)
            Test-Refusal "replaced by same bytes $name" $custom
            [IO.File]::WriteAllText($itemPath, 'other')
            Test-Refusal "foreign $name" $custom
            [IO.File]::Delete($itemPath)
            [IO.File]::Move($moved, $itemPath)
            $lock = [IO.File]::Open($itemPath, 'Open', 'Read', 'Read')
            try { Invoke-Trial "busy $name" $false 0 -Uninstall }
            finally { $lock.Dispose() }
            $attributes = [IO.File]::GetAttributes($itemPath)
            [IO.File]::SetAttributes($itemPath, $attributes -bor [IO.FileAttributes]::ReadOnly)
            try {
                Invoke-Trial "read-only $name" $false 0 -Uninstall -Message 'No removal started'
                Assert-Trial ([bool]([IO.File]::GetAttributes($itemPath) -band [IO.FileAttributes]::ReadOnly)) 'kept read-only'
            } finally { [IO.File]::SetAttributes($itemPath, $attributes) }
            Test-Installation $custom
        }
        $extra = [IO.Path]::Combine($custom, 'extra')
        [IO.File]::WriteAllText($extra, 'user')
        [IO.File]::SetAttributes($extra, [IO.FileAttributes]::Hidden)
        Test-Refusal 'extra hidden file' $custom
        [IO.File]::Delete($extra)
        $null = [IO.Directory]::CreateDirectory($extra)
        Test-Refusal 'extra directory' $custom
        [IO.Directory]::Delete($extra, $false)
        $moved = [IO.Path]::Combine($root, 'renamed')
        [IO.Directory]::Move($custom, $moved)
        Test-Refusal 'renamed installation' $moved
        $null = [IO.Directory]::CreateDirectory($custom)
        foreach ($name in @($files.Keys) + $receipt) {
            [IO.File]::Move([IO.Path]::Combine($moved, $name), [IO.Path]::Combine($custom, $name))
        }
        Test-Refusal 'new directory at same location' $custom
        foreach ($name in @($files.Keys) + $receipt) {
            [IO.File]::Move([IO.Path]::Combine($custom, $name), [IO.Path]::Combine($moved, $name))
        }
        [IO.Directory]::Delete($custom, $false)
        [IO.Directory]::Move($moved, $custom)
        $env:KAKIKAKE_INSTALL_DIR = $custom
        Invoke-Trial 'restored original files' $true 0
        Invoke-Trial 'remove custom' $true 0 -Uninstall
        Assert-Trial (![IO.Directory]::Exists($custom)) 'custom removed'
        Invoke-Trial 'nothing to remove' $true 0 -Uninstall -Message 'Nothing removed'
        Test-Installation $manual
        Assert-Trial ((Get-Fingerprint $default) -ceq $initial) 'other installation untouched'
        $links = [IO.Path]::Combine($root, 'links')
        $env:KAKIKAKE_INSTALL_DIR = $links
        Invoke-Trial 'install separate link fixture' $true 1
        Test-Links $links
        Invoke-Trial 'remove separate link fixture' $true 0 -Uninstall
        Test-Refusal 'explicit default cannot bypass PATH handling' $default
        $env:KAKIKAKE_INSTALL_DIR = $null
        Invoke-Trial 'remove default' $true 0 -Uninstall
        Assert-Trial (![IO.Directory]::Exists($default)) 'default removed'
        Assert-Trial ([IO.Directory]::Exists([IO.Path]::GetDirectoryName($default))) 'parent retained'
        Assert-Trial ([IO.File]::ReadAllText([IO.Path]::Combine($other, 'keep')) -ceq 'another version') 'other version'
        Invoke-Trial 'install again after removal' $true 1
        Invoke-Trial 'remove again after reinstall' $true 0 -Uninstall
        Test-OtherShell
        Assert-Trial (![IO.Directory]::Exists($env:KAKIKAKE_HOME)) 'no management area'
        Test-Protection
    } finally {
        foreach ($name in $saved.Keys) {
            [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process')
        }
        $item = Get-Item -LiteralPath $root -Force
        Assert-Trial ($item.FullName -ceq $root -and $item.Parent.FullName -ceq $target -and
                      $item.Name -cmatch '^kki-[a-f0-9]{32}$' -and
                      !($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) 'scratch root'
        Assert-Trial (@(Get-ChildItem -LiteralPath $root -Force -Recurse -Attributes ReparsePoint).Count -eq 0) 'no links at cleanup'
        Remove-Item -LiteralPath $root -Force -Recurse
    }
    Assert-Trial ((Get-Digest $source) -eq $sourceHash -and (Get-Digest $archive) -eq $zipHash) 'unchanged inputs'
    Assert-Trial ((Get-Digest $remove) -eq $removeHash) 'unchanged uninstaller'
    Write-Output "PowerShell $($PSVersionTable.PSVersion) checks=$($trial.checks) install=$sourceHash uninstall=$removeHash"
}
