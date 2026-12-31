# 実ファイル版の使い方

**作業フォルダを登録すると、エディタで保存したメモを後から読み返せます。** Kakikake は作業フォルダと履歴をまとめて Vault と呼びます。ここでは Windows のローカル NTFS を使います。[新規ファイルの例](./first-use.md#実ファイルで履歴を確かめる)と[ファイルのコピーを取り込む例](./first-use.md#手元のファイルのコピーを登録する)は Mac と WSL Ubuntu でも試せます。

作業ファイルは平文で残ります。バックアップは別の場所に保管してください。旧版の台帳では[復元・隔離と整理](./live-maintenance.md)の一部の操作で旧版に戻れなくなります。Windows M3 では常駐中の保存が競合したため、Windows の常駐は [M4](./live-watch-windows.md) 以降で確認してください。[版別の検証結果](../development/current-iteration.md#いま決めていること)も参照できます。

[ローカルで試す](#ローカルで試す) ／ [GitHub](#githubで同期する) ／ [GCS](#gcsで同期する) ／ [追記](#追記を確認してから保存する) ／ [競合と保留](#競合と保留を解決する) ／ [検証結果](../development/live-validation.md)

## ローカルで試す

**初期試用版の記録**　`kakikake-rc3p2-windows-x64.zip` の `README-ja.md` には、メモの一行を上書きし、履歴から以前の原文を見つけ、最新版に追記して停止する手順があります。Windows x64、ローカル NTFS、PowerShell 7 の環境で確認しました。当時の試用先や管理領域は新しい版で再利用しないでください。

同梱手順では、試用ごとに原本と管理領域を通常の登録先から分けます。最初に表示される試用フォルダの絶対パスを控えてください。別の PowerShell で再開するときは、同じ `KAKIKAKE_HOME` と同じ作業フォルダを指定します。試用 ZIP の照合には[実行ファイルと ZIP の SHA-256](../development/live-validation.md#試用zipの検証)を使えます。

### ソースからビルドする場合

以下は開発時の確認例です。試用版を確認するときは同梱の `README-ja.md` を使ってください。

PowerShell 7 でリポジトリのルートを開きます。[Rust とビルドツール](../../README.md#rustの開発環境)を用意し、次の例で実行ファイルを作ります。

```powershell
cargo build --release --locked
$kk = (Resolve-Path .\target\release\kakikake.exe).Path
$trial = Join-Path ([IO.Path]::GetTempPath()) ("kk-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $trial -ErrorAction Stop | Out-Null
$env:KAKIKAKE_HOME = Join-Path $trial "管理"
$notes = Join-Path $trial "作業"
$trial
& $kk vault init $notes --device "自宅" --default "調査.md"
& $kk --vault $notes watch start
& $kk --vault $notes watch status
& $kk --vault $notes add "パンの名前が長いと値段が隠れる"
& $kk --vault $notes add "次は幅の狭い画面で試す"
& $kk --vault $notes log
```

`$notes` の中の `調査.md` を好きなエディタで開き、内容を編集して保存します。すぐに確かめるには次の操作を使います。

```powershell
& $kk --vault $notes scan
& $kk --vault $notes status --path "調査.md"
& $kk --vault $notes search "値段" --history
& $kk --vault $notes log today
& $kk --vault $notes watch stop
```

- `vault init` と `vault join` は初回だけ実行します。既存の対象ファイルがある場合、取り込みを許可するには `--include-existing` を付けます。同期先を指定すると、初回の取り込み直後から送受信します。
- 登録済みの Vault が一つなら `--vault $notes` を省けます。複数あれば選択が必要です。通常の管理領域は `%LOCALAPPDATA%\Kakikake\vaults-v1` です。分離して試すときは起動前に `KAKIKAKE_HOME` に専用ディレクトリの絶対パスを設定します。
- この例の登録はこのPC専用です。現段階では、同期先は作成時に選びます。登録後の接続先変更、管理領域の移動、元のフォルダの移動には対応していません。
- 版IDは32桁の小文字の16進数です。`log` や `search` の結果に表示されるIDをそのまま `show` に渡します。[実ファイルを使った例](./first-use.md#実ファイルで履歴を確かめる)も参照してください。

## 常駐中の記録

`watch start` は同じ Windows ユーザーでバックグラウンド起動し、最初の照合と受付準備ができてから応答します。次のログオンでの自動起動は登録しません。前景で実行する場合は `watch` を使い、別の端末から `watch stop` で終了できます。停止中も `scan`、`add`、`sync` を単発で使えます。

| 操作 | 内容 |
| --- | --- |
| `watch status` | 起動と停止を確認します。記録できなかったファイルや通信失敗は `status` で確認します |
| `watch logs`・`watch logs -f` | 開発版で[常駐の動作ログ](#常駐の動作ログ)を読み返す、または新しい行を追いかけます |
| `watch start --interval-ms 15000 --sync-interval-secs 30` | 通知を受けたときに加えて、既定で15秒ごとに全体を照合します。同期先があれば約30秒ごとに同期します |
| `scan` | 全体を読み直します。変更のない原本には新しい版を作りません |
| `watch stop` | 実行中の同期を待ち、停止直前の保存をもう一度確認して終了します。送信を急ぐ場合は先に `sync` を実行します |

**記録できるのは、安定して読み取れた保存結果です。** 未保存の入力、短時間に重なったすべての保存、常駐停止中の途中経過は取り戻せません。通知が続くときは最後の通知から70ミリ秒ほど待ち、最長1秒、または定期照合の時刻までで区切ります。既知のファイルの更新は対象を絞って読みます。作成、移動、削除、通知の欠落などは全件を確認します。監視開始に失敗した場合は最長1秒間隔の定期照合を続けます。

開発版の WSL Ubuntu と Mac では、更新直後に空だったファイルを更新から約70ミリ秒後に再確認します。書き込み中に変わっていればその回の記録を見送り、空のまま安定した版は記録します。外部のアプリが長時間書き込みを中断した場合など、すべての途中状態を見分けられるわけではありません。

[Windows M3](../development/live-maintenance-validation.md#windowsで保存が重なるとき) では読み取り中の書き込みや置換が拒否されることがありました。[Windows M4](../development/live-windows-watch-validation.md) は自動記録中に保存要求を受けると、読み取りを中止します。編集側が先に開いた場合も、安定した状態に戻ってから常駐が再確認します。別ファイルへの置換は同じ名前でも保留します。ほかのプロセスや `add`、復元、同期による書き込みとの競合は別です。保存に失敗したら編集内容を開いたまま常駐を停止し、まず別の安全な場所に内容を残してください。

対象は1ファイル16 MiBまでです。ファイル名、実体、全バイトを照合します。接合点やシンボリックリンクなどの再解析ポイント、ハードリンク、読み取り不能な項目は安全に確認できないため扱いません。列挙に失敗した回は欠けたファイルを削除扱いにしません。

- UTF-8 の `txt md markdown mdown org rst adoc text csv tsv log json yaml yml` は本文を読み、追記できます。既存のバイト列と BOM を残し、追記部分の改行を既存の CRLF または LF に合わせます。
- `png jpg jpeg gif webp bmp tiff tif pdf` は原本を版ごと記録し、同期します。名前で検索できます。画像内の文字や圧縮された PDF 本文は読めません。
- 先頭がドットのパス要素、`.git`、`.kakikake`、名前が `~` で始まるファイルや `~` で終わるファイルは記録対象外です。

### 常駐の動作ログ

**ソースからビルドした開発版の機能です。** 配布済みの preview.3 から導入した常駐には、過去の動作ログはありません。旧版の常駐が動いている場合は `watch stop` で止め、開発版の実行ファイルで `watch start` した後から記録されます。Vault の再初期化は不要です。

登録が一つなら、Windows、WSL、Mac で同じコマンドが使えます。登録が複数ある場合は `kakikake --vault <作業フォルダ> watch logs -f` のように選びます。各端末の `KAKIKAKE_HOME` は常駐起動時と同じ値にします。

| コマンド | 表示 |
| --- | --- |
| `kakikake watch logs` | 停止中も直近50件を古い順に表示 |
| `kakikake watch logs -n 200` | 直近200件。件数は0〜10,000件で指定 |
| `kakikake watch logs -f` | 直近50件を表示し、新しい行が届くたびに追記 |
| `kakikake watch logs -n 0 -f` | 起動後の新しい行だけを表示 |

`-n` は `--lines`、`-f` は `--follow` とも書けます。追従中に常駐を停止しても次の起動を待ち続けます。**Ctrl+C で追従表示だけを終了**できます。メモの版や本文は `kakikake log` と `show` で確認します。

照合の行には、起動時・変更通知・定期・同期前・停止時のどの照合で、新しく何件記録または保留したかが出ます。自動同期の行には送信・受信・反映・競合の件数が出ます。失敗時にはエラーコードと、再試行を予定している場合はその待ち時間が出ます。

たとえば Vim などで同名のファイルを置き換えた後に `identity_unknown` が出た場合、元の履歴に結び付けるか確認が必要です。**「自動同期完了　送信 0件」でも保留が残っている場合があります。** 編集した端末で `kakikake status` と `kakikake status --path test.txt` を確認してください。未解決の置き換えは次の照合でも表示されます。

- `--json` は `items` 配列に `seq`（この端末での通し番号）、`at`（表示する端末の時刻と時差）、`event`、件数などを返します。`-f --json` は1行につき1件の `items` を含む JSON を返します。
- 各 Vault の管理領域の `ledger.db` に、直近10,000件を専用の鍵 `watch.key` で暗号化して保持します。本文・ファイル名・端末名・接続先・認証情報は記録しません。ログとその鍵はこの端末に留まり、同期やメモのエクスポート・バックアップには含めません。
- ログを保存できなくても常駐は記録と同期を続けます。同じ常駐の実行中にログ保存が復旧すると、欠落件数を `log_gap` で知らせます。強制終了した場合は停止の行が残らないことがあります。

## 追記を確認してから保存する

保存先には既定のメモ、`--new "相対パス"`、`--to <現在の版ID>` を指定できます。後から追記する場合は `log` や `search` で選んだ版IDを渡します。古い版、編集中の別内容、同名の別ファイルには書きません。

```powershell
$created = & $kk --vault $notes add --new "作業/明日の確認.md" "狭い画面を用意" --json | ConvertFrom-Json
$id = $created.ref
$body = "幅を変えて、値段と数量を確認する"
$plan = $body | & $kk --vault $notes add --to $id --stdin --preview --json | ConvertFrom-Json
$plan | Format-List path,base_ref,diff,holds,sync_targets
```

内容と宛先を確認したら、同じ本文を渡して確定します。確認IDは5分間有効です。保存先、原文、既知の親や同期範囲が変わったときは、もう一度プレビューします。

```powershell
$request = [guid]::NewGuid().ToString("N")
$body | & $kk --vault $notes add --to $id --stdin --confirm $plan.confirmation_id --request-id $request --json
& $kk --vault $notes show $id --compare current
& $kk --vault $notes log --file $id
```

応答を受け取れなかった場合は、同じPC、同じ Vault、同じ本文、同じ確認IDと `$request` で確定の行だけを再実行します。完了していれば同じ版IDを返します。依頼IDを省略して応答を失った場合は、追記し直す前に `status`、`log` と原本を確認してください。標準入力を使うと本文をプロセスの引数に含めずに済みます。PowerShell の文字列パイプが付ける末尾の改行も入力に含まれます。

## 同期を使う前に

作業フォルダ、管理領域、同期先、復元用キーの控えは分けます。1台目の `--key-file` には、まだ存在しないファイル名を指定します。2台目の `--key-file` には、本人が安全に移した同じ控えを指定します。キーの文字列を直接渡す操作はありません。

**控えは秘密そのものです。** Vault の識別子と同期に使う鍵を含み、パスワードでは保護していません。作業フォルダ、Git、共有ストレージ、メールやチャットには入れず、本人だけが扱える別の安全な場所に保管します。例では動作確認用にホーム直下の新規ファイルを使います。移動先でも、所有者が自分で、自分だけにアクセスを許した通常ファイルが必要です。権限の広いファイル、リンク、既存の控えへの上書きは受け付けません。

実行用の鍵はPCごとに [Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) で保護します。管理領域の SQLite には暗号化した履歴と版ごとの本文を入れます。同期する本文と一覧も送信前に AES-256-GCM で暗号化します。ローカル管理用と共有用に別の鍵を使います。ファイルの大きさ、件数、通信やコミットの時刻などは保存先から分かり得ます。

**作業フォルダの原本はエディタで読める状態です。** 同じ Windows ユーザーの権限を持つツールからも読めます。既知の秘密鍵や認証情報のパターンを検出した版は通常の表示・検索・送信から外しますが、未知の形式や画像内の文字を漏れなく検出する機能はありません。[原本と認証情報の扱い](../design/secret-access.md)も確認してください。

## GitHubで同期する

本人が管理する空の非公開リポジトリを一つ用意し、共同作業者と外部連携を確認します。ソースコードを置くリポジトリとは分けます。`--private` は利用者が公開範囲を確認したことを表す指定です。Kakikake はリポジトリの作成、公開範囲の変更や自動判定をしません。

**管理領域には短いパスを選びます。** ソースからビルドした修正版は、Windows で Kakikake が起動する Git にだけ `core.longpaths=true` を指定します。利用者の Git 設定を変える必要はありません。台帳の初期化には一時ファイルの名前まで収まる長さが必要です。通常のドライブ表記で `KAKIKAKE_HOME` を指定する場合は、絶対パスを166文字以内に収めてください（UTF-16 で数え、絵文字などは2文字分になる場合があります）。

ローカルの bare Git で、登録後の `cache.git` が205・239・251文字の場所に参加できました。252・260・340文字の例は、[登録前に停止します](#困ったとき)。[修正前の試用 ZIP](../development/live-validation.md#ローカルgitの並列試験) では、引き続き `$trial` の絶対パスを90文字以内に収めるのが目安です。

事前に Git for Windows から接続できるようにします。HTTPS は既定で Git Credential Manager を使います。GitHub CLI で認証済みなら、開始前に各PCで `$env:KAKIKAKE_GIT_AUTH = "gh"` を設定すると、その認証を使えます。SSH は登録済みのホスト鍵と非対話で使える鍵が必要です。認証情報をURLに含めないでください。[対応URLと認証](../design/github-storage.md#urlと認証)も参照できます。

### 1台目

`$kk` はビルドした実行ファイルです。リポジトリのURLを本人のものに置き換えます。

```powershell
$repo = "https://github.com/OWNER/PRIVATE-VAULT.git"
$notes = Join-Path $HOME "Kakikake-Home"
$keyFile = Join-Path $HOME "Kakikake-Home.recovery"
& $kk vault init $notes --device "自宅" --git $repo --private --key-file $keyFile
& $kk --vault $notes add --new "仕事/確認.md" "自宅からの一行"
& $kk --vault $notes sync
& $kk --vault $notes watch start
```

### 2台目

2台目で控えを受け取るために、本人専用の新しいフォルダを作る例です。既存のフォルダの権限は変更しません。PowerShell 7 で実行し、`$keyFile` が指す場所に控えを安全な経路で**コピー**します。コピー元の権限をそのまま引き継ぐ移動には注意してください。鍵の内容を画面に出す必要はありません。

```powershell
$folder = [System.IO.DirectoryInfo]::new((Join-Path $HOME ("KakikakeKey-" + [guid]::NewGuid().ToString("N"))))
$me = [System.Security.Principal.WindowsIdentity]::GetCurrent().User
$acl = [System.Security.AccessControl.DirectorySecurity]::new()
$acl.SetOwner($me)
$acl.SetAccessRuleProtection($true, $false)
$entry = [System.Security.AccessControl.FileSystemAccessRule]::new($me,"FullControl","ContainerInherit,ObjectInherit","None","Allow")
$acl.AddAccessRule($entry)
[System.IO.FileSystemAclExtensions]::Create($folder, $acl)
$keyFile = Join-Path $folder.FullName "Kakikake-Home.recovery"
```

2台目にも実行ファイルを用意し、`$kk` と `$repo` を設定します。`$keyFile` はこのPCへ安全に移した控えの絶対パスです。最初は新しい作業フォルダを使います。

```powershell
$notes = Join-Path $HOME "Kakikake-Notebook"
& $kk vault join $notes --device "ノートPC" --git $repo --private --key-file $keyFile
$found = & $kk --vault $notes search "自宅からの一行" --json | ConvertFrom-Json
$found.items | Format-Table ref,path
```

返ってきた候補が目的のメモ1件であることを確認してから、追記して返します。履歴を調べる際は、`search --history` が同じ行に一致した連続する版を1件にまとめることに注意してください。まとまりの最初の版IDは `first_ref`、最後は `ref` です。すべての版は `log --file <版ID>` でたどれます。

```powershell
$source = $found.items[0].ref
$answer = & $kk --vault $notes add --to $source "外出先でも読めた" --json | ConvertFrom-Json
& $kk --vault $notes sync
& $kk --vault $notes status $answer.ref
& $kk --vault $notes watch start
```

1台目では `sync` の後に `search "外出先"` で探します。2台目でもう一度 `sync` すると、1台目からの受信確認を取り込めます。常駐中はこの往復が定期的に行われます。

Kakikake が書くのは `refs/heads/kakikake-v1` です。直前に読み取った先頭と一致することを条件に更新します。[Git の条件付き push](https://git-scm.com/docs/git-push)が競合した場合は一覧を読み直します。Git の過去のコミットに残った暗号文は、新しい一覧から取り除いても残ります。

### ローカルでGitを試す

ネットワークに接続せず試すには、作業フォルダと管理領域の外で `git init --bare` により空の専用リポジトリを作ります。上の2つのコマンドで `--git` にその絶対パスを渡し、`--private` を省きます。1台のPCで両方を試す場合は異なる作業フォルダを使い、各コマンドに正しい `--vault` を付けます。端末をより厳密に分けるには、各 PowerShell の `KAKIKAKE_HOME` も分けてください。

## GCSで同期する

Google Cloud Storage の非公開バケットに Vault 専用の空のプレフィックスを用意します。バケットのルートや既存のデータと混在させず、末尾のスラッシュは省きます。作成や権限設定は自動で行いません。初期化時には専用プレフィックス内の一覧、同期にはオブジェクトの取得・作成・更新と不要な予約の削除が必要です。各PCで Google Cloud CLI と [Application Default Credentials](https://docs.cloud.google.com/sdk/gcloud/reference/auth/application-default/print-access-token) を用意します。

```powershell
$store = "gs://your-bucket/kakikake-notes"
# 1台目で新規作成
& $kk vault init $notes --device "自宅" --gcs $store --key-file $keyFile
# 2台目で同じ保存先と控えを使って参加
& $kk vault join $notes --device "ノートPC" --gcs $store --key-file $keyFile
```

以後の操作は Git と共通です。空のオブジェクトを予約し、[世代を条件に](https://docs.cloud.google.com/storage/docs/request-preconditions)暗号文と一覧を更新します。実際の GCS への接続は未検証です。`--gcs-emulator 127.0.0.1:<ポート>` は認証情報を送らないローカル試験用です。

## どこまで届いたかを確かめる

| コマンド | 確認すること |
| --- | --- |
| `status --path "仕事/確認.md"` | いまディスクにある内容と、記録した版が同じか |
| `status <版ID>` | その版の記録・送信、各端末による受信確認。作業中の内容は再照合しません |
| `status` | 同期の停止理由、未送信、未取得、判定保留、競合、配布停止と次の操作 |
| `sync` | 今すぐ照合して送受信します。受信した原文を台帳から読み戻してから受信を通知します |
| `sync pause` ／ `sync resume` | 送受信だけを止める、または再開します。手元の記録は続きます |

クラウドで保存を確認した `sent`、相手の台帳に届いた `received`、相手の作業ファイルにも反映された状態には時間差があります。保存や同期に成功しても、相手側の原本に別の編集があれば自動で上書きしません。別のPCで作業を始める前に、そのPCで `status --path` を確認してください。

### 同期範囲を変える

`--exclude` は相対パスのファイル、またはフォルダ全体をこのPCの同期から外します。初期設定時から指定できます。除外中の手元の記録は残ります。送信済みの版や取得済みの原文は消えません。Git では取得時に暗号文がローカルキャッシュに入る場合があります。未取得の除外版は原文を履歴に取り込まず、受信確認も送りません。除外版を親に持つ未取得の子は、その親を取得できるまで保留します。

次の例では `個人用` というフォルダを除外します。提案を確認した後に確定の行を実行します。

```powershell
$edit = & $kk --vault $notes vault scope --exclude "個人用" --preview --json | ConvertFrom-Json
$edit.excluded
& $kk --vault $notes vault scope --exclude "個人用" --confirm $edit.confirmation_id
```

- 対象に戻す場合は両方の `--exclude` を `--include` に置き換えます。設定が変わらない場合、確認IDは発行されません。
- 除外中の未送信の版は、設定を戻しただけでは送信しません。現在の版を個別に送る場合は、`vault scope --send-current <版ID> --preview` で確認し、同じ指定で `--confirm <確認ID>` に置き換えて確定してから `sync` します。未確認の置換や競合、検出による保留を解除する機能はありません。
- 同じファイルを除外中に改名した場合や、いったん編集してから除外した旧稿と同じ全文に戻した場合も、未送信だったその内容は自動で送りません。取り下げた候補や未完了の書き込みを同じ実体のまま別名で再発見したときも、最初の記録はこのPCに残します。
- 対象に戻した後で**別の内容に編集すると、新しい版の全文**が同期されます。以前の版にあった内容も、現在の原本に残っていれば含まれます。別ファイルとして新たにコピーした場合も、新しいファイルの場所で同期範囲を判定します。
- 既定の追記先は `vault scope --default "調査.md" --preview` と `--confirm` で変更できます。

## 競合と保留を解決する

`status --json` の `holds[].hold_id` または `conflicts[].conflict_id` が対象のファイルIDです。`show` や `add --to` で使う版IDとは異なります。必要なら先に原本を同期範囲外に保全してください。

1. `status` で理由を読み、`show <版ID>` や `show <版ID> --compare <別の版ID>` で判断の材料を確認します。
2. `sync resolve <ファイルID> <選択肢> --preview` で対象と件数を確認します。変更をやめるならここで終了します。
3. `--preview` を `--confirm <確認ID>` に置き換え、同じ選択肢で確定します。`--stdin` を使った場合は同じ本文も渡します。`sync` の後に、関係するPCで `status` を確認します。

| 状況 | 選択肢 |
| --- | --- |
| 同じ親から異なる編集が届いた | `--use <現在の版ID>` で採用する版を選ぶか、`--stdin` に統合した全文を渡します。原本を残す場合は `--keep-local` を選びます |
| 別IDが同じ名前を使用している | 未反映の方を `--as "仕事/確認2.md"` で空いている別名に保存します。すでに両方のPCにそれぞれの原本がある場合は、片方のPCで改名して再照合します |
| 同じ名前の別の実体に置換された | エディタの保存でも発生します。同じファイルの続きなら `--same`、別のファイルなら `--separate` を使います。プレビューの候補件数すべてが順に履歴に入り、保護対象外の版は同期対象になります |
| 別のPCで原本を移動した（`remote_move`） | `log` と `show` で移動先と内容を確認します。移動に合わせるなら空いている同じ相対パスにこのPCの原本を移し、`scan`、`sync` の順に実行します。内容が違うと競合が残るので、両方の版を見てから `--use` などで選びます |
| 名前と実体が異なるファイルに一致する | 原本の位置と名前を確認し、別々の名前で保全した後、`scan` します |
| 原本が見当たらない | 本人が意図した削除なら `--delete` で履歴に記録します。相手の原本は自動で消しません。手元に原本があり、それを残すときは `--keep-local` で判断します |
| 書き込み途中で停止した | 同じ実体と保存結果が完全に一致した場合は、履歴だけを確定します。不明なら追記を繰り返さず、手元の内容を確かめて `--keep-local` を選びます。原本がない未完了の操作や消失した置換候補は `--cancel` で取り下げられます |

`vault purge --file <版ID>` は、そのファイルの全版について**配布停止**を登録する操作です。`--preview` の後、同じ指定で `--confirm` が必要です。登録結果が未確認なら `sync` で確認します。作業中の原本、各PCの記録、Git の過去のコミットや GCS の旧世代をすべて消す機能はありません。結果の `erased` は `false` です。 別のPCに未取得の版があれば、先に同期して対象を確認します。

配布停止を受け取ったPCに未送信の版や保留中の変更があれば、`status --json` の `quarantines` で隔離ID、端末、理由を確認できます。通常の履歴や再送の対象から外れます。残っている原本を同期範囲外に保全します。試用 ZIP rc3p2 には隔離した履歴の個別救出や破棄がありません。開発版では[別の隔離試験での救出・解除](./live-maintenance.md#隔離編集と履歴整理の判断)を確認できます。

## 困ったとき

- `watch stop --json` で `running: false` でも `final_scan_complete: false` なら、ファイルを閉じて `scan` を実行します。起動途中に停止が競合した場合は `watch status` で確認し、再度 `watch stop` します。作業フォルダが移動されたときは登録時のパスで停止できます。
- 初期同期が `sync_unavailable` で止まったら、認証と接続を確認します。登録済みなら、同じ管理領域と作業フォルダを指定し、修正版で `& $kk --vault $notes vault retry` を実行します。参加済みの端末では `status` で未送信分を確認してから `sync` を使います。
- `vault init` や `vault join` で「管理領域のパスが長すぎる」と表示された場合（終了1、`io_error`、`error.reason` が `management_path_too_long`）、今回の操作では登録も控え・作業フォルダの作成もしていません。元の管理領域・原本・控えを移動、削除、上書きせずに残してください。未送信の編集は別の管理領域には引き継がれません。元の端末で `status` を確認し、原本と変更内容を先に保全します。
  - 別の PowerShell で、作業フォルダや控えと重ならない短い専用の絶対パスを `$env:KAKIKAKE_HOME` に指定します。初めて作る場合だけ `vault init` を再実行します。既存の同期先に参加する場合は、同じ同期先と控え、空の作業フォルダで `vault join` を再実行します。
  - 旧版の失敗で控えや管理領域が残っている場合は、登録の有無と控えの対応を確認します。不明なまま別の鍵で初期化し直さないでください。ほかの `io_error` では保存先の存在や権限も確認してください。
- `--json` はコマンドの前後に付けられます。終了0でも `holds` や `conflicts` は確認してください。終了1は入出力・処理中・書き込み未確認、2は指定不正、3は版不在・未取得、4は保護・検証失敗、5は入力・確認不足、6は版の変化・競合、7は同期停止・接続問題、8は一部を確認できなかった場合です。終了8では読めた分の結果を残します。
- 試用 ZIP rc3p2 では容量の見積もり、相手の最新の同期範囲の照会、一括復元・エクスポート、保持期間による整理、完全消去には対応していません。開発版でも物理的に空く容量や完全消去を保証できません。台帳や履歴の手作業での書き換えは避けてください。
