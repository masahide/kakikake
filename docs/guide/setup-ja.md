# セットアップと自動化

[English](./setup.md) · 日本語

ターミナルで `kakikake setup` を実行します。矢印キーで選び、Enter で決定します。質問の下に選んだ内容が残るので、上にスクロールして確認できます。Esc で中止できます。

1. 「GitHub で同期する」「この端末だけで記録する」「設定を管理する」から選びます。
2. **記録するファイルを保存するフォルダ**を指定します。コマンドを実行した場所でよければ Enter、変更する場合は Ctrl+U で初期値を消してパスを入力します。既存の同期に参加する場合は、この端末でファイルを受け取る場所になります。端末名は履歴で変更元を見分けるための名前です。
3. GitHub で同期する場合は、[GitHub CLI](https://cli.github.com/) にログインし、Git からも接続できるようにします。ログイン中のサーバーが複数あれば、まず1つ選びます。非公開リポジトリを選ぶか、新しい名前や URL を指定します。
4. 画面で同期先と操作を確認し、[1Password の保管庫](./1password-ja.md)か作業フォルダ外のキーファイルを選びます。既存の同期には、最初の端末で保存した同期キーを使います。
5. 自動記録の有無を選び、内容を確認して開始します。既存のメモの取り込みに同意すると、初回から記録・送信の対象になります。

登録済みのフォルダを指定すると、登録状況を確認するか、中断した設定を再開できます。「設定を管理する」からは接続の診断や登録と履歴の退避もできます。退避の前に自動記録を停止してください。

## GitHub のサーバーを選ぶ

最初の端末と参加する端末のそれぞれで [Git と GitHub CLI を準備](../../README-ja.md#使う端末ごとに準備するもの)します。`gh` は非公開リポジトリと同期ブランチの確認に、`git` は実際の送受信に使います。Git で接続できる端末でも、セットアップ時には GitHub CLI へのログインが必要です。

GitHub.com では以下で確認します。GitHub Enterprise Server では `github.com` を実際のホスト名に置き換えてください。

```sh
git --version
gh --version
gh auth status --hostname github.com
```

[ログイン状態](https://cli.github.com/manual/gh_auth_status)を確認し、未ログインのときだけ次を実行します。

```sh
gh auth login --hostname github.com
```

ログイン後は、元の `kakikake setup` または 1Password メモの `setup join` を再実行します。登録前に止まった場合、`setup resume` は不要です。

確認画面の **GitHub** はリポジトリのページです。同期先を選ぶと、Kakikake はその端末の Git で送受信します。SSH と HTTPS を選ぶ質問はありません。

一覧、リポジトリ名、Web ページの URL から設定するときは、サーバーごとの [GitHub CLI の `git_protocol`](https://cli.github.com/manual/gh_config) を使って Git に渡す URL を決めます。未設定なら HTTPS です。Git の URL 書き換えと認証には[この端末の Git 設定](./notes-ja.md#同期先)を使います。

特定の URL を使う場合は `git@ghe.example.com:OWNER/REPO.git` または `https://ghe.example.com/OWNER/REPO.git` のようにクローン用 URL を入力します。ホスト名にはポート番号やパスを付けず、URL にパスワードやトークンを含めないでください。

`~/.ssh/config` の `Host work.github.com` に `HostName github.com` を設定している場合は、`--github work.github.com/OWNER/REPO` や `--github git@work.github.com:OWNER/REPO.git` を使えます。Git は SSH の別名を使って鍵を選び、GitHub CLI は `HostName` のサーバーを照会します。

職場と個人で GitHub アカウントを使い分けている場合は、既存同期のリポジトリが非公開であることを確認し、参加コマンドに `--git-only --private` を追加できます。この方法では GitHub CLI によるログインとリポジトリの照会を省き、Git で取得した同期ブランチを元の同期キーで検証します。1Password メモからコマンドをコピーした場合は、`--github` の値をその端末の SSH URL に差し替え、保管庫と Document の指定を引き継ぎます。

```sh
kakikake setup join "$HOME/notes" --github git@work.github.com:OWNER/REPO.git --git-only --private --1password
```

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

以下は Windows で作成し、別の端末から参加する例です。`github.com` と `OWNER/REPO` を同期先に合わせて置き換えます。作成済みなら `--create-private-repo` を省きます。`--ssh` を指定すると、Git に SSH 用の URL を渡します。

```powershell
kakikake setup init "$HOME\notes" --github https://github.com/OWNER/REPO --create-private-repo --1password --include-existing --watch --non-interactive --json
```

```sh
kakikake setup join "$HOME/notes" --github https://github.com/OWNER/REPO --1password --watch --non-interactive --json
```

`--github HOST/OWNER/REPO` でも指定できます。コマンド引数でホスト名を省略した `--github OWNER/REPO` は GitHub.com を指します。対話画面での手入力は、選んだサーバーが初期値です。JSON の `github_url` は Web ページの URL、`git_protocol` は Git に渡す URL の方式です。Git による書き換え前の値です。診断では `github_hosts` を確認できます。

`--non-interactive` または `--json` で端末の対話入力を省きます。1Password のアプリでは本人確認が必要な場合があります。`setup init` と `setup join` の `--dry-run` は取り込み予定とキーの保存先を確認します。GitHub の状態は実行時に確認します。

`init` と `join` は指定した操作だけを実行します。`init` で既存のファイルや履歴があると、非対話実行では `confirmation_required`（終了コード 5）で停止します。同期先を確認して `--yes` を追加してください。空の初回コミットだけなら不要です。`--yes` を指定しても既存の同期は上書きしません。`step` が `github` なら `error.reason` と `next_action.hint` を確認します。

アカウントが1つなら自動選択します。保管庫の既定は `Private` です。選択が必要な場合は `--op-account` と `--op-vault-name` または `--op-vault` を使います。参加時は保管庫内の Kakikake Sync という名前の Document から同期先を検証できるものを探します。候補が32件を超える場合や複数一致した場合は `--op-document` を指定します。WSL では PATH 上の op、次に op.exe を探します。`--op-exe` で絶対パスを指定できます。

## 中断したとき

```sh
kakikake setup doctor --json
kakikake setup status "$HOME/notes" --json
kakikake setup resume "$HOME/notes" --non-interactive --json
```

`step` が `github` なら、登録やキーの作成をやり直す前に `error.reason` と `next_action.hint` を確認します。

| `error.reason` | 対処 |
| --- | --- |
| `github_cli_missing` | GitHub CLI をインストールし、同じターミナルで `gh --version` を確認します。 |
| `github_host_login_required` | 画面に表示された `gh auth login --hostname …` で対象サーバーにログインします。 |
| `github_auth_status_unavailable` | 通信環境を確認し、`gh auth status` でログイン状態を、`gh --version` で GitHub CLI のバージョンを確認します。 |
| `github_repository_unavailable` | ネットワークとリポジトリのアクセス権を確認します。 |

初回同期の認証で止まったら、表示された `git ls-remote` を実行して、同じリポジトリを読み取れるか確認します。初回送信には書き込み権限も必要です。Git の設定を直して `setup resume` を実行すると、登録した URL と同期キーを使って続行します。

`kakikake setup doctor` は `git` と `gh` の有無、GitHub のログイン状態、1Password のアカウント取得を確認します。JSON の `github_cli` は `gh` の有無、`github` は有効なログインの有無、`github_hosts` はログイン済みのサーバー一覧です。JSON の `status`、`step`、`next_action` と終了コードを確認します。登録済みのキーがあるときは再開時に照合します。作成の応答が失われた場合も、同じ Document があればそのまま再開できます。保管庫に対象がないと確認した場合だけ `resume` に `--op-create` を追加します。初期設定で指定した `--watch` は再開時にも適用されます。

## テスト用の登録を退避する

自動記録を停止し、退避する登録の Vault ID を確認してから実行します。

```sh
kakikake --vault "$HOME/notes" watch stop
kakikake setup reset "$HOME/notes" --dry-run --json
kakikake setup reset "$HOME/notes" --vault-id VAULT_ID --yes --non-interactive --json
```

`reset` はこの端末の登録、ローカル履歴と端末内のキーを管理領域内の `archive` に表示された場所へ移動します。作業ファイル、外部のキーファイル、GitHub と 1Password のデータは保持されます。
