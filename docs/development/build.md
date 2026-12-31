# ソースからビルドする

リポジトリ直下で実行します。初めて環境を用意する場合は[必要なツール](#rustの開発環境)を参照してください。

```sh
cargo build --release --locked
```

Windows は `.\target\release\kakikake.exe`、Mac・Linux は `./target/release/kakikake` が作成されます。[ユーザーガイド](../guide/README.md)の `kakikake` をそのパスに置き換えて使います。

## Rustの開発環境

Windows x64 では[Visual StudioのC++ビルドツールとWindows SDK](https://rust-lang.github.io/rustup/installation/windows.html)、[rustup](https://rust-lang.org/tools/install/) を使います。リポジトリ直下で [`rust-toolchain.toml`](../../rust-toolchain.toml) が Rust の stable ツールチェーンと必要なコンポーネントを選びます。VS Codeで開く場合は [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer) を使えます。

```powershell
cargo build --locked
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked
```

Windows で rustup をインストールした直後に `cargo` が見つからないときは、PowerShellを開き直すか、上の `cargo` を `& "$HOME\.cargo\bin\cargo.exe"` に置き換えて実行してください。

[ライブラリ](../../src/lib.rs)と[CLI](../../src/main.rs)のテストでは、実際のメモやクラウドの認証情報を使いません。Windows での全件実行には Git for Windows、ローカル NTFS の一時領域、名前付きパイプとループバック通信が必要です。

### 1Password 連携の検証

`cargo test --locked --test live op::` で[同期キーと復元キーの試験](../../tests/live/op.rs)を実行できます。試験ごとにローカルの一時領域を用意し、`rustc` でビルドした[模擬 CLI](../../tests/fixtures/op.rs)を `--op-exe` で指定します。Document は試験プロセスのメモリで保持します。1Password のインストールやサインインは不要です。

Windows、WSL の Ubuntu、Apple Silicon の Mac で、初回の登録と参加、既存キーの移行、バックアップと復元、保存応答の喪失と再開を確認しました。別途、Windows で作ったテスト用の同期先を WSL と Mac にそれぞれ複製し、模擬 CLI を通じて `.recovery` ファイルなしで参加できること、Vault ID とメモが一致することを確認しました。WSL からは Windows 側の模擬 `op.exe` を起動しました。実際の 1Password サービスには接続していません。

## GitHub Actions で配布ファイルを作る

1. [Build release files](https://github.com/masahide/kakikake/actions/workflows/release.yml) を開いて **Run workflow** を選びます。
2. ブランチを選び、`v0.1.0-preview.4` のように `v` から始まるバージョンを入力して実行します。
3. 完了したら **Artifacts** から `kakikake-<バージョン>` をダウンロードします。保存期間は7日です。

Windows x64、Apple Silicon Mac、Linux x86_64 でビルドとテストを行い、3つのアーカイブ、インストールとアンインストール用のスクリプト4本、`SHA256SUMS` をまとめます。タグや GitHub Releases は作成しません。スクリプトのダウンロード先は、指定したバージョンの公開後に利用できます。

## 配布ツールと追加テスト

本体のビルドと Rust のテストには Python は不要です。[`probes/`](../../probes/) には、配布ファイルの生成・検証と、ビルドした CLI を使うテストが残っています。

- [手動実行のワークフロー](../../.github/workflows/release.yml)は [ビルド](../../probes/build_release.py)と[パッケージ作成](../../probes/package_release.py)に Python 3.13 の標準ライブラリを使います。
- [公開済みのプレビューの検証](./release-validation.md)には `release_assets.py` と `test_release_assets.py` を使います。
- [GCS のローカルテスト](./live-validation.md#回帰試験の実行)には `live_gcs.py`、`live_gcs_recovery.py` と `fake-gcs-server` を使います。
