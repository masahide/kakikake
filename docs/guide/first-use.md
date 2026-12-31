# Kakikake を初めて使う

ファイルを保存して上書きし、消えた一行を履歴から開きます。新規ファイルで動作を確認する方法と、普段使っているファイルのコピーを取り込む方法を選べます。どちらもローカルで完結し、外部に送信しません。

[導入と起動確認](#導入と起動確認) ／ [新しいファイルで試す](#実ファイルで履歴を確かめる) ／ [コピーを登録する](#手元のファイルのコピーを登録する) ／ [取り除く](#取り除く)

## 先に確認すること

導入スクリプトは現在、どの環境でも [Kakikake v0.1.0-preview.1](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.1) を取得し、既定の導入先を本人用の PATH に追加します。**従来の1行で導入済みなら、新しい導入の1行をもう一度実行するだけです。** 先に撤去する必要はありません。Rust、管理者権限、GitHub へのログインは不要です。

| 確認した環境 | 試用版と取得するファイル | 必要なもの |
| --- | --- | --- |
| Windows x64、ローカル NTFS | M4　`kakikake-v0.1.0-preview.1-windows-x64.zip` | 導入・起動確認・撤去は64ビットの Windows PowerShell 5.1 または PowerShell 7。実ファイルの保存例には PowerShell 7 が必要です。スクリプトや実行物が止められたら、保護設定を変更せず中止します |
| WSL Ubuntu 24.04 x86_64 | M3　`kakikake-v0.1.0-preview.1-ubuntu-x86_64.tar.gz` | Linux 側のローカル領域、glibc 2.39 以上、bash または zsh、curl・tar・sha256sum。`/mnt/c` 等の共有ドライブは対象外です |
| macOS 27.2、Apple Silicon | M3　`kakikake-v0.1.0-preview.1-macos-arm64.tar.gz` | arm64 の bash または zsh、curl・tar・shasum。配布用の署名・公証はしていません。OS が拒否したら保護を解除せずに中止します |

- コマンドは取得したスクリプトを実行します。Mac・Linux は GitHub の `main` にある [install.sh](../../install.sh) と [uninstall.sh](../../uninstall.sh) を直接読みます。今後の更新も同じ URL に反映されます。Windows は [v0.1.0-preview.3 の公開ファイル](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.3)を使います。実行前に取得元と内容を確認してください。
- 以下は新しいターミナルで、`KAKIKAKE_INSTALL_DIR` と `KAKIKAKE_INSTALL_ARCHIVE` を設定していない場合の案内です。ユーザー自身が管理するローカルの場所で使います。対象のフォルダは移動せず、リンクや自動同期の対象を避けてください。
- Mac・Ubuntu の撤去には `lsof` が必要です。`command -v lsof` で確認できます。以前の版IDを取り出す例では別途 Python 3 を使います。2つの試験場所で往復する応用例だけ Git を使います。

## 導入と起動確認

**Windows x64** の64ビット版 PowerShell で実行します。`irm` と `iex` は `Invoke-RestMethod` と `Invoke-Expression` の短縮形です。5.1 でも使えるよう `-UseBasicParsing` を残しています。`OSArchitecture` のエラーで止まった場合もこの行で再試行できます。

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/install.ps1 | iex
```

成功したら現在の PowerShell から使えます。既に開いていた別の端末に反映されない場合は、ターミナルアプリを終了して開き直します。実行ポリシーや PowerShell のプロファイルは変更しません。

**Mac・Linux** の bash または zsh で実行します。

```sh
curl -qfsS https://raw.githubusercontent.com/masahide/kakikake/main/install.sh | sh
```

`Installed Kakikake` または `already installed` と表示されたら、新しいターミナルを開くか、今の端末で次の1行を実行します。`curl | sh` で動く子プロセスからは、元のシェルの PATH を変えられないためです。

```sh
. "$HOME/.kakikake-preview/env"
```

**どの環境でも**、導入の成功とコマンドの場所を確認してから、任意のフォルダで次の1行を試します。エラーや同名の別コマンドがある場合は先に下の案内を確認してください。

```sh
kakikake --help
```

使い方が表示されれば起動確認は完了です。記録はまだ始まりません。公開済みの本体と開発版ではヘルプの表示が異なります。開発版では `kakikake watch --help` のようにコマンド別の説明を開けます。

### どこに何が入るか

| 環境 | 本体と同梱手順 | PATH に加える場所 |
| --- | --- | --- |
| Windows | `$env:LOCALAPPDATA\KakikakePreview\v0.1.0-preview.1` | `$env:LOCALAPPDATA\KakikakePreview\bin` |
| Mac・Ubuntu | `$HOME/.kakikake-preview/v0.1.0-preview.1` | `$HOME/.kakikake-preview/bin` |

- 版別フォルダには実行物、`README-ja.md`、第三者表示 `THIRD-PARTY-NOTICES.txt`、この場所に導入したことを示す印の計4点が入ります。取得したアーカイブと展開ファイルの SHA-256 を照合します。手動展開したものは印がなく自動撤去できません。
- PATH に加えるのは版名を含まない本人専用の `bin` です。再実行で同じ場所を重ねて登録せず、版ごとに設定し直す必要はありません。Windows はコマンド用の `kakikake.exe` と印を置き、ユーザーの環境変数と現在の PowerShell に反映します。
- Mac・Ubuntu では、初回の `$SHELL` に応じて `.kakikake-preview/env` を読む1行を追加します。bash は `.bashrc` と、`.bash_profile`、`.bash_login`、`.profile` の順に最初にある1つ（なければ `.profile`）、zsh は `.zshrc` が対象です。設定の場所を変更した zsh は対象外です。起動設定を読み込まない端末や別のシェルでは、上の `env` の1行を使ってください。
- 見つからない場合は Windows で `Get-Command kakikake -All`、Mac・Ubuntu で `type -a kakikake` を確認します。同名の別のコマンドが先に表示される場合はそのまま実行せず、上表の本体の場所を確認します。既存の設定や他のコマンドを消す必要はありません。

### 別の場所に導入済みの場合

`KAKIKAKE_INSTALL_DIR` で指定した独立のフォルダには、従来の4点だけを置きます。**別指定先の再導入・撤去で PATH は変わりません。** 導入時と同じ絶対パスをその変数に指定したまま、Windows では `& "$env:KAKIKAKE_INSTALL_DIR\kakikake.exe" --help`、Mac・Ubuntu では `"$KAKIKAKE_INSTALL_DIR/kakikake" --help` で確認できます。

自動設定を使うには、**導入先を指定していない新しい端末**で上の導入手順を実行します。既定先に別途導入され、元のフォルダや記録は移動しません。元の導入を取り除きたいときだけ、元の指定で撤去手順を使います。

## 実ファイルで履歴を確かめる

新しい一時フォルダの中に作業ファイルと専用の管理領域を作ります。最初のメモを書いてから登録するので `--include-existing` を付けます。次に同じファイルを上書きして `scan` で変更を記録します。常駐や外部への同期は行いません。

どちらの例も、最後に `2  集合は北口` と表示されれば成功です。現在のファイルの2行目は「集合は南口」のままです。作業ファイルは平文で残ります。試験場所は画面に表示されます。自動同期されないローカルの一時領域を使ってください。

### Windows

新しい PowerShell 7 で、ブロック全体を実行します。`$kk` に開発版の実行ファイルの絶対パスを指定しても試せます。

```powershell
$kk = (Get-Command kakikake -CommandType Application -ErrorAction Stop).Source
$trial = Join-Path ([IO.Path]::GetTempPath()) ("kk-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $trial -ErrorAction Stop | Out-Null
$trial
$notes = Join-Path $trial "notes"
New-Item -ItemType Directory -Path $notes -ErrorAction Stop | Out-Null
$file = Join-Path $notes "plan.txt"
$previous = $env:KAKIKAKE_HOME
try {
    $env:KAKIKAKE_HOME = Join-Path $trial "history"
    [IO.File]::WriteAllLines($file, [string[]]@("予定", "集合は北口"))
    & $kk vault init $notes --device Windows --include-existing
    if ($LASTEXITCODE -ne 0) { throw "登録に失敗しました" }
    [IO.File]::WriteAllLines($file, [string[]]@("予定", "集合は南口"))
    & $kk --vault $notes scan
    if ($LASTEXITCODE -ne 0) { throw "記録に失敗しました" }
    & $kk --vault $notes log
    $result = & $kk --vault $notes search "北口" --history --json | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or !$result.items[0].ref) { throw "以前の版が見つかりません" }
    & $kk --vault $notes show $result.items[0].ref --lines 2-2
} finally {
    $env:KAKIKAKE_HOME = $previous
}
```

### Mac・WSL Ubuntu

bash または zsh で、外側のかっこも含めて実行します。`kk` には開発版の絶対パスも指定できます。履歴を扱う管理キーはこの利用者が読めるファイルです。

```sh
(
  set -eu
  umask 077
  kk=kakikake
  parent=$(cd -P -- "${TMPDIR:-/tmp}" && pwd -P)
  trial=$(mktemp -d "$parent/kk-notes.XXXXXXXX")
  printf '%s\n' "$trial"
  export KAKIKAKE_HOME="$trial/history"
  notes="$trial/notes"
  mkdir "$notes"
  printf '予定\n集合は北口\n' > "$notes/plan.txt"
  "$kk" vault init "$notes" --device "$(uname -s)" --include-existing
  printf '予定\n集合は南口\n' > "$notes/plan.txt"
  "$kk" --vault "$notes" scan
  "$kk" --vault "$notes" log
  result=$("$kk" --vault "$notes" search "北口" --history --json)
  ref=$(printf '%s' "$result" | python3 -I -B -c 'import json,sys; print(json.load(sys.stdin)["items"][0]["ref"])')
  "$kk" --vault "$notes" show "$ref" --lines 2-2
)
```

### 記録と同期を使い分ける

- `log` は記録済みの変更、`status --path plan.txt` は手元のファイルと記録の一致を確認します。`show <版ID> --compare current` は指定した版と現在の版を比較します。
- この例では実行後に `KAKIKAKE_HOME` が元に戻ります。同じ記録を再度開くときは、表示された試験場所の `history` を `KAKIKAKE_HOME` に、`notes` を `--vault` に指定します。
- 保存後の自動記録には `watch start` を使います。[Windows の常駐例](./live-watch-windows.md)と[Mac・Ubuntu の常駐例](./live-unix.md#一つの端末で保存上書き追記を確かめる)は別の試験場所を作ります。開発版なら `watch logs -f` で[常駐の動作](./live-vault.md#常駐の動作ログ)を追えます。
- 複数端末の[暗号化同期](./live-vault.md#githubで同期する)を試す場合は、新しい作業場所で最初の `vault init` 時に同期先と鍵の控えを指定します。別の端末は `vault join` で参加します。

この試用で戻れるのは安定して読み取れた版です。保存前に消した入力、照合までに何度も上書きした途中の全ての状態は回収できません。履歴の整理・隔離の解除や破棄などは古い版で開けなくなる場合があり、共有整理は後から接続する端末にも影響します。上記の例には含めていません。

## 手元のファイルのコピーを登録する

**バックアップを別に保管したまま、編集用のコピーを使って試せます。** コピーしたフォルダがまだ登録されていないこと、内容に鍵や機密情報が紛れていないことを確認します。ここでは `notes-copy` という名前を使います。Windows はローカル NTFS、WSL は Linux 側、Mac はローカルのフォルダを選んでください。

以下の例では通常の管理領域に記録が残ります。`--include-existing` はそのフォルダにある対応ファイルの初回取り込みを許可します。`vault init` は初回だけです。登録に失敗したら、先へ進む前に対象のパスとメッセージを確認してください。

**Windows PowerShell**

```powershell
$notes = "$HOME\notes-copy"
if (!(Test-Path -LiteralPath $notes -PathType Container)) { throw "コピー先を確認してください" }
kakikake vault init $notes --device Windows --include-existing
if ($LASTEXITCODE -eq 0) { kakikake --vault $notes log }
```

**Mac・WSL Ubuntu**

```sh
notes="$HOME/notes-copy"
test -d "$notes" &&
  kakikake vault init "$notes" --device "$(uname -s)" --include-existing &&
  kakikake --vault "$notes" log
```

コピーを編集して保存したら、`kakikake --vault "$notes" scan`、`kakikake --vault "$notes" log` の順に実行します。端末を開き直した場合は先に `notes` を設定し直します。Vim などが保存時にファイルを置き換えると、同名の別ファイルと区別するために保留されることがあります。`status` で確認してから[解決手順](./live-vault.md#競合と保留を解決する)を参照してください。

**初めから複数端末で同期したい場合**は、上記のローカル登録を行う前に[GitHub の手順](./live-vault.md#githubで同期する)へ進みます。初回から送受信が始まり、非公開の Git リポジトリにも過去の暗号文が残ります。作業ファイルは平文です。復元用キーの控えは作業フォルダやリポジトリの外に置いてください。

## 取り除く

**常駐を開始した場合は同梱手順で停止を確認し、案内やファイルを開いているアプリを閉じます。** 停止が不明なら試験を行ったターミナルで[Windows](./live-watch-windows.md#困ったとき)または[Mac・Ubuntu](./live-unix.md)の案内に従ってください。撤去のためにプロセスを強制終了する必要はありません。新しいターミナルを導入先の外で開き、該当する1行を実行します。

**Windows x64 の Windows PowerShell 5.1 または PowerShell 7（64ビット版）**

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/uninstall.ps1 | iex
```

**Mac・Linux の bash または zsh**

```sh
curl -qfsS https://raw.githubusercontent.com/masahide/kakikake/main/uninstall.sh | sh
```

- 以前のスクリプトで導入した場合も、この版の撤去手順を使います。元の4点と版別フォルダ、今回の導入が追加したコマンドと PATH の設定が対象です。旧版の撤去手順は新しい設定を認識できません。
- Windows は今回追加した PATH の項目だけを外し、元の項目と後ろに追記した別の項目を残します。追加位置より前を編集した場合や重複がある場合は、元の項目を識別できず停止することがあります。Mac・Ubuntu は起動設定から今回の読み込み行だけを外し、利用者の追記を残します。追加行や印が変わって確認できない場合は、既存の設定を強制的に書き戻しません。
- **専用の `bin` には自分のファイルを置かないでください。** 追加したファイルがあると Windows・Mac では撤去を見合わせる場合があります。自分で加えたと確認できるものを別の場所に保管し、再試行してください。Ubuntu の確認では追加ファイルと `bin` が残りました。
- 親フォルダが残る場合があります。別の端末や Mac・Ubuntu の現在のシェルには古い PATH が残るため、端末を開き直してください。
- 試験場所に作った原文、履歴、管理キー、同期用の控えなどは残ります。ほかの版・設定・同期先も変えません。新しいファイルの例で使う一時領域は長期の保存先やバックアップにはなりません。
- 実行中、別の場所への移動、手動展開、内容の変更、版別フォルダへの追加、リンクへの差し替え、印の欠落などで照合できない場合は止まります。ほかのファイルを消して強行しないでください。使用中なら正しく停止してから、同じ場所で再試行します。
- 導入・撤去中は PATH や起動設定を同時に編集しないでください。中断したら完了と見なさず、表示された場所と残存ファイルを確認してください。Mac・Ubuntu では `.kakikake-install.*` に起動設定の一時コピーが、`.kakikake-removing-*` や `.kakikake-path-changing` に作業の途中経過が残る場合があります。設定内容を含み得るため共有しないでください。

## 取得と照合で止まった場合

Mac・Linux では、導入時に `Installed Kakikake` または `already installed`、撤去時に `Removed Kakikake` が表示されたことを確認してください。通常の `curl | sh` では取得に失敗しても末尾の `sh` が成功を返す場合があります。自動処理で終了コードを使う場合は、同じ bash または zsh で先に `set -o pipefail` を有効にします。

1. [リリース一覧](https://github.com/masahide/kakikake/releases)の版と対象環境を確認します。通信中のエラーや SHA-256 の不一致があれば、途中のファイルを使わず取得元を確かめます。
2. 直接ダウンロードする場合は、同じリリースの `SHA256SUMS` にあるファイル名と値を照合します。Windows は `Get-FileHash -Algorithm SHA256 -LiteralPath .\ファイル名`、Ubuntu は `sha256sum ファイル名`、Mac は `shasum -a 256 ファイル名` を使えます。ハッシュは内容の一致を確認するための値で、配布者の署名ではありません。
3. 既存先と一致しない場合は原文や設定を残します。[別の場所](#別の場所に導入済みの場合)に指定できるのは、自分専用の親の下に作る版フォルダの絶対パスです。Mac・Ubuntu の `KAKIKAKE_INSTALL_ARCHIVE` は取得済みの対応アーカイブの絶対パスを指定するときだけ使えます。照合条件は変わりません。
