# ソースからビルドする

[English](./build.md) · 日本語

リポジトリ直下で実行します。初めて環境を用意する場合は[必要なツール](#rustの開発環境)を参照してください。

```sh
cargo build --release --locked
```

Windows は `.\target\release\kakikake.exe`、Mac・Linux は `./target/release/kakikake` が作成されます。[ユーザーガイド](../guide/README-ja.md)の `kakikake` をそのパスに置き換えて使います。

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

Windows、WSL の Ubuntu、Apple Silicon の Mac で、初回の登録と参加、手元の同期キーの保存、バックアップと復元、保存応答の喪失と再開を確認しました。別途、Windows で作ったテスト用の同期先を WSL と Mac にそれぞれ複製し、模擬 CLI を通じて `.recovery` ファイルなしで参加できること、Vault ID とメモが一致することを確認しました。WSL からは Windows 側の模擬 `op.exe` を起動しました。実際の 1Password サービスには接続していません。

### CLI の表示と翻訳を更新する

メッセージは [`src/cli/i18n/`](../../src/cli/i18n/) に英語と日本語を対にして書きます。`messages!` マクロでは両方の訳が必須で、名前付き引数の過不足はコンパイル時に検査されます。利用者のデータや ID は翻訳する文言と分けます。[コマンド別ヘルプ](../../src/live/help/)も両言語を更新します。全体のヘルプ [`help.txt`](../../src/live/help.txt) と [`help-ja.txt`](../../src/live/help-ja.txt) は配布物に同梱するガイドにも使われます。

Markdown は標準のファイル名を英語版とし、日本語版は `.md` の直前に `-ja` を付けます。各ページの冒頭で別言語版にリンクします。CLI は `cargo test --locked`、ガイドと配布物は `cargo test --locked --manifest-path probes/Cargo.toml` で確認できます。

## GitHub Actions で配布ファイルを作る

[Build and release](https://github.com/masahide/kakikake/actions/workflows/release.yml) は Windows x64、Apple Silicon Mac、Linux x86_64 でビルドとテストを行います。全環境で成功したら、アーカイブ3個、インストールとアンインストール用のスクリプト4本、`SHA256SUMS` の計8ファイルを作り、[内容を照合](./release-validation-ja.md)します。

### タグを push して公開する

正式版を追加する前に、直前の正式版の配布物を照合し、`probes/src/release/previous.txt` に未登録なら1行追加します。各列はタグ、Windows 実行ファイル、ライセンス表示、日本語ガイド、英語ガイド、Linux アーカイブ、Linux 実行ファイル、Mac アーカイブ、Mac 実行ファイルの順です。タグ以外は SHA-256 の小文字表記で、英語ガイドがない場合は `-` にします。生成される4本のスクリプトはこの一覧から旧版を確認します。

公開するコミットに新しいタグを付け、そのタグを push します。例えば、現在のコミットから `v0.2.0` を公開するには次のように実行します。

```sh
git tag v0.2.0
git push origin refs/tags/v0.2.0
```

検証が通ると、同じタグの [GitHub Release](https://github.com/masahide/kakikake/releases) に8ファイルが添付されます。ビルド中にタグの参照先が変わると公開を中止します。

- `v0.2.0` などの正式版は、現在の正式版より新しい場合に [README のインストール手順](../../README-ja.md#インストール)が参照する `latest` を更新します。初回の正式版も対象です。
- `v0.2.0-preview.1` など、ハイフン以降に識別子を付けた版はプレリリースとして公開し、`latest` は変更しません。

### 公開せずに確認する

**Run workflow** でブランチとバージョンを指定します。手動実行ではタグもリリースも作成しません。**Artifacts** から `kakikake-<バージョン>` を7日間ダウンロードできます。生成したインストーラーが参照するアーカイブの URL は、そのバージョンの公開後に利用できます。

## 配布ツールと追加テスト

配布ファイルの生成・検証と、ビルド済み CLI を使う追加テストは [Rust の開発用ツール](../../probes/README-ja.md)にまとめています。本体とは別の `Cargo.toml` と `Cargo.lock` を使います。

- [ワークフロー](../../.github/workflows/release.yml)は各 OS でツールのテストと[ビルド](../../probes/src/release/build.rs)を実行し、Linux で3環境分を[パッケージにまとめます](../../probes/src/release/mod.rs)。
- [配布ファイルの検証](./release-validation-ja.md)では、ダウンロードした8ファイルの照合と各 OS でのインストールを確認します。
- [GCS のローカルテスト](./live-validation.md#回帰試験の実行)には `live-gcs`、`live-gcs-recovery` と `fake-gcs-server` を使います。
