# Kakikake（書きかけ）

**考えた続きから、始められる。**

パン屋さんの注文画面を2時間調べた。Gitの差分はゼロ。調査中に、いつものメモにこう書いた。

> スマホで値段が見えない。商品名を短くしてみよう

急ぎのレビューが入った。引き継ぎを書く暇もなく別の仕事に移り、夕方にはこのメモを別の内容で上書きした。

翌朝、別のPCで「昨日、何やってたっけ？」。今のファイルを開いても、あの一行はもうありません。昨日の変更をたどれたら、そこから続きを思い出せるでしょうか。

Kakikake は普段の作業で残ったファイルから、中断した仕事に戻るための道具です。目指すのは、引き継ぎの手間を増やさずに、ここで手を止めても大丈夫だと思えることです。

## 昨日の一行を開く仕組み

いつものエディタで保存したファイルの変更を記録します。上書き前のバージョンが残っていれば、ファイル名を覚えていなくても、昨日の変更履歴から当時の一行を探せます。

ファイルとバージョン履歴は手元で暗号化し、自分で選んだ同期先を通じてPC間で共有します。別のPCでも同じバージョンIDで当時の原文を開けます。

本人も、いつものAIも、出典と確認できた範囲を同じCLIでたどれます。「試してみよう」とだけ書いてあれば、実際に試したかは不明です。

同期先はGoogle Cloud Storageか[GitHubの非公開リポジトリ](./docs/github-storage.md)を選びます。GitHubではKakikakeがGitコマンドを実行します。過去のコミットには暗号文が残るため、完全削除の確認が必要な場合はGitHubを選ばないでください。

## 現在の開発状況

**答えを知らずに試すには、[昨日の続きを探す課題](./docs/practice.md)を開いてください。** このページの例とは別の記録を用意しました。仕事の名前を思い出せない朝を想定し、原文をたどって次の一手を選べます。

**RustのCLIで、上書き前の一行を探せます。** [読み取りデモ](./docs/read-demo.md)は、架空の1,026件の変更を使います。ファイル名を思い出せないところから、昨日の変更、17時台の候補、原文の順にたどれます。

```powershell
rtk proxy cargo run --locked -- --demo log yesterday
rtk proxy cargo run --locked -- --demo log yesterday --before v25 --limit 25
rtk proxy cargo run --locked -- --demo show r2 --lines 2-2
```

[言葉だけを覚えているとき](./docs/read-demo.md#言葉を思い出したとき)は `--demo search 商品名 --history` で過去の版を探せます。`--demo=missing` では当時の一行がこのPCにない場合を試せます。各コマンドに `--json` を付けると、同じ結果を出典付きのJSONで取得できます。

[保存した内容がどこまで届いたか](./docs/read-demo.md#いまの内容はどこまで届いたか)は `status` で確認できます。前の版が送信済みでも、新しい変更は未記録かもしれません。記録、クラウドへの送信、別のPCでの受信を分けて確かめられます。

デモは実際のファイルの記録・変更やクラウドとの通信を行いません。上で説明した常駐記録や暗号化同期は今後の開発項目です。

[Pythonによる技術検証](./docs/verification.md)ではWindows PC 1台に2台分の環境を作り、架空のメモを往復させました。自動テスト94件がすべて成功しました。Rustでの往復、実際の2台での同期、仕事を再開しやすくなるかはこれから確かめます。

## Rustの開発環境

Windows x64では[Visual StudioのC++ビルドツールとWindows SDK](https://rust-lang.github.io/rustup/installation/windows.html)、[rustup](https://rust-lang.org/tools/install/) を使います。リポジトリ直下で [`rust-toolchain.toml`](./rust-toolchain.toml) が安定版Rustと必要なコンポーネントを選びます。VS Codeで開く場合は [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer) を使えます。

```powershell
rtk proxy cargo build --locked
rtk proxy cargo fmt --all -- --check
rtk proxy cargo clippy --all-targets --all-features --locked -- -D warnings
rtk proxy cargo test --locked
```

`rtk proxy` はこの環境のラッパーです。RTKを使わない場合は省けます。Windowsでrustupを導入した直後に `cargo` が見つからないときは、PowerShellを開き直すか、上の `cargo` を `"$HOME\.cargo\bin\cargo.exe"` に置き換えて実行してください。

[ライブラリ](./src/lib.rs)と[デモCLI](./src/main.rs)のビルドとテストには、Python、実際のメモ、クラウドの認証情報は不要です。[Pythonの検証手順](./docs/verification.md#再実行する)は別にあります。

## 設計書

まず[全体設計](./docs/design.md)で、月曜に自宅で書いた案をノートPCで読み、試した結果を自宅へ持ち帰る流れを図で追えます。

| 確かめたいこと | 読む箇所 |
| --- | --- |
| どのように開発を進めるか | [外ループ・内ループと担当](./docs/development-loop.md)・[今回の問いと作業票](./docs/current-iteration.md) |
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
