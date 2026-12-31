# Kakikake を初めて使う

最初は **上書き前の一行を開く** ところまでを試します。デモは内蔵の架空の記録を読むだけです。続けてファイルを作る場合も、新しい試験場所と以下の架空メモだけにしてください。普段の仕事のフォルダ、実データ、以前の台帳や同期先は開きません。

[1行で導入してデモを読む](../README.md#初めての方へ) ／ [架空のメモを保存する](#架空のメモを保存する) ／ [取り除く](#取り除く)

## 先に確認すること

[本体と3環境のアーカイブ](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.1)は `v0.1.0-preview.1` です。[Windows の導入と撤去](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.2)だけ `v0.1.0-preview.2` を使います。Mac・Ubuntu のスクリプトは従来どおりです。ソースコードの ZIP には実行物はありません。Rust、管理者権限、GitHub のログインは不要です。

| 確認した環境 | 試用版と取得するファイル | 必要なもの |
| --- | --- | --- |
| Windows x64、ローカル NTFS | M4　`kakikake-v0.1.0-preview.1-windows-x64.zip` | 導入・デモ・撤去は64ビットの Windows PowerShell 5.1 または PowerShell 7。架空メモの保存例には PowerShell 7 が必要です。スクリプトや実行物が止められたら、保護設定を変更せず中止します |
| WSL Ubuntu 24.04 x86_64 | M3　`kakikake-v0.1.0-preview.1-ubuntu-x86_64.tar.gz` | Linux 側のローカル領域、glibc 2.39 以上、bash または zsh、curl・tar・sha256sum。`/mnt/c` 等の共有ドライブは対象外です |
| macOS 27.2、Apple Silicon | M3　`kakikake-v0.1.0-preview.1-macos-arm64.tar.gz` | arm64 の bash または zsh、curl・tar・shasum。配布用の署名・公証はしていません。OS が拒否したら保護を解除せずに中止します |

- 一行のコマンドは GitHub の指定版から取得したスクリプトを実行します。実行前に中身を確認できます。Windows は [導入](../install.ps1) と [撤去](../uninstall.ps1)、Mac・Ubuntu は [導入](../install.sh) と [撤去](../uninstall.sh) です。取得元を信頼できない場合は実行しないでください。
- 以下は新しいターミナルで、`KAKIKAKE_INSTALL_DIR` と `KAKIKAKE_INSTALL_ARCHIVE` を設定していない場合の案内です。ユーザー自身が管理するローカルの場所で使います。対象のフォルダは移動せず、リンクや自動同期の対象を避けてください。
- Mac・Ubuntu の撤去には `lsof` が必要です。`command -v lsof` で確認できます。架空メモを保存する例では別途 Python 3 を使います。2つの試験場所で往復する応用例だけ Git を使います。

## 導入してデモを読む

**Windows x64** では次の1行を実行します。以前に `OSArchitecture` のエラーで止まった場合も、この行でやり直せます。`irm` と `iex` は PowerShell 標準の `Invoke-RestMethod` と `Invoke-Expression` の短縮形です。5.1 でも使えるよう `-UseBasicParsing` を残しています。実行ポリシーやプロファイルは変更しません。Arm 版 Windows と32ビット版 PowerShell は対象外です。Windows の機種を判定できない場合は処理を中止します。

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.2/install.ps1 | iex
```

新しいスクリプトでも表示される本体の版とフォルダは `v0.1.0-preview.1` です。導入済みの M4 は一つのままです。入れ直す必要はありません。

**Mac・Ubuntu** では [READMEの導入の1行](../README.md#apple-silicon-mac-と-linux-x86_64)を実行します。

どの環境でも、版と導入先の表示を確認します。表示がない場合やエラーが出た場合は次のコマンドに進みません。導入中に、スクリプトに記載された SHA-256 とアーカイブ・展開ファイルを照合します。再実行時に同じ内容ならそのまま使えます。既存の別のフォルダは上書きしません。

| 環境 | 既定の導入先 |
| --- | --- |
| Windows | `$env:LOCALAPPDATA\KakikakePreview\v0.1.0-preview.1` |
| Mac・Ubuntu | `$HOME/.kakikake-preview/v0.1.0-preview.1` |

入るものは、実行物、`README-ja.md`、第三者の表示 `THIRD-PARTY-NOTICES.txt`、この場所に導入したことを示す小さな印の計4ファイルです。PATH、起動時の設定、普段の認証や同期先は変えません。アーカイブを手動で展開した場合は印がなく、下記の自動撤去の対象外です。

次に README の `--demo show r2 --lines 2-2` の1行を実行します。表示の `r2` は以前の版の識別子、先頭の `2` はその版の行番号です。「スマホで値段が見えない。商品名を短くしてみよう」が読めれば最初の確認は完了です。この段階でやめてもかまいません。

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

旧版または修正版のスクリプトで導入した同じ `v0.1.0-preview.1` の M4 を取り除きます。既定以外の導入先を選んだ場合は、導入時と同じ `KAKIKAKE_INSTALL_DIR` を指定してください。ほかの場所を探して消すことはありません。

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.2/uninstall.ps1 | iex
```

**Mac・Ubuntu の bash または zsh**

```sh
(set -o pipefail && curl -qfsSL --proto '=https' --proto-redir '=https' https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.1/uninstall.sh | sh)
```

- 取り除くのは今回の版に属する4ファイルとその版のフォルダです。未導入や撤去済みの場合は何も取り除きません。共通の親フォルダは残ることがあります。
- 試験場所に作った原文、履歴、管理キー、同期用の控えなどは残ります。ほかの版・設定・同期先も変えません。試験場所は一時領域にあり、長期の保存先やバックアップにはなりません。
- 実行中、別の場所への移動、手動展開、内容の変更、追加ファイル、リンク、印の欠落などで照合できない場合は止まります。ほかのファイルを消して強行しないでください。使用中なら正しく停止してから、同じ場所で再試行します。
- 途中で終了した場合は完了と見なさず、表示された場所と残存ファイルを確認してください。Mac・Ubuntu では `.kakikake-install.*` や `.kakikake-removing-*` が残る場合があります。停止や撤去の途中に別のプロセスを起動したり、導入先を変更したりしないでください。

## 取得と照合で止まった場合

1. [リリース一覧](https://github.com/masahide/kakikake/releases)の版と対象環境を確認します。通信中のエラーや SHA-256 の不一致があれば、途中のファイルを使わず取得元を確かめます。
2. 直接ダウンロードする場合は、同じリリースの `SHA256SUMS` にあるファイル名と値を照合します。Windows は `Get-FileHash -Algorithm SHA256 -LiteralPath .\ファイル名`、Ubuntu は `sha256sum ファイル名`、Mac は `shasum -a 256 ファイル名` を使えます。ハッシュは内容の一致を確認するための値で、配布者の署名ではありません。
3. 既存先との不一致で止まった場合は原文や設定を残します。試験用に場所を指定する場合、`KAKIKAKE_INSTALL_DIR` は既存の専用の親の下に作る **版フォルダそのものの絶対パス** です。導入と撤去の両方で同じ値を使い、例の実行物のパスも読み替えます。Mac・Ubuntu の `KAKIKAKE_INSTALL_ARCHIVE` は取得済みの対応アーカイブの絶対パスを指定するときだけ使えます。照合条件は変わりません。
