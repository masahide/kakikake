# 開発ツール

[English](./README.md) · 日本語

`devtools/` の Rust パッケージ `kakikake-devtools` で、ビルド、配布ファイルの生成・検証、追加テストを実行します。本体とは別の `Cargo.lock` を使い、開発専用の依存関係は本体に含めません。以下のコマンドはリポジトリ直下で実行してください。

```sh
cargo test --locked --manifest-path devtools/Cargo.toml
cargo run --locked --manifest-path devtools/Cargo.toml -- --help
```

各サブコマンドの末尾に `--help` を付けると、その OS で使える引数を確認できます。本体のビルドとテストは[開発手順](../docs/development/build-ja.md)を参照してください。

## 配布ファイルを作る

[GitHub Actions](../.github/workflows/release.yml) の手動実行では公開せずに3環境分をまとめて作れます。手元で再現する場合は、同じコミット、Rust のバージョン、環境変数 `KAKIKAKE_RELEASE`（例 `v0.2.0-preview.1`）を全工程で使います。

1. 各 OS で下記の `TARGET` を対象の値に置き換えて実行します。本体をビルドしてテストとヘルプの起動を確認し、`target/release-input/` に配布用の実行ファイル、`build.json`、更新試験専用の `trial-kakikake`（Windows では `.exe` 付き）を作ります。
2. 3環境の出力をそれぞれ `target/release-builds/build-TARGET/` に置きます。試験用の本体は配布アーカイブには入りません。
3. Linux で `rust-src` と本体の依存パッケージを用意し、配布物を作ります。出力先の `target/release-input/` と `target/dist/` は各工程で新規作成します。既存の出力は上書きしません。

| 環境 | `TARGET` |
| --- | --- |
| Windows x64 | `x86_64-pc-windows-msvc` |
| Ubuntu x86_64 | `x86_64-unknown-linux-gnu` |
| macOS arm64 | `aarch64-apple-darwin` |

```sh
cargo run --locked --manifest-path devtools/Cargo.toml -- build-release TARGET
```

```sh
rustup component add rust-src
cargo fetch --locked
cargo test --locked --manifest-path devtools/Cargo.toml -- --include-ignored
cargo run --locked --manifest-path devtools/Cargo.toml -- package-release
```

`--include-ignored` は実際の依存パッケージと標準ライブラリからライセンス表示を作るテストも実行します。`package-release` は入力を照合し、3アーカイブ、インストール用スクリプト2本、`SHA256SUMS` を作って読み戻します。`--inputs` と `--output` で別の場所も指定できます。タグの作成や公開は行いません。

ダウンロードした6ファイルの照合には `verify`、一時環境での導入・更新・削除には全 OS 共通の `test-install` を使います。ハッシュの入手元と実行例は[配布ファイルの検証](../docs/development/release-validation-ja.md)にあります。

## ビルド済み CLI で試験する

`EXE` を信頼できる本体のパスに置き換えます。例は `target/release/kakikake`、Windows では `target\release\kakikake.exe` です。試験用のデータと同期先は一時領域に作ります。Git を使う試験にはローカルの Git が必要です。

```sh
cargo run --locked --manifest-path devtools/Cargo.toml -- live-packs EXE git
cargo run --locked --manifest-path devtools/Cargo.toml -- live-packs EXE gcs
cargo run --locked --manifest-path devtools/Cargo.toml -- live-packs-recovery EXE
cargo run --locked --manifest-path devtools/Cargo.toml -- live-endurance EXE --seconds 60
```

- [同期パック](../docs/development/sync-packs.md)の件数は既定で1,000件です。`--count` で変更できます。`gcs` と復旧試験にはツール内蔵のローカル HTTP サーバーを使います。
- `live-endurance` の秒数は2台目の自動記録を停止する時間です。同期や再開を待つ時間が別にかかります。
- [GCS の往復と復旧](../docs/development/live-validation.md#回帰試験の実行)は `live-gcs EXE --server SERVER` と `live-gcs-recovery EXE --server SERVER` で実行します。`SERVER` には別途用意した `fake-gcs-server` の実行ファイルを指定します。実クラウドの設定は不要です。

## Windows 専用の試験

`ZIP` には照合済みの Windows 配布アーカイブ、`ZIP_HASH` と `EXE_HASH` には ZIP とその中の `kakikake.exe` の SHA-256 を指定します。

```powershell
cargo run --locked --manifest-path devtools/Cargo.toml -- windows-manual ZIP --sha256 ZIP_HASH
cargo run --locked --manifest-path devtools/Cargo.toml -- windows-save-contention ZIP --sha256 ZIP_HASH --no-retry
cargo run --locked --manifest-path devtools/Cargo.toml -- windows-editor ZIP --sha256 ZIP_HASH --exe-sha256 EXE_HASH
cargo run --locked --manifest-path devtools/Cargo.toml -- windows-recovery --check
cargo run --locked --manifest-path devtools/Cargo.toml -- output-interruption --check
```

`--check` は停止位置と試験条件を調べます。実際に試験用のコピーをビルドして98件の台帳・原本の復旧と100件の出力中断を試す手順は[Windows での停止・復旧試験](./windows_recovery/README-ja.md)にあります。
