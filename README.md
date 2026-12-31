# Kakikake（書きかけ）

**考えた続きから、始められる。**

保存してから上書きしたメモを、以前の版から読み返せるか試せるコマンドラインツールです。

[ユーザーガイド](./docs/guide/README.md) ／ [設計](./docs/design/README.md) ／ [開発記録](./docs/development/README.md) ／ [ドキュメントの目次](./docs/README.md)

## 初めての方へ

**上書き前の一行を読み返す**ところから始められます。手元だけで記録する場合、同期先や GitHub へのログインは不要です。

- [新しいファイルで履歴を確かめる](./docs/guide/first-use.md#実ファイルで履歴を確かめる)
- [手元のファイルのコピーを登録する](./docs/guide/first-use.md#手元のファイルのコピーを登録する)
- [非公開の GitHub リポジトリで複数端末を同期する](./docs/guide/live-vault.md#githubで同期する)

以下の[導入スクリプト](./docs/guide/first-use.md#先に確認すること)は公開済みの本体 `v0.1.0-preview.1` を取得し、本人用の PATH にコマンドの場所を加えます。`KAKIKAKE_INSTALL_DIR` で[別の場所を指定した場合](./docs/guide/first-use.md#別の場所に導入済みの場合)は PATH を変更しません。短いヘルプや `watch logs -f` は[ソースからビルドした開発版](#開発用にソースからビルドする場合)で使えます。

### Windows x64

ローカル NTFS の PC で **64ビット版の Windows PowerShell 5.1 または PowerShell 7** を開きます。以前 `OSArchitecture` のエラーで止まった場合も、この1行で再試行できます。

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/install.ps1 | iex
```

成功したら、今のウィンドウでそのまま実行できます。

```powershell
kakikake --help
```

<details>
<summary>Windows の試用版を取り除く</summary>

[常駐の停止と注意点](./docs/guide/first-use.md#取り除く)を確認し、導入先の外で実行します。

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/uninstall.ps1 | iex
```

</details>

### Apple Silicon Mac と Linux x86_64

確認済みは macOS 27.2 と WSL Ubuntu 24.04 です。Mac はネイティブのターミナル、Ubuntu は Linux 側のローカル領域で、bash または zsh から実行します。

```sh
(set -o pipefail && curl -qfsSL --proto '=https' --proto-redir '=https' https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/install.sh | sh)
```

成功したら、新しいターミナルを開きます。**今のターミナルですぐ使う**には、表示された次の1行を実行してください。

```sh
. "$HOME/.kakikake-preview/env"
```

```sh
kakikake --help
```

<details>
<summary>Mac・Ubuntu の試用版を取り除く</summary>

[常駐の停止と注意点](./docs/guide/first-use.md#取り除く)を確認し、導入先の外で実行します。

```sh
(set -o pipefail && curl -qfsSL --proto '=https' --proto-redir '=https' https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/uninstall.sh | sh)
```

</details>

使い方が表示されれば起動確認は完了です。ここまでで記録・常駐・同期は始まりません。

[実ファイルで履歴を確かめる](./docs/guide/first-use.md#実ファイルで履歴を確かめる) ／ [設定の変更点と取り除き方](./docs/guide/first-use.md#取り除く) ／ [スクリプト v0.1.0-preview.3](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.3) ／ [本体 v0.1.0-preview.1](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.1)

試用中は原本とバックアップを別に残すことをおすすめします。作業ファイルは平文です。同期先を指定すると初回の取り込みから送受信し、Git には暗号化された履歴が残ります。

## どんなときに使うか

パン屋さんの注文画面を2時間調べた。Gitの差分はゼロ。調査中に、いつものメモにこう書いた。

> スマホで値段が見えない。商品名を短くしてみよう

急ぎのレビューが入った。引き継ぎを書く暇もなく別の仕事に移り、夕方にはこのメモを別の内容で上書きした。

翌朝、別のPCで「昨日、何やってたっけ？」。今のファイルを開いても、あの一行はもうありません。昨日の変更をたどれたら、そこから続きを思い出せるでしょうか。

Kakikake は普段の作業で残ったファイルから、中断した仕事に戻るための道具です。目指すのは、引き継ぎの手間を増やさずに、ここで手を止めても大丈夫だと思えることです。

## 昨日の一行を開く仕組み

いつものエディタで保存したファイルの変更を記録します。上書き前のバージョンが残っていれば、ファイル名を覚えていなくても、昨日の変更履歴から当時の一行を探せます。

エディタで開く作業ファイルは平文のままです。手元の履歴本文と同期先へ送る内容は暗号化します。別のPCでも同じバージョンIDで当時の原文を開けます。

本人も、いつものAIも、出典と確認できた範囲を同じCLIでたどれます。「試してみよう」とだけ書いてあれば、実際に試したかは不明です。

同期先はGoogle Cloud Storageか[GitHubの非公開リポジトリ](./docs/design/github-storage.md)を選びます。GitHubではKakikakeがGitコマンドを実行します。過去のコミットには暗号文が残るため、完全削除の確認が必要な場合はGitHubを選ばないでください。

## これまでの試用版と検証資料

[開発記録](./docs/development/README.md)に、各版の対象 OS、実機で確認した動作、既知の問題をまとめています。Windows M3 では常駐中の保存が競合したため、Windows の常駐には M4 以降を使ってください。共有履歴の整理は停止中の端末にも次の接続時に影響します。

## 開発用にソースからビルドする場合

以下は開発用のコマンド例です。Windows でソースからビルドし、常駐や同期を使わず、このPCで記録と追記を確認します。複数の登録がある場合は `--vault` で選べます。

```powershell
cargo build --release --locked
$kk = (Resolve-Path .\target\release\kakikake.exe).Path
$trial = Join-Path ([IO.Path]::GetTempPath()) ("kk-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $trial -ErrorAction Stop | Out-Null
$env:KAKIKAKE_HOME = Join-Path $trial "管理"
$notes = Join-Path $trial "作業"
$trial
& $kk vault init $notes --device "自宅" --default "調査.md"
& $kk --vault $notes add "商品名の長さを調べた"
& $kk --vault $notes add "次は値段が見えるか確かめる"
& $kk --vault $notes log
```

新規の PowerShell で実行します。管理領域の指定はこのウィンドウ内だけです。原本と履歴は `$trial` の下に残ります。エディタで保存したメモを記録するには `scan` を使います。一度も保存していない入力や、短時間で上書きされたすべての途中状態は残せません。

開発版で常駐を起動した場合は、`kakikake watch logs` で[この端末の動作ログ](./docs/guide/live-vault.md#常駐の動作ログ)を読み返せます。`kakikake watch logs -f` で追従し、Ctrl+C で表示を終了します。配布済みの preview.3 には含まれません。

**複数のPCで使う場合は最初の `vault init` で同期先を指定します。** [実ファイル版の使い方](./docs/guide/live-vault.md)に、GitHub の専用非公開リポジトリ、ローカルの bare Git、Google Cloud Storage の設定と2台目の参加手順をまとめました。作業フォルダには通常の原本が残ります。同期用キーの控えは別に保管してください。

### 保存したファイルを読み返す

上の例と同じ PowerShell で、最初に書いた一行と現在の内容を比較できます。`log` は変更履歴、`watch logs` は自動記録や同期の動作ログです。

```powershell
$records = & $kk --vault $notes log --json | ConvertFrom-Json
$first = $records.items[0].ref
& $kk --vault $notes show $first --lines 1-1
& $kk --vault $notes show $first --compare current
& $kk --vault $notes status --path "調査.md"
```

上書きで消えた言葉は `search <語> --history` で探せます。[Windows・Mac・WSL の例](./docs/guide/first-use.md#実ファイルで履歴を確かめる)ではエディタでの保存と同じようにファイルを書き換え、版IDを使って以前の内容を開きます。

[Pythonによる技術検証](./docs/development/verification.md)と[Windowsでの初期検証](./docs/development/live-validation.md)に続き、[M3の実機試験](./docs/development/live-maintenance-validation.md)では Windows と Mac の2台でメモを往復させました。Windows と同居する WSL での追記も、別の Mac で開けました。仕事を再開しやすくなるかは未確認です。

## Rustの開発環境

Windows x64では[Visual StudioのC++ビルドツールとWindows SDK](https://rust-lang.github.io/rustup/installation/windows.html)、[rustup](https://rust-lang.org/tools/install/) を使います。リポジトリ直下で [`rust-toolchain.toml`](./rust-toolchain.toml) が安定版Rustと必要なコンポーネントを選びます。VS Codeで開く場合は [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer) を使えます。

```powershell
cargo build --locked
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked
```

Windowsでrustupを導入した直後に `cargo` が見つからないときは、PowerShellを開き直すか、上の `cargo` を `& "$HOME\.cargo\bin\cargo.exe"` に置き換えて実行してください。

[ライブラリ](./src/lib.rs)と[CLI](./src/main.rs)のテストでは、実際のメモやクラウドの認証情報を使いません。Windows での全件実行には Git for Windows、ローカル NTFS の一時領域、名前付きパイプとループバック通信が必要です。[Pythonの検証手順](./docs/development/verification.md#再実行する)は別にあります。

## ドキュメント

| 読みたい内容 | 入口 |
| --- | --- |
| 導入、ファイルの登録、履歴の確認、暗号化同期、復元 | [ユーザーガイド](./docs/guide/README.md) |
| 仕様、Rust の実装、保存形式、競合や削除の扱い | [設計](./docs/design/README.md) |
| OS 別の検証結果、リリースの確認、これまでの調査 | [開発記録](./docs/development/README.md) |
