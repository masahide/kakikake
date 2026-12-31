# Kakikake 追加機能の確認手順

**Windows x64・ローカル NTFS・PowerShell 7 を使う手順です。** この例はファイルの書き換えや履歴整理を含むため、専用の作業フォルダと復元先を新しく作ります。原本と既存のバックアップは別に保管し、復元後の内容を照合してください。以前のバージョン rc3p2 の ZIP にこの追加機能はありません。

## 始める前に

| 操作 | 利用者が先に知っておくこと |
| --- | --- |
| 取り出し・復元・救出 | **平文**です。既存のファイルや空フォルダにも書き込みません。未使用の絶対パスを指定し、ほかの端末やサービスでも自動同期しない場所を選びます |
| バックアップ | 新しい暗号化フォルダと、その回だけの復元キーを作ります。復元キーを読める人は内容を復元できます。同期キーとは別物です |
| 履歴整理 | 古い本文を取り除くと、ここからは戻せません。**このPCの履歴データベースが以前のバージョンでは開けなくなります**。共有整理は保管先の一覧も変えるため、全端末に対応バージョンが必要です。停止中の端末にも次の接続で影響します |
| 配布停止・隔離 | 配布を止めても原本や過去の保存物は残ります。配布停止後のリネームを記録した端末、隔離を解除・破棄した端末の履歴データベースは以前のバージョンでは開けなくなります |

`--preview` だけでは整理や破棄は行いません。以前のバージョンでは対応後の履歴データベースが検証エラーになることがあります。**同じデータフォルダや同期先に以前のバージョンを混ぜず、エラーが出ても初期化し直さないでください。** 設定や利用範囲を変えずに一連の操作を終えられるよう、以下では同期先を登録しません。

## メモを作る

新しい PowerShell で、展開した `kakikake.exe` のあるフォルダを開きます。ビルドした場合は `$kk` にその実行ファイルの絶対パスを入れます。以下は同じウィンドウで順に実行してください。`$trial` を控えると作成した物の所在を確認できます。

`[Console]::OutputEncoding.CodePage` が `932` のとき、UTF-8 の日本語を直接 `ConvertFrom-Json` に渡すと失敗する場合があります。最初のブロックで定義する `Get-KakikakeJson` は、起動したコマンドの出力だけを UTF-8 で読みます。コンソールやプロファイルの設定は変えません。

```powershell
$kk = (Resolve-Path -LiteralPath .\kakikake.exe).Path
function Get-KakikakeJson {
    $start = [Diagnostics.ProcessStartInfo]::new($kk)
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false, $true)
    foreach ($part in $args) { $start.ArgumentList.Add([string]$part) }
    $start.ArgumentList.Add("--json")
    $process = [Diagnostics.Process]::Start($start)
    try {
        $raw = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw $raw }
        $raw | ConvertFrom-Json -ErrorAction Stop
    } finally {
        $process.Dispose()
    }
}
$trial = Join-Path ([IO.Path]::GetTempPath()) ("kk-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $trial -ErrorAction Stop | Out-Null
$env:KAKIKAKE_HOME = Join-Path $trial "管理"
$notes = Join-Path $trial "作業"
$trial
& $kk vault init $notes --device "試験A"
if ($LASTEXITCODE -ne 0) { throw "初期化を確認してください" }
$first = Get-KakikakeJson --vault $notes add --new "献立.md" "昨日の案はスープ"
if (!$first.ref) { throw "最初のバージョンの記録を確認してください" }
& $kk --vault $notes add --to $first.ref "今日の追記はパン"
& $kk --vault $notes scan
& $kk --vault $notes status --path "献立.md"
```

一行目だけを取り戻したいときは次を使います。元のメモには今日の追記が残ります。

```powershell
$one = Join-Path $trial "昨日.md"
& $kk --vault $notes restore $first.ref --to $one
Get-Content -LiteralPath $one -Encoding utf8
Get-Content -LiteralPath (Join-Path $notes "献立.md") -Encoding utf8
```

## 平文で取り出す

