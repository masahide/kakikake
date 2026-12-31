# Kakikake（書きかけ）

**考えた続きから、始められる。**

保存してから上書きしたメモを、以前の版から読み返せるか試せるコマンドラインツールです。

## 初めての方へ

**上書き前の一行を読み返す**ところから始められます。手元だけで記録する場合、同期先や GitHub へのログインは不要です。

- [新しいファイルで履歴を確かめる](./docs/first-use.md#実ファイルで履歴を確かめる)
- [手元のファイルのコピーを登録する](./docs/first-use.md#手元のファイルのコピーを登録する)
- [非公開の GitHub リポジトリで複数端末を同期する](./docs/live-vault.md#githubで同期する)

以下の[導入スクリプト](./docs/first-use.md#先に確認すること)は公開済みの本体 `v0.1.0-preview.1` を取得し、本人用の PATH にコマンドの場所を加えます。`KAKIKAKE_INSTALL_DIR` で[別の場所を指定した場合](./docs/first-use.md#別の場所に導入済みの場合)は PATH を変更しません。短いヘルプや `watch logs -f` は[ソースからビルドした開発版](#開発用にソースからビルドする場合)で使えます。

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

[常駐の停止と注意点](./docs/first-use.md#取り除く)を確認し、導入先の外で実行します。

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

[常駐の停止と注意点](./docs/first-use.md#取り除く)を確認し、導入先の外で実行します。

```sh
(set -o pipefail && curl -qfsSL --proto '=https' --proto-redir '=https' https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/uninstall.sh | sh)
```

</details>

使い方が表示されれば起動確認は完了です。ここまでで記録・常駐・同期は始まりません。

[実ファイルで履歴を確かめる](./docs/first-use.md#実ファイルで履歴を確かめる) ／ [設定の変更点と取り除き方](./docs/first-use.md#取り除く) ／ [スクリプト v0.1.0-preview.3](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.3) ／ [本体 v0.1.0-preview.1](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.1)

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

同期先はGoogle Cloud Storageか[GitHubの非公開リポジトリ](./docs/github-storage.md)を選びます。GitHubではKakikakeがGitコマンドを実行します。過去のコミットには暗号文が残るため、完全削除の確認が必要な場合はGitHubを選ばないでください。

## これまでの試用版と検証資料

以下は[各版で確認した条件と未確認点](./docs/current-iteration.md#いま決めていること)です。旧版の台帳を開発版で変更すると戻せない場合があります。特に共有履歴の整理は停止中の端末にも次の接続時に影響します。

| 用途 | 手順 |
| --- | --- |
| Windows x64 で以前の版を取り出す | [M3 の復元と履歴整理](./docs/live-maintenance.md)。保存が競合したため、Windows M3 の常駐は使いません |
| Windows x64 の常駐と保存の確認 | [M4 の検証条件と結果](./docs/live-windows-watch-validation.md) ／ [M4 の同梱手順](./docs/live-watch-windows.md)。同期先を設定せずに保存・追記した検証例です |
| WSL Ubuntu 24.04 x86_64、macOS 27.2 arm64 | [M3 の常駐・追記とローカル同期](./docs/live-unix.md) |
| M3 の対象環境、実機試験と制約 | [3環境の検証記録](./docs/live-maintenance-validation.md) |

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

開発版で常駐を起動した場合は、`kakikake watch logs` で[この端末の動作ログ](./docs/live-vault.md#常駐の動作ログ)を読み返せます。`kakikake watch logs -f` で追従し、Ctrl+C で表示を終了します。配布済みの preview.3 には含まれません。

**複数のPCで使う場合は最初の `vault init` で同期先を指定します。** [実ファイル版の使い方](./docs/live-vault.md)に、GitHub の専用非公開リポジトリ、ローカルの bare Git、Google Cloud Storage の設定と2台目の参加手順をまとめました。作業フォルダには通常の原本が残ります。同期用キーの控えは別に保管してください。

### 保存したファイルを読み返す

上の例と同じ PowerShell で、最初に書いた一行と現在の内容を比較できます。`log` は変更履歴、`watch logs` は自動記録や同期の動作ログです。

```powershell
$records = & $kk --vault $notes log --json | ConvertFrom-Json
$first = $records.items[0].ref
& $kk --vault $notes show $first --lines 1-1
& $kk --vault $notes show $first --compare current
& $kk --vault $notes status --path "調査.md"
```

上書きで消えた言葉は `search <語> --history` で探せます。[Windows・Mac・WSL の例](./docs/first-use.md#実ファイルで履歴を確かめる)ではエディタでの保存と同じようにファイルを書き換え、版IDを使って以前の内容を開きます。

[Pythonによる技術検証](./docs/verification.md)と[Windowsでの初期検証](./docs/live-validation.md)に続き、[M3の実機試験](./docs/live-maintenance-validation.md)では Windows と Mac の2台でメモを往復させました。Windows と同居する WSL での追記も、別の Mac で開けました。仕事を再開しやすくなるかは未確認です。

## Rustの開発環境

Windows x64では[Visual StudioのC++ビルドツールとWindows SDK](https://rust-lang.github.io/rustup/installation/windows.html)、[rustup](https://rust-lang.org/tools/install/) を使います。リポジトリ直下で [`rust-toolchain.toml`](./rust-toolchain.toml) が安定版Rustと必要なコンポーネントを選びます。VS Codeで開く場合は [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer) を使えます。

```powershell
cargo build --locked
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked
```

Windowsでrustupを導入した直後に `cargo` が見つからないときは、PowerShellを開き直すか、上の `cargo` を `& "$HOME\.cargo\bin\cargo.exe"` に置き換えて実行してください。

[ライブラリ](./src/lib.rs)と[CLI](./src/main.rs)のテストでは、実際のメモやクラウドの認証情報を使いません。Windows での全件実行には Git for Windows、ローカル NTFS の一時領域、名前付きパイプとループバック通信が必要です。[Pythonの検証手順](./docs/verification.md#再実行する)は別にあります。

## 設計書

まず[全体設計](./docs/design.md)で、月曜に自宅で書いた案をノートPCで読み、試した結果を自宅へ持ち帰る流れを図で追えます。

| 確かめたいこと | 読む箇所 |
| --- | --- |
| 確認した動作と制約を調べる | [各版の検証結果と未確認点](./docs/current-iteration.md)・[過去の記録](./tasks/README.md) |
| Rustでどう実装するか | [モジュールと処理の分担](./docs/rust-design.md#モジュールと処理の分担)・[型で守る条件](./docs/rust-design.md#現在の内容と送信結果を結び付ける)・[設計例のテスト](./docs/rust-design.md#設計例のテスト) |
| どの処理が何を担当するか | [全体構成](./docs/design.md#1台のpcの構成)・[履歴の型](./docs/data-model.md#履歴と読み取りのクラス図)・[同期先の実装](./docs/data-model.md#同期のクラス図) |
| 何をどこに保存するか | [SQLiteのER図](./docs/data-model.md#ローカルの保存先)・[同期先のデータ構成](./docs/data-model.md#同期先のデータ構成) |
| 2台の編集が重なったらどうするか | [バージョンと競合](./docs/implementation.md#現在のバージョンを決める)・[Gitの同時送信](./docs/github-storage.md#2台が同じ時点から送信した場合) |
| 追記の途中でPCが止まったらどうするか | [書き込みの状態遷移](./docs/implementation.md#書き込みの状態遷移)・[再起動後の判断](./docs/implementation.md#再起動後の判断) |
| 別のPCに届いたか、消えたかをどう確かめるか | [送信の状態遷移](./docs/sync-protocol.md#送信の状態遷移)・[完全削除と隔離](./docs/sync-protocol.md#完全削除と復帰したpc) |
| どこまで実装を始められるか | [実装の順序](./docs/implementation.md#実装の分割)・[検証結果と実機試験](./docs/verification.md)・[検証コード](./probes/) |

## 使い方と検証計画

| 資料 | 読みどころ |
| --- | --- |
| [コンセプト](./docs/concept.md) | 一行が残った日と、何も残らなかった日 |
| [ユーザー仕様案](./docs/user-spec.md) | 2台のPCで仕事の続きを始める流れと、試作の順序 |
| [CLI仕様案](./docs/cli-spec.md) | 日常の5コマンド、JSON、終了コード、受け入れ条件 |
| [プライバシーと認証情報](./docs/secret-access.md) | 検出した値を広げない仕組みと、原本を読める権限 |
| [既存製品との比較と検証計画](./docs/memory-product-comparison.md#普段の中断を観察する) | 日常の中断を10回ほど振り返り、今の道具で困る場面を調べる |
| [上書きしたメモを探す実験](./docs/resumption-experiments.md) | 1,026件の変更から、当時の一行を見つけられるかを比べる |
