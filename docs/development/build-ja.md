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

Markdown は標準のファイル名を英語版とし、日本語版は `.md` の直前に `-ja` を付けます。各ページの冒頭で別言語版にリンクします。CLI は `cargo test --locked`、ガイドと配布物は `cargo test --locked --manifest-path devtools/Cargo.toml` で確認できます。

## GitHub Actions で配布ファイルを作る

### 正式版またはプレリリースを公開する

1. プルリクエストの **Build and test** で Windows x64、Apple Silicon Mac、Linux x86_64 の検証結果を確認し、レビュー済みの変更を `main` にマージします。この時点で公開は行いません。
2. [Actions の Publish](https://github.com/masahide/kakikake/actions/workflows/publish.yml) で **Run workflow** を選び、`main` と未使用の版（例 `v1.2.3`）を指定します。プレリリースなら `v1.2.3-preview.1` のように指定します。

GitHub CLI で2番目の操作を行う場合も、同じ [Publish](../../.github/workflows/publish.yml) を呼び出します。

```sh
gh workflow run publish.yml --ref main -f version=v1.2.3
```

実行時のコミットから3環境分をビルドし、各環境で導入・更新・削除を試験します。すべて合格したらタグを作り、アーカイブ3個、`install.ps1`、`install.sh`、`SHA256SUMS` の計6点を下書きに添付します。[公開処理](../../.github/scripts/publish.py)がタグの参照先と添付ファイルのハッシュを再確認してから公開し、結果を実行概要に表示します。新しい正式版だけが `latest` を更新します。

版番号の前後の空白は自動で取り除きます。版番号を訂正する場合は **Run workflow** から新しく実行してください。**Re-run failed jobs** は元の入力を引き継ぎます。

通信の中断など、同じ入力で再試行する場合は **Re-run failed jobs** を使います。同じコミット・同じ内容の添付ファイルは再利用します。タグが別のコミットを指す場合や、同名の添付と内容が異なる場合は作業を止めます。公開済みの版は書き換えず、修正は新しい版に含めてください。

### 公開せずに確認する

[Build and test](https://github.com/masahide/kakikake/actions/workflows/release.yml) を手動で実行します。ブランチと検証用の版を選ぶと、公開と同じ試験が実行されます。タグもリリースも作成しません。**Artifacts** の `kakikake-<バージョン>` は7日間保存されます。未公開版の導入は[ローカルの配布試験](./release-validation-ja.md)を使います。

## 開発ツールと追加テスト

ビルド、配布ファイルの生成・検証、ビルド済み CLI を使う追加テストは [`kakikake-devtools`](../../devtools/README-ja.md) にまとめています。本体とは別の `Cargo.toml` と `Cargo.lock` を使います。

- [ワークフロー](../../.github/workflows/release.yml)は各 OS でツールのテストと[ビルド](../../devtools/src/release/build.rs)を実行し、Linux で3環境分を[パッケージにまとめます](../../devtools/src/release/mod.rs)。
- [配布ファイルの検証](./release-validation-ja.md)では、ダウンロードした6ファイルの照合と各 OS でのインストールを確認します。
- [GCS のローカルテスト](./live-validation.md#回帰試験の実行)には `live-gcs`、`live-gcs-recovery` と `fake-gcs-server` を使います。
