# Windows で保存した続きを自動記録する

**M4 の試験手順です。** Windows x64 のローカル NTFS と PowerShell 7 を使います。書いた一行と追記した二行が、手動で記録し直さずに別々に読めるか確かめます。

- 新しい作業フォルダにメモを1件作ります。一時フォルダが自動同期の対象なら実行しないでください。メモは平文で残ります。
- 使っている仕事のフォルダ、過去の試用先、他のバージョンの履歴データベースは開きません。同期先の登録、起動時の自動記録の設定、インストールは不要です。
- この手順は同じファイルへの書き込みと追記だけを試します。別のアプリから同時に書き込むこと、`add`、同期、整理、復元の併用は対象外です。以前のバージョンに戻せなくなる履歴整理や隔離の確定は行いません。

## 1. 試験場所を作る

ZIP を新しい場所に展開し、`kakikake.exe` のあるフォルダで新しい PowerShell 7 を開きます。以下は同じウィンドウで、ブロック単位に順に実行します。表示された `$trial` の場所を控えてください。コマンドの出力だけを UTF-8 で読み、データフォルダはこの手順で起動するプロセスにだけ渡します。

```powershell
$kk = (Resolve-Path -LiteralPath .\kakikake.exe -ErrorAction Stop).Path
$trial = Join-Path ([IO.Path]::GetTempPath()) ("kk-watch-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $trial -ErrorAction Stop | Out-Null
$notes = Join-Path $trial "作業"
$memo = Join-Path $notes "散歩.md"
$trial
function Invoke-KakikakeTrial {
    $start = [Diagnostics.ProcessStartInfo]::new($kk)
    $start.UseShellExecute = $false
    $start.Environment["KAKIKAKE_HOME"] = Join-Path $trial "管理"
    $start.RedirectStandardOutput = $true
    $start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false, $true)
    foreach ($part in $args) { $start.ArgumentList.Add([string]$part) }
    $start.ArgumentList.Add("--json")
    $process = [Diagnostics.Process]::Start($start)
    try {
        $raw = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw "終了 $($process.ExitCode) $raw" }
        $raw | ConvertFrom-Json -ErrorAction Stop
    } finally {
        $process.Dispose()
    }
}
function Wait-KakikakeRecord {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $report = Invoke-KakikakeTrial --vault $notes status --path "散歩.md"
        if ($report.working_copy.state -eq "matched" -and
            $report.working_copy.last_recorded_ref -and $report.coverage.issues.Count -eq 0) {
            return $report.working_copy.last_recorded_ref
        }
        Start-Sleep -Milliseconds 250
    } while ($timer.Elapsed.TotalSeconds -lt 45)
    throw "45秒以内に一致を確認できませんでした。原本を残してください"
}
Invoke-KakikakeTrial vault init $notes --device "試験端末" | Out-Null
```

## 2. 2回保存して、自動記録を止める

次のブロックは1回だけ実行します。保存するたびに、このPCの記録と原本が一致するのを待ちます。待っている間に再保存や `scan` は行いません。途中で止まっても、まず下の「困ったとき」を確認してください。

```powershell
if (Test-Path -LiteralPath $memo) { throw "前の試験場所を再使用しないでください" }
try {
    $started = Invoke-KakikakeTrial --vault $notes watch start
    if (!$started.running) { throw "自動記録の開始を確認できません" }
    [IO.File]::WriteAllText($memo, "川沿いを歩いた")
    $first = Wait-KakikakeRecord
    [IO.File]::AppendAllText($memo, "`n橋のそばで白い鳥を見た")
    $last = Wait-KakikakeRecord
    if (!$first -or !$last -or $first -eq $last) { throw "履歴を2件確認できません" }
} finally {
    $stopped = Invoke-KakikakeTrial --vault $notes watch stop
    $stopped | Select-Object running,final_scan_complete
}
```

`running` が `False`、`final_scan_complete` が `True` なら、停止時に確認できなかった変更はありません。どちらかが違う場合、またはエラーがあった場合は先へ進みません。

## 3. 追記前と追記後を読み分ける

```powershell
$watch = Invoke-KakikakeTrial --vault $notes watch status
if ($watch.running -ne $false -or !$stopped.final_scan_complete) { throw "停止状態を確認してください" }
$before = (Invoke-KakikakeTrial --vault $notes show $first).items[0].text
$after = (Invoke-KakikakeTrial --vault $notes show $last).items[0].text
if ($before -cne "川沿いを歩いた" -or $after -cne "川沿いを歩いた`n橋のそばで白い鳥を見た" -or
    $after -cne [IO.File]::ReadAllText($memo)) { throw "原本と記録を確認してください" }
"追記前"
$before
"追記後"
$after
"自動記録は停止し、最後の記録と原本が一致しました"
```

一行の記録と二行の記録が出れば完了です。PowerShell を閉じます。原本とデータフォルダは `$trial` の下に残ります。一時フォルダは消えることがあり、別のPCで読み出せるコピーにはなりません。

## 困ったとき

| 状況 | 対応 |
| --- | --- |
| 保存側でエラー | 変更を開いたままにして、エラーを控えます。`Invoke-KakikakeTrial --vault $notes watch stop` で止めます。開いている内容を別名で安全な場所に残してください。Kakikake は保存できなかった入力を回収できません |
| 一時的に読み取れない、終了8、`unreadable` | 編集側が書き込みを終えてファイルを閉じるまでは未確認です。自動記録中はファイルが閉じられると再スキャンします。停止した場合は原本を残し、読み取れる状態になってから `Invoke-KakikakeTrial --vault $notes scan` と `Invoke-KakikakeTrial --vault $notes status --path "散歩.md"` で確認します |
| `identity_unknown` | 置き換え前のファイルと新しい原本を両方残し、`Invoke-KakikakeTrial --vault $notes status` で理由と次の操作を確認します。開発ビルドでは[置換保存を同じ文書の変更として記録](../../guide/sync.md#同名ファイルの置き換えと競合)しますが、保留を設定した場所や監視の空白などで判断できない場合は確認を待ちます |
| 停止が不明、`final_scan_complete` が `False` | `Invoke-KakikakeTrial --vault $notes watch status` で確認し、実行中なら `Invoke-KakikakeTrial --vault $notes watch stop` を使います。最後の照合が未完了なら、上の停止後の手順で再確認します。端末を閉じるだけでは自動記録の停止を確認できません |

短時間に書き換えられたすべての中間状態を残す機能はありません。確認できるのはファイルを安定して読み取れた時点の内容です。アプリが複数回に分けてファイルを閉じる場合、どこまでが一度の保存かを判別できません。
