# ソースからビルドする

リポジトリ直下で実行します。初めて環境を用意する場合は[必要なツール](#rustの開発環境)を参照してください。

```sh
cargo build --release --locked
```

Windows は `.\target\release\kakikake.exe`、Mac・Linux は `./target/release/kakikake` が作成されます。[ユーザーガイド](../guide/README.md)の `kakikake` をそのパスに置き換えて使います。

## Rustの開発環境

Windows x64では[Visual StudioのC++ビルドツールとWindows SDK](https://rust-lang.github.io/rustup/installation/windows.html)、[rustup](https://rust-lang.org/tools/install/) を使います。リポジトリ直下で [`rust-toolchain.toml`](../../rust-toolchain.toml) が安定版Rustと必要なコンポーネントを選びます。VS Codeで開く場合は [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer) を使えます。

```powershell
cargo build --locked
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked
```

Windowsでrustupを導入した直後に `cargo` が見つからないときは、PowerShellを開き直すか、上の `cargo` を `& "$HOME\.cargo\bin\cargo.exe"` に置き換えて実行してください。

[ライブラリ](../../src/lib.rs)と[CLI](../../src/main.rs)のテストでは、実際のメモやクラウドの認証情報を使いません。Windows での全件実行には Git for Windows、ローカル NTFS の一時領域、名前付きパイプとループバック通信が必要です。

## 配布と追加テスト

本体のビルドと Rust のテストには Python は不要です。[`probes/`](../../probes/) には、配布ファイルの生成・検証と、ビルドした CLI を使うテストが残っています。

- [配布ファイルの検証](./release-validation.md)には `release_assets.py` と `test_release_assets.py` を使います。
- [GCS のローカルテスト](./live-validation.md#回帰試験の実行)には `live_gcs.py`、`live_gcs_recovery.py` と `fake-gcs-server` を使います。
