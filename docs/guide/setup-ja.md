# セットアップと自動化

[English](./setup.md) · 日本語

ターミナルで `kakikake setup` を実行します。矢印キーで選び、Enter で決定します。入力欄では Ctrl+U で初期値を消せます。Esc で中止できます。

1. 「GitHub で同期する」「この端末だけで記録する」「設定を管理する」から選びます。
2. 作業フォルダと端末名を指定します。登録済みのフォルダを選ぶと、登録状況を確認するか、中断した設定を再開できます。
3. GitHub で同期する場合は、[GitHub CLI](https://cli.github.com/) にログインし、Git からも接続できるようにします。非公開リポジトリを選ぶか、新しい名前を指定します。一覧にない場合は所有者名とリポジトリ名、または URL を入力できます。
4. 画面で同期先と操作を確認し、[1Password の保管庫](./1password-ja.md)か作業フォルダ外のキーファイルを選びます。既存の同期には、最初の端末で保存した同期キーを使います。
5. 自動記録の有無を選び、内容を確認して開始します。既存のメモの取り込みに同意すると、初回から記録・送信の対象になります。

「設定を管理する」では登録状況の確認、設定の再開、接続の診断、登録と履歴の退避ができます。退避の前に自動記録を停止してください。

## 同期先を選ぶとどうなるか

最初の端末でも、別の端末でも「GitHub で同期する」から始めます。1Password の保管庫を開く前に、選んだリポジトリに応じて次の操作を案内します。別のリポジトリを選び直すこともできます。

| GitHub の状態 | 次の操作 |
| --- | --- |
| 名前が見つからない | 名前とアクセス権を確認します。新規作成を選ぶと、最終確認後に非公開で作成します。 |
| 空、または空の初回コミットが1件だけ | そのまま同期を始められます。既存の `main` はそのまま残ります。 |
| README などのファイルや履歴がある | 共有相手や Actions の設定を確認して続行すると、同期専用の `kakikake-v1` ブランチだけを追加します。既存のファイル、ブランチ、タグは変更しません。 |
| `kakikake-v1` がある | 同期キーを照合して既存の同期に参加します。独立した同期を始めるには別のリポジトリを選びます。 |

公開・内部公開・アーカイブ済みのリポジトリは利用できません。再インストール後も GitHub 側に同期が残っていれば、元のキーで参加できます。手元のメモを混ぜたくない場合は、空の作業フォルダを指定してください。

## AI エージェントやスクリプトで使う

以下は Windows で作成し、別の端末から参加する例です。`OWNER/REPO` を置き換えます。作成済みなら `--create-private-repo` を省きます。SSH を使う場合は `--ssh` を追加します。

```powershell
kakikake setup init "$HOME/notes" --github OWNER/REPO --create-private-repo --1password --include-existing --watch --non-interactive --json
```

```sh
kakikake setup join "$HOME/notes" --github OWNER/REPO --1password --watch --non-interactive --json
```

`--non-interactive` または `--json` で端末の対話入力を省きます。1Password のアプリでは本人確認が必要な場合があります。`setup init` と `setup join` の `--dry-run` は取り込み予定とキーの保存先を確認します。GitHub の状態は実行時に確認します。

`init` と `join` は指定した操作だけを実行します。`init` で既存のファイルや履歴があると、非対話実行では `confirmation_required`（終了コード 5）で停止します。同期先を確認して `--yes` を追加してください。空の初回コミットだけなら不要です。`--yes` を指定しても既存の同期は上書きしません。`step` が `github` なら `error.reason` と `next_action.hint` を確認します。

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
