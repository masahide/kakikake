# Windows での登録と同期の試験手順

初期の試用 ZIP と開発ビルドで使った PowerShell 7 の例です。普段の操作は [Kakikake の使い方](../../guide/README-ja.md)を参照してください。

## ローカルで試す

**最初のプレビューの記録**　`kakikake-rc3p2-windows-x64.zip` の `README-ja.md` には、メモの一行を上書きし、履歴から以前の原文を見つけ、最新バージョンに追記して停止する手順があります。Windows x64、ローカル NTFS、PowerShell 7 の環境で確認しました。当時の試用先やデータフォルダは新しいバージョンで再利用しないでください。

同梱手順では、試用ごとに原本とデータフォルダを通常の登録先から分けます。最初に表示される試用フォルダの絶対パスを控えてください。別の PowerShell で再開するときは、同じ `KAKIKAKE_HOME` と同じ作業フォルダを指定します。試用 ZIP の照合には[実行ファイルと ZIP の SHA-256](../live-validation.md#試用zipの検証)を使えます。

### ソースからビルドする場合

以下は開発時の確認例です。プレビューを確認するときは同梱の `README-ja.md` を使ってください。

PowerShell 7 でリポジトリのルートを開きます。[Rust とビルドツール](../build-ja.md#rustの開発環境)を用意し、次の例で実行ファイルを作ります。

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

## 追記を確認してから保存する

保存先にはデフォルトのメモ、`--new "相対パス"`、`--to <現在のバージョンID>` を指定できます。後から追記する場合は `log` や `search` で選んだバージョンIDを渡します。古いバージョン、編集中の別内容、同名の別ファイルには書きません。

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

応答を受け取れなかった場合は、同じPC、同じ Vault、同じ本文、同じ確認IDと `$request` で確定の行だけを再実行します。完了していれば同じバージョンIDを返します。依頼IDを省略して応答を失った場合は、追記し直す前に `status`、`log` と原本を確認してください。標準入力を使うと本文をプロセスの引数に含めずに済みます。PowerShell の文字列パイプが付ける末尾の改行も入力に含まれます。

## 別の端末と同期する

[同期の準備](../../guide/sync-ja.md#github-で同期する)を済ませます。外部に送らずに確認する場合は[ローカル Git](#ローカルでgitを試す)の指定を使ってください。試験対象の実行ファイルを `$kk` に設定し、各端末で `KAKIKAKE_HOME` に未使用の専用フォルダを指定します。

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

2台目で同期キーを受け取るために、本人専用の新しいフォルダを作る例です。既存のフォルダの権限は変更しません。PowerShell 7 で実行し、`$keyFile` が指す場所に同期キーを安全な経路で**コピー**します。コピー元の権限をそのまま引き継ぐ移動には注意してください。キーの内容を画面に出す必要はありません。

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

2台目にも実行ファイルを用意し、`$kk` と `$repo` を設定します。`$keyFile` はこのPCへ安全に移した同期キーの絶対パスです。最初は新しい作業フォルダを使います。

```powershell
$notes = Join-Path $HOME "Kakikake-Notebook"
& $kk vault join $notes --device "ノートPC" --git $repo --private --key-file $keyFile
$found = & $kk --vault $notes search "自宅からの一行" --json | ConvertFrom-Json
$found.items | Format-Table ref,path
```

返ってきた候補が目的のメモ1件であることを確認してから、追記して返します。履歴を調べる際は、`search --history` が同じ行に一致した連続するバージョンを1件にまとめることに注意してください。まとまりの最初のバージョンIDは `first_ref`、最後は `ref` です。すべてのバージョンは `log --file <バージョンID>` でたどれます。

```powershell
$source = $found.items[0].ref
$answer = & $kk --vault $notes add --to $source "外出先でも読めた" --json | ConvertFrom-Json
& $kk --vault $notes sync
& $kk --vault $notes status $answer.ref
& $kk --vault $notes watch start
```

1台目では `sync` の後に `search "外出先"` で探します。2台目でもう一度 `sync` すると、1台目からの受信確認を取り込めます。自動記録中はこの往復が定期的に行われます。

Kakikake が書くのは `refs/heads/kakikake-v1` です。直前に読み取った先頭と一致することを条件に更新します。[Git の条件付き push](https://git-scm.com/docs/git-push)が競合した場合は一覧を読み直します。Git の過去のコミットに残った暗号文は、新しい一覧から取り除いても残ります。

### ローカルでGitを試す

ネットワークに接続せず試すには、作業フォルダとデータフォルダの外で `git init --bare` により空の専用リポジトリを作ります。上の2つのコマンドで `--git` にその絶対パスを渡し、`--private` を省きます。1台のPCで両方を試す場合は異なる作業フォルダを使い、各コマンドに正しい `--vault` を付けます。端末をより厳密に分けるには、各 PowerShell の `KAKIKAKE_HOME` も分けてください。
