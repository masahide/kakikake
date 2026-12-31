# セットアップと自動化

[English](./setup.md) · 日本語

ターミナルで `kakikake setup` を実行します。矢印キーで選び、Enter で決定します。入力欄では Ctrl+U で初期値を消せます。Esc で中止できます。

1. 新しく同期する、別の端末で参加する、この端末だけで記録する、のいずれかを選びます。
2. 作業フォルダと端末名を指定します。既存のメモを含めると、初回から記録・送信の対象になります。
3. GitHub で同期する場合は [GitHub CLI](https://cli.github.com/) にログインし、Git からも接続できるようにしておきます。同期専用の空の非公開リポジトリを選ぶか作成します。既存の同期に参加するときは同じリポジトリを選びます。候補にない場合は所有者とリポジトリ名を入力します。
4. [1Password CLI との連携](./1password-ja.md)を有効にし、自分だけが読める保管庫を選びます。ファイルで管理する場合は作業フォルダの外に同期キーを置きます。
5. 自動記録の有無を選び、内容を確認して開始します。1Password の本人確認が出たら承認します。

登録済みのフォルダは、最初の画面で「登録状況を確認する」「中断した設定を再開する」「この端末の登録と履歴を退避する」を選ぶと一覧から指定できます。退避の前に自動記録を停止してください。

## AI エージェントやスクリプトで使う

以下は Windows で作成し、別の端末から参加する例です。`OWNER/REPO` を置き換えます。作成済みなら `--create-private-repo` を省きます。SSH を使う場合は `--ssh` を追加します。

```powershell
kakikake setup init "$HOME/notes" --github OWNER/REPO --create-private-repo --1password --include-existing --watch --non-interactive --json
```

```sh
kakikake setup join "$HOME/notes" --github OWNER/REPO --1password --watch --non-interactive --json
```

`--non-interactive` または `--json` で端末の対話入力を省きます。1Password のアプリでは本人確認が必要な場合があります。`--dry-run` は作成前にローカルの取り込み予定とキーの保存先を確認します。GitHub の公開範囲は実行時に確認します。

アカウントが1つなら自動選択します。保管庫の既定は `Private` です。選択が必要な場合は `--op-account` と `--op-vault-name` または `--op-vault` を使います。参加時は保管庫内の Kakikake Sync という名前の Document から同期先を検証できるものを探します。候補が32件を超える場合や複数一致した場合は `--op-document` を指定します。WSL では PATH 上の op、次に op.exe を探します。`--op-exe` で絶対パスを指定できます。

## 中断したとき

```sh
kakikake setup doctor --json
kakikake setup status "$HOME/notes" --json
kakikake setup resume "$HOME/notes" --non-interactive --json
```

`doctor` は Git の有無、GitHub の認証、1Password のアカウント取得を確認します。JSON の `status`、`step`、`next_action` と終了コードを確認します。登録済みのキーがあるときは再開時に照合します。作成の応答が失われた場合も、同じ Document があればそのまま再開できます。保管庫に対象がないと確認した場合だけ `resume` に `--op-create` を追加します。初期設定で指定した `--watch` は再開時にも適用されます。

## テスト用の登録を退避する

自動記録を停止し、退避する登録の Vault ID を確認してから実行します。

```sh
kakikake --vault "$HOME/notes" watch stop
kakikake setup reset "$HOME/notes" --dry-run --json
kakikake setup reset "$HOME/notes" --vault-id VAULT_ID --yes --non-interactive --json
```

`reset` はこの端末の登録、ローカル履歴と端末内のキーを管理領域内の `archive` に表示された場所へ移動します。作業ファイル、外部のキーファイル、GitHub と 1Password のデータは保持されます。