```powershell
$out = Join-Path $trial "取り出し"
$plan = Get-KakikakeJson --vault $notes vault export --to $out --history --preview
$plan | Select-Object to,include,complete,omissions,items | ConvertTo-Json -Depth 6
```

出力先と対象が想定どおりで、`complete` が `true` であることを確認してから次へ進みます。見送るときはここで終了できます。`--preview` を `--confirm <確認ID>` に置き換え、ほかの条件は同じにします。

```powershell
if (!$plan.complete -or !$plan.confirmation_id) { throw "不足と出力先を確認してください" }
& $kk --vault $notes vault export --to $out --history --confirm $plan.confirmation_id
if ($LASTEXITCODE -ne 0) { throw "出力結果を確認してください" }
Get-Content -LiteralPath (Join-Path $out "献立.md") -Encoding utf8
Get-Content -LiteralPath (Join-Path $out ".history/index.json") -Encoding utf8
```

- デフォルトでは現在のバージョンだけです。元の相対パスとバイト列を保ちます。`--history` を付けると過去のバージョンと出典を `.history/<バージョンID>/元のパス` と `.history/index.json` に残します。
- 平文の取り出しで通常削除した記録を含めるには `--deleted` が必要です。単独指定で削除直前のバージョン、`--history --deleted` で保持している履歴も含めます。元の現行ファイルとして復活させません。
- 競合したバージョンは各々を `.history` に分けて残し、不足を示します。非表示、隔離、配布停止、除外、未取得、整理済み、未記録の内容は通常の一括出力に混ぜません。添付は対応する画像・PDFが個別に記録されている場合だけです。画像内の文字や圧縮された中身までは検査できません。

## 暗号化して保存し、別の場所へ復元する

```powershell
$archive = Join-Path $trial "暗号化バックアップ"
$key = Join-Path $trial "今回の復元用.kr"
$copy = Join-Path $trial "復元"
$backup = Get-KakikakeJson --vault $notes backup create --to $archive --key-file $key --history --preview
$backup | Select-Object to,key_file,include,complete,omissions,items | ConvertTo-Json -Depth 6
```

`backup create --history` は通常削除前の保持中の履歴も含めます。過去の本文が必要ない場合は `--history` を外します。`--deleted` だけを加えると通常削除の直前分を含めます。収録範囲を確認してから実行してください。

```powershell
if (!$backup.complete -or !$backup.confirmation_id) { throw "対象と復元キーの保存先を確認してください" }
& $kk --vault $notes backup create --to $archive --key-file $key --history --confirm $backup.confirmation_id
if ($LASTEXITCODE -ne 0) { throw "作成結果を確認してください" }
& $kk backup verify --from $archive --key-file $key
if ($LASTEXITCODE -ne 0) { throw "この組み合わせでの復元は保留です" }
& $kk restore --from $archive --key-file $key --to $copy
if ($LASTEXITCODE -ne 0) { throw "復元結果を確認してください" }
$original = Get-FileHash -LiteralPath (Join-Path $notes "献立.md")
$restored = Get-FileHash -LiteralPath (Join-Path $copy "献立.md")
if ($original.Hash -ne $restored.Hash) { throw "内容が違います" }
"原本と復元したメモが一致しました"
```

復元しても自動で登録・同期しません。`backup verify` とバックアップからの復元では `--vault` を付けません。復元キー単独、バックアップ単独のどちらも復元できた証拠にはなりません。ここではテストファイルを同じ試験用親フォルダに置いています。実機の故障への備えにはなりません。

## 不足と中断の見分け方

