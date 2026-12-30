# PowerShell 7 on Windows. Uses only newly generated, disposable inputs.
$ErrorActionPreference = "Stop"
if (-not $IsWindows) { throw "Windows required" }

function Test-KakikakeKeyStorage {
    $key = [Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
    $scope = [Security.Cryptography.DataProtectionScope]::CurrentUser
    $sealed = [Security.Cryptography.ProtectedData]::Protect($key, $null, $scope)
    $again = [Security.Cryptography.ProtectedData]::Unprotect($sealed, $null, $scope)
    if (-not [Security.Cryptography.CryptographicOperations]::FixedTimeEquals($key, $again)) {
        throw "DPAPI round trip failed"
    }
    Write-Output "DPAPI CurrentUser round trip passed"
}

function Test-KakikakeSaveNotifications {
    param([string]$Scenario)
    $dir = [IO.Directory]::CreateTempSubdirectory("kakikake-watch-")
    $file = Join-Path $dir.FullName "memo.md"
    $draft = Join-Path $dir.FullName "draft.tmp"
    $watcher = [IO.FileSystemWatcher]::new($dir.FullName)
    $prefix = "watch-" + [Guid]::NewGuid().ToString("N")
    $registered = @()
    try {
        [IO.File]::WriteAllText($file, "initial")
        $watcher.NotifyFilter = [IO.NotifyFilters]::FileName -bor [IO.NotifyFilters]::LastWrite
        foreach ($kind in "Changed", "Created", "Deleted", "Renamed", "Error") {
            $source = $prefix + $kind
            Register-ObjectEvent -InputObject $watcher -EventName $kind -SourceIdentifier $source
            $registered += $source
        }
        $watcher.EnableRaisingEvents = $true
        if ($Scenario -eq "burst") {
            [IO.File]::WriteAllText($file, "r2")
            [IO.File]::WriteAllText($file, "review")
        } else {
            [IO.File]::WriteAllText($draft, "review")
            if ($Scenario -eq "recreate") { [IO.File]::Delete($file) }
            [IO.File]::Move($draft, $file, $true)
        }
        # Delay the consumer deliberately. Event counts and grouping are observations only.
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 50
            $events = @(Get-Event | Where-Object { $_.SourceIdentifier -in $registered })
        } until (($events.Count -gt 0 -and $timer.ElapsedMilliseconds -gt 350) -or
                 $timer.ElapsedMilliseconds -gt 3000)
        $watcher.EnableRaisingEvents = $false
        if ($events.Count -eq 0) { throw "No watcher events" }
        $actions = foreach ($eventRecord in $events) {
            $change = $eventRecord.SourceEventArgs
            if ($eventRecord.SourceIdentifier -eq ($prefix + "Error")) { throw "Watcher error" }
            if ($change.ChangeType -eq "Renamed") {
                "Renamed " + $change.OldName + " -> " + $change.Name
            } else {
                $change.ChangeType.ToString() + " " + $change.Name
            }
        }
        $observed = [IO.File]::ReadAllText($file)
        if ($observed -ne "review") { throw "Unexpected file content" }
        [pscustomobject]@{scenario=$Scenario; events=$actions; observed=$observed} |
            ConvertTo-Json -Compress
    } finally {
        $watcher.Dispose()
        foreach ($source in $registered) {
            Unregister-Event -SourceIdentifier $source
            Remove-Event -SourceIdentifier $source -ErrorAction SilentlyContinue
        }
        foreach ($scratch in $draft, $file) {
            if ([IO.File]::Exists($scratch)) { Remove-Item -LiteralPath $scratch -Force }
        }
        [IO.Directory]::Delete($dir.FullName, $false)
    }
}

Test-KakikakeKeyStorage
foreach ($scenario in "burst", "replace", "recreate") {
    Test-KakikakeSaveNotifications -Scenario $scenario
}
