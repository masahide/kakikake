# 配布ファイルを確認する

[English](./release-validation.md) · 日本語

[GitHub Actions のビルド](./build-ja.md#github-actions-で配布ファイルを作る)が終わったら、実行したコミットとバージョンを確認します。Artifacts から `kakikake-<バージョン>` をダウンロードし、空のフォルダに展開します。公開後は [GitHub Releases](https://github.com/masahide/kakikake/releases) の同じタグから下記の6ファイルだけをダウンロードして照合することもできます。

## ダウンロードしたファイルの照合

該当コミットのリポジトリ直下で [Rust の検証ツール](../../devtools/README-ja.md)を使います。`VERSION` をタグ名または手動実行で指定したバージョン、`DIR` を6ファイルのあるフォルダ、`HASH` を Actions の実行概要に表示された `SHA256SUMS` の SHA-256 に置き換えます。

```sh
cargo run --locked --manifest-path devtools/Cargo.toml -- verify --version VERSION --verify-dir DIR --manifest-sha256 HASH
```

[検証ツール](../../devtools/src/release/mod.rs)はアーカイブ3個、インストール用スクリプト2本、`SHA256SUMS` の計6ファイルを照合します。アーカイブ内の実行ファイルの対象環境、日英のガイド（`README.md` と `README-ja.md`）、ライセンス表示、スクリプトが参照するファイル名とハッシュも確認します。配布物のコードは実行しません。

## インストールとアンインストール

各 OS の該当コミットで[共通の試験](../../devtools/src/install.rs)を実行します。試験用のホームとローカルアーカイブを使って新規インストール、再実行、確認のない削除要求の拒否、自動記録の停止、削除後に残るファイルを確認します。Windows では Windows PowerShell 5.1 と PowerShell 7 を使用します。

```sh
cargo run --locked --manifest-path devtools/Cargo.toml -- test-install --version VERSION --verify-dir DIR --manifest-sha256 HASH
```

CI では同じコミットから用意した試験版のパスを `--baseline` で指定します。ローカルでも `--baseline target/release-input/trial-kakikake`（Windows では末尾に `.exe` を追加）で、常駐の設定を引き継ぐ更新と、失敗時の保全を確認できます。
