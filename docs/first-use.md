# Kakikake を初めて使う

最初は **上書き前の一行を開く** ところまでを試します。デモは内蔵の架空の記録を読むだけです。続けてファイルを作る場合も、新しい試験場所と以下の架空メモだけにしてください。普段の仕事のフォルダ、実データ、以前の台帳や同期先は開きません。

[1行で導入してデモを読む](../README.md#初めての方へ) ／ [架空のメモを保存する](#架空のメモを保存する) ／ [取り除く](#取り除く)

## 先に確認すること

[導入・撤去のスクリプト v0.1.0-preview.3](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.3) は、既定の導入先を本人用の PATH から使えるようにします。[3環境の本体](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.1)は引き続き `v0.1.0-preview.1` です。**従来の1行で導入済みなら、新しい導入の1行をもう一度実行するだけです。** 先に撤去する必要はありません。Rust、管理者権限、GitHub へのログインは不要です。

| 確認した環境 | 試用版と取得するファイル | 必要なもの |
| --- | --- | --- |
| Windows x64、ローカル NTFS | M4　`kakikake-v0.1.0-preview.1-windows-x64.zip` | 導入・デモ・撤去は64ビットの Windows PowerShell 5.1 または PowerShell 7。架空メモの保存例には PowerShell 7 が必要です。スクリプトや実行物が止められたら、保護設定を変更せず中止します |
| WSL Ubuntu 24.04 x86_64 | M3　`kakikake-v0.1.0-preview.1-ubuntu-x86_64.tar.gz` | Linux 側のローカル領域、glibc 2.39 以上、bash または zsh、curl・tar・sha256sum。`/mnt/c` 等の共有ドライブは対象外です |
| macOS 27.2、Apple Silicon | M3　`kakikake-v0.1.0-preview.1-macos-arm64.tar.gz` | arm64 の bash または zsh、curl・tar・shasum。配布用の署名・公証はしていません。OS が拒否したら保護を解除せずに中止します |

- 一行のコマンドは GitHub の指定版から取得したスクリプトを実行します。実行前に中身を確認できます。Windows は [導入](../install.ps1) と [撤去](../uninstall.ps1)、Mac・Ubuntu は [導入](../install.sh) と [撤去](../uninstall.sh) です。取得元を信頼できない場合は実行しないでください。
- 以下は新しいターミナルで、`KAKIKAKE_INSTALL_DIR` と `KAKIKAKE_INSTALL_ARCHIVE` を設定していない場合の案内です。ユーザー自身が管理するローカルの場所で使います。対象のフォルダは移動せず、リンクや自動同期の対象を避けてください。
- Mac・Ubuntu の撤去には `lsof` が必要です。`command -v lsof` で確認できます。架空メモを保存する例では別途 Python 3 を使います。2つの試験場所で往復する応用例だけ Git を使います。

## 導入してデモを読む

**Windows x64** の64ビット版 PowerShell で実行します。`irm` と `iex` は `Invoke-RestMethod` と `Invoke-Expression` の短縮形です。5.1 でも使えるよう `-UseBasicParsing` を残しています。`OSArchitecture` のエラーで止まった場合もこの行で再試行できます。

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/install.ps1 | iex
```

成功したら現在の PowerShell から使えます。既に開いていた別の端末に反映されない場合は、ターミナルアプリを終了して開き直します。実行ポリシーや PowerShell のプロファイルは変更しません。

**Mac・Ubuntu** の bash または zsh で実行します。

```sh
(set -o pipefail && curl -qfsSL --proto '=https' --proto-redir '=https' https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/install.sh | sh)
```

成功したら新しいターミナルを開くか、今の端末で次の1行を実行します。`curl | sh` で動く子プロセスからは、元のシェルの PATH を変えられないためです。

```sh
. "$HOME/.kakikake-preview/env"
```

**どの環境でも**、導入の成功とコマンドの場所を確認してから、任意のフォルダで次の1行を試します。エラーや同名の別コマンドがある場合は先に下の案内を確認してください。

```sh
kakikake --demo show r2 --lines 2-2
```

「スマホで値段が見えない。商品名を短くしてみよう」が読めれば成功です。`r2` は以前の版の識別子、先頭の `2` はその版の行番号です。ここで終えてもかまいません。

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

`KAKIKAKE_INSTALL_DIR` で指定した独立のフォルダには、従来の4点だけを置きます。**別指定先の再導入・撤去で PATH は変わりません。** 導入時と同じ絶対パスをその変数に指定したまま、Windows では `& "$env:KAKIKAKE_INSTALL_DIR\kakikake.exe" --demo show r2 --lines 2-2`、Mac・Ubuntu では `"$KAKIKAKE_INSTALL_DIR/kakikake" --demo show r2 --lines 2-2` で読めます。

自動設定を使うには、**導入先を指定していない新しい端末**で上の導入手順を実行します。既定先に別途導入され、元のフォルダや記録は移動しません。元の導入を取り除きたいときだけ、元の指定で撤去手順を使います。

## 架空のメモを保存する

次は自分のPCで保存された記録を開きます。下記のコマンドは導入済みの場所を開きます。同梱手順の最初にあるアーカイブの展開はもう済んでいます。表示される試験場所を控えてください。ファイルの原文はそこに平文で残ります。

### Windows

ここからは新しい **PowerShell 7** を使います。保存例では、試験用の引数と管理先を別のプロセスにだけ渡す機能を使うためです。Windows PowerShell 5.1 ではここで終え、[取り除く](#取り除く)に進めます。現在の版は `$PSVersionTable.PSVersion` で確認できます。

```powershell
Set-Location -LiteralPath "$env:LOCALAPPDATA\KakikakePreview\v0.1.0-preview.1"
```

[Windows の手順](./live-watch-windows.md)の **1〜3** を同じウィンドウで順に実行します。同期先を設定せず、`散歩.md` に「川沿いを歩いた」と書いてから「橋のそばで白い鳥を見た」を追記します。常駐を止めた後、一行と二行を別々に読め、最後に「常駐は停止し、最後の記録と原本が一致しました」と出れば成功です。保存や停止を確認できない場合は同じ手順の「困ったとき」を使います。Windows M3 の常駐は試しません。

### Mac・Ubuntu

```sh
cd "$HOME/.kakikake-preview/v0.1.0-preview.1"
```

[Mac・Ubuntu の手順](./live-unix.md#一つの端末で保存上書き追記を確かめる)の **一つの端末で保存・上書き・追記を確かめる** のブロックだけをかっこごと実行します。以前の版で「昨日の案はスープ」、最後の `献立.md` で「今日はパンを焼く」と「次はくるみを試す」の二行を読め、最後に常駐の停止を確認できれば成功です。管理キーはこの利用者が読めるファイルです。複数のアプリからの同時書き込みは避けてください。

この試用で戻れるのは安定して読み取れた版です。保存前に消した入力、照合までに何度も上書きした途中の全ての状態は回収できません。履歴の整理・隔離の解除や破棄などは古い版で開けなくなる場合があり、共有整理は後から接続する端末にも影響します。上記の例には含めていません。

## 取り除く

**先に同梱手順で常駐の停止を確認し、案内やファイルを開いているアプリを閉じます。** 停止が不明なら試験を行ったターミナルで[Windows](./live-watch-windows.md#困ったとき)または[Mac・Ubuntu](./live-unix.md)の案内に従ってください。撤去のためにプロセスを強制終了する必要はありません。新しいターミナルを導入先の外で開き、該当する1行を実行します。

**Windows x64 の Windows PowerShell 5.1 または PowerShell 7（64ビット版）**

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/uninstall.ps1 | iex
```

**Mac・Ubuntu の bash または zsh**

```sh
(set -o pipefail && curl -qfsSL --proto '=https' --proto-redir '=https' https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/uninstall.sh | sh)
```

- 以前のスクリプトで導入した場合も、この版の撤去手順を使います。元の4点と版別フォルダ、今回の導入が追加したコマンドと PATH の設定が対象です。旧版の撤去手順は新しい設定を認識できません。
- Windows は今回追加した PATH の項目だけを外し、元の項目と後ろに追記した別の項目を残します。追加位置より前を編集した場合や重複がある場合は、元の項目を識別できず停止することがあります。Mac・Ubuntu は起動設定から今回の読み込み行だけを外し、利用者の追記を残します。追加行や印が変わって確認できない場合は、既存の設定を強制的に書き戻しません。
- **専用の `bin` には自分のファイルを置かないでください。** 追加したファイルがあると Windows・Mac では撤去を見合わせる場合があります。自分で加えたと確認できるものを別の場所に保管し、再試行してください。Ubuntu の確認では追加ファイルと `bin` が残りました。
- 親フォルダが残る場合があります。別の端末や Mac・Ubuntu の現在のシェルには古い PATH が残るため、端末を開き直してください。
- 試験場所に作った原文、履歴、管理キー、同期用の控えなどは残ります。ほかの版・設定・同期先も変えません。試験場所は一時領域にあり、長期の保存先やバックアップにはなりません。
- 実行中、別の場所への移動、手動展開、内容の変更、版別フォルダへの追加、リンクへの差し替え、印の欠落などで照合できない場合は止まります。ほかのファイルを消して強行しないでください。使用中なら正しく停止してから、同じ場所で再試行します。
- 導入・撤去中は PATH や起動設定を同時に編集しないでください。中断したら完了と見なさず、表示された場所と残存ファイルを確認してください。Mac・Ubuntu では `.kakikake-install.*` に起動設定の一時コピーが、`.kakikake-removing-*` や `.kakikake-path-changing` に作業の途中経過が残る場合があります。設定内容を含み得るため共有しないでください。

## 取得と照合で止まった場合

1. [リリース一覧](https://github.com/masahide/kakikake/releases)の版と対象環境を確認します。通信中のエラーや SHA-256 の不一致があれば、途中のファイルを使わず取得元を確かめます。
2. 直接ダウンロードする場合は、同じリリースの `SHA256SUMS` にあるファイル名と値を照合します。Windows は `Get-FileHash -Algorithm SHA256 -LiteralPath .\ファイル名`、Ubuntu は `sha256sum ファイル名`、Mac は `shasum -a 256 ファイル名` を使えます。ハッシュは内容の一致を確認するための値で、配布者の署名ではありません。
3. 既存先と一致しない場合は原文や設定を残します。[別の場所](#別の場所に導入済みの場合)に指定できるのは、自分専用の親の下に作る版フォルダの絶対パスです。Mac・Ubuntu の `KAKIKAKE_INSTALL_ARCHIVE` は取得済みの対応アーカイブの絶対パスを指定するときだけ使えます。照合条件は変わりません。