| 結果 | 次の行動 |
| --- | --- |
| プレビューで `complete=false` | `omissions` の理由を確認します。`unrecorded`、`working_copy_missing`、`working_copy_unreadable`、`incomplete_scan` なら元のPCで保存先や権限を確認し、`scan`、`status`、再プレビューの順に進めます |
| 終了5 | 対象・設定・出力先が変わったか確認が必要です。古いIDを使い回さず確認し直します |
| 終了6 | 既存の場所は上書きしません。新しい名前に変更します。救出先が変わった場合も内容を照合し直します |
| 終了8 | 一部だけの結果です。`omissions` と復元時の `restored` を確認します。バックアップ本文の欠落・破損を検出した復元では出力先を作りません |
| 平文のフォルダに `.Kakikake-出力未完了.txt` がある | 作成途中です。確定済みの一部が読めても完全とは言えません。隔離の解除には使わず、原本と以前の復元キーを保持し、新しい場所でやり直します |
| 処理中に止まり、結果が分からない | 元の記録・出力・復元キーを残します。親にある `.kakikake-…tmp` は未完了の案内や暗号化した一時出力です。再試行後も残る場合があります。正式な保存先にはしないでください。バックアップは指定した本体と復元キーを組にして `backup verify` し、別の場所で復元して照合します。どちらかを確認できなければ、両方に新しい名前を指定して作り直します |

原本を読み取って照合した後に保存した分や、保存の前に消した入力は含まれません。フォルダ全体を同時に固定する機能はありません。出力中の編集を避け、直後にも `status --path` で確認してください。上書き復元、取り消し、日常環境への移行は今回の範囲外です。

## 隔離編集と履歴整理の判断

以下は各端末を同じ対応バージョンに更新した、別の新しい隔離試験で使う操作です。上のローカル試験では必要ありません。

- **配布停止**　`vault purge --file <バージョンID> --preview` はそのファイル全体の配布停止を示します。登録後も原本、履歴データベース、Git の過去のコミットやキャッシュ、GCS の旧世代や保持中のデータは残り得ます。`erased=false` は消去未完了です。返答がなければ `status` の `purges` と `erasure.reasons` を確かめ、`sync` で再照合します。
- **救出**　`status --json` の `quarantines` から対象を選び、`sync resolve <隔離ID> --preview` で端末、件数、時刻、大きさを確認します。`--defer` で保留できます。`sync resolve <隔離ID> --rescue <新規フォルダ> --preview` で確認後、同じ条件で確定すると、表示可能な記録を番号付きの平文で保存し、隔離を続けます。
- **解除・破棄**　救出物を開いて内容を確認し、`--release <救出先> --preview` で全件照合してから確定します。非表示分があれば救出後も解除できません。`--discard --preview` の確定はその隔離IDの非表示分を含む未送信本文を取り除きます。原本と配布停止は維持します。新しく保存した分は `scan` または `sync` で再び隔離されます。途中停止後は `status` で対象が残ったかを確かめます。
- **整理**　`vault prune --preview` で候補、原文の合計、影響先を見ます。同期時は `--shared` が必要です。同期先の一覧が変わると `shared_catalog_changed` で停止します。`sync` で新しい端末や処理済みのバージョンを取り込んでから、同じ日数で `vault prune --shared --preview` をやり直してください。テキストは更新・通常削除から180日、画像・PDFは30日で候補になります。同期時は後続のバージョンを保管先に保存した時刻から数え、未送信や未確認、保留中は外します。`--text-days` と `--attachment-days` は試験で日数を指定するオプションです。日数だけでは消しません。
- **容量**　`status --json` の `storage.local.used_bytes` は履歴データベースと補助ファイルのサイズ合計です。原本や Git キャッシュを含みません。`history_bytes` は表示できる以前のバージョンの原文量、`reclaimable_bytes` はデフォルト条件での候補の原文量です。実際に空く容量、同期先の容量は不明なら `null` です。`history_pruned` は整理済み、`not_downloaded` は未取得です。

試験専用の同期先から直接取り戻す構文は `restore --from cloud --git <ローカルbareの絶対パス> --key-file <同期キー> --to <新規フォルダ>` です。ローカル GCS エミュレーターは `--git` の代わりに `--gcs <URI> --gcs-emulator 127.0.0.1:<ポート>` を使います。送信前の編集は同期先にはありません。実クラウドを使う手順は含みません。

確認後はこの PowerShell を閉じます。データフォルダの指定はこのウィンドウのプロセス内だけです。試験用の原本、履歴データベース、復元キー、出力は `$trial` の下に残ります。
