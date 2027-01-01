# 1Password でキーを管理する

[English](./1password.md) · 日本語

Windows の同期キーを 1Password に保存すると、Mac や WSL に `.recovery` ファイルをコピーせずに参加できます。バックアップの復元キーも、バックアップごとに別の Document アイテムとして保存できます。[対応環境とバージョン](./notes-ja.md#対応環境とバージョン)

1Password を使わない場合は、`--key-file` で[同期](./sync-ja.md)・[バックアップと復元](./restore-ja.md)ができます。既存キーを移す `vault key-upload` のときだけ、`--key-file` と 1Password の引数を一緒に指定します。

[新しく同期を始める](#新しく同期を始める) ／ [手元の同期キーを保存する](#手元の同期キーを保存する) ／ [バックアップと復元](#復元キーをバックアップごとに保存する) ／ [中断からの再開](#保存できたか分からないとき)

## 1Password CLI と ID を準備する

キーを保存する端末と読み込む端末に[公式の 1Password CLI](https://www.1password.dev/cli/get-started) を入れ、デスクトップアプリの開発者設定で CLI 連携を有効にします。保存先は自分だけが読める保管庫を選びます。保存時にはアイテムの作成と読み取りの両方の権限が必要です。

下の例の各 ID は実際の値に置き換えます。Kakikake では英小文字と数字で構成される26文字の ID を指定します。アカウントIDには英大文字も使えます。

| 引数 | 指定するもの | 確認方法 |
| --- | --- | --- |
| `--op-account` | 1Password のアカウントID | `op account list --format json` の [`account_uuid`](https://www.1password.dev/sdks) |
| `--op-vault` | 1Password の保管庫ID | `op vault list --account アカウントID` の ID 欄 |
| `--op-document` | 読み込む Document のアイテムID | Kakikake が保存後に表示する ID。後から調べるときは `op document list --account アカウントID --vault 保管庫ID` |

通常は PATH 上の `op` を使います。実行ファイルを選ぶときは、以下の Kakikake のキー操作に `--op-exe` と信頼できる実行ファイルの絶対パスを追加します。`--preview` と `--confirm` では同じパスを使います。

**WSL で Windows のアプリと連携する場合**は、[公式の WSL 向け手順](https://www.1password.dev/cli/app-integration)に従い Windows 側に CLI をインストールします。WSL で ID を確認するときは `op` の代わりに `op.exe` を使います。Kakikake には、例えば `--op-exe "/mnt/c/Program Files/1Password CLI/op.exe"` のように WSL から見た実際の場所を指定します。

Kakikake は [`op document` の標準入出力](https://www.1password.dev/cli/reference/management-commands/document)を通じてキーを直接やり取りし、保存後に ID で読み戻して一致を確認します。キーの内容をコマンドや環境変数に入力する必要はありません。`op document get` をターミナルで直接実行すると、キーが表示されるおそれがあります。

## 新しく同期を始める

[GitHub の同期先](./sync-ja.md#github-で同期する)を準備し、`OWNER/REPO` を置き換えます。1台目の Windows で次のコマンドを一度だけ実行します。既存のファイルも取り込む場合は `--include-existing` を追加します。

```powershell
kakikake vault init "$HOME/notes" --device Windows --git https://github.com/OWNER/REPO.git --private --op-account アカウントID --op-vault 保管庫ID
```

**別の端末では、1Password のメモから OS に合う1行をコピーします。** `setup init`、`vault init`、`vault key-upload` で GitHub の同期キーを新しく保存すると、Kakikake Sync の Document に Markdown のメモが付きます。

1. 参加する端末で `git`、`gh`、`op` を[準備します](../../README-ja.md#使う端末ごとに準備するもの)。メモの同期先を確認し、GitHub.com なら `gh auth status --hostname github.com` を実行します。未ログインなら `gh auth login --hostname github.com` でログインします。社内サーバーではメモのホスト名を使います。
2. **Windows（PowerShell）** または **Linux / macOS（bash・zsh）** の `kakikake setup join` をコピーします。接続には参加する端末の [Git と GitHub CLI の設定](./setup-ja.md#github-のサーバーを選ぶ)を使います。
3. 保存先を確認して実行します。たとえば登録元が `C:\Users\user\my-notes` なら、参加先の候補は `"$HOME\my-notes"` または `"$HOME/my-notes"` です。両方の環境で安全に使えない名前は `notes` になります。別の場所に変更できます。自動記録を始める場合は `--watch` を追加します。

メモにはリポジトリ URL、フォルダ名、各 ID が含まれます。キーの内容や登録元の絶対パスは含みません。メモを編集できなかったときや、保存済みの Document を使って初回設定を再開したときは、参加コマンドを画面に表示します。メモに参加コマンドがなければ、表示された共通の1行を貼り付けてください。`--json` では `op_note_saved` が `false` のときに `join_command` が返ります。確認のため読み込んだ既存の項目やバックアップには書き込みません。

メモが空でも設定をやり直す必要はありません。別の端末で `kakikake setup` を実行し、「GitHub で同期する」から同じリポジトリと 1Password の保管庫を選ぶと、対応する同期キーを探せます。

手動で参加する場合は、作成時に表示された **Document ID**（`--json` の `op_document`）を使います。Mac では、同じアカウント・保管庫とこの ID を指定します。Kakikake が同期先とキーの対応を確認してから登録します。

```sh
kakikake vault join "$HOME/notes" --device Mac --git git@github.com:OWNER/REPO.git --private --op-account アカウントID --op-vault 保管庫ID --op-document 同期キーのDocumentID
```

WSL では `--device Mac` を `--device WSL` に変え、Windows 側の CLI を使う場合は `--op-exe` を追加します。作業フォルダは Linux 側に置きます。登録後に各端末で [`kakikake watch start`](./sync-ja.md#自動で同期する) を実行します。通常の `watch` や `sync` は端末内のキーを使い、1Password に毎回アクセスしません。

## 手元の同期キーを保存する

すでに同期している端末で、登録した作業フォルダと対応する `.recovery` ファイルを指定します。対象を確認し、表示された確認IDを2行目に入れます。

```sh
kakikake --vault "$HOME/notes" vault key-upload --key-file "$HOME/notes.recovery" --op-account アカウントID --op-vault 保管庫ID --preview
kakikake --vault "$HOME/notes" vault key-upload --key-file "$HOME/notes.recovery" --op-account アカウントID --op-vault 保管庫ID --confirm 確認ID
```

元のファイルと登録情報は残ります。再初期化やキーの再発行は不要です。新たに参加する端末では、表示された Document ID を上の `vault join` で使います。

## 復元キーをバックアップごとに保存する

編集を終えてから、[出力先の条件](./notes-ja.md#バックアップと復元)を確認します。次の例では履歴も含めます。`--preview` で対象と不足の有無を確認し、表示された確認IDで確定します。

```sh
kakikake scan
kakikake backup create --to "$HOME/backup" --history --op-account アカウントID --op-vault 保管庫ID --preview
kakikake backup create --to "$HOME/backup" --history --op-account アカウントID --op-vault 保管庫ID --confirm 確認ID
```

作成のたびに新しい復元キーが発行されます。表示されたバックアップID（`backup_id`）と **復元キーの Document ID**（`op_document`）を組にして控えます。検証と復元には後者を使います。復元先に新しいフォルダ名を指定します。

```sh
kakikake backup verify --from "$HOME/backup" --op-account アカウントID --op-vault 保管庫ID --op-document 復元キーのDocumentID
kakikake restore --from "$HOME/backup" --to "$HOME/restored" --op-account アカウントID --op-vault 保管庫ID --op-document 復元キーのDocumentID
```

`restore --from cloud` で同期先から直接復元する場合は、**同期キーの Document ID** を使います。対応する同期先はローカルのベアリポジトリと GCS エミュレーターです。GitHub からは `vault join` で受け取ります。

## 保存できたか分からないとき

認証のキャンセルや通信の中断があっても、Kakikake はキーファイルへの保存に自動で切り替えません。`op_unavailable` が出たら、実行ファイルの場所、ロック解除、指定した ID と権限を確認します。

`op_unconfirmed` が出たら、作成を繰り返さず、既存の登録、キー、バックアップを残してください。先に 1Password で Document の有無を確認します。タイトルの末尾は Kakikake の識別子です。`--op-document` には 1Password のアイテムIDを指定します。

| 中断した操作 | 再開する方法 |
| --- | --- |
| `vault init` | 同じ端末で下記の手順を使います。`vault init` を繰り返さないでください。 |
| `vault key-upload` | `Kakikake Sync <vault_id>` が見つかったら、上の `key-upload` の両方のコマンドに `--op-document 同期キーのDocumentID` を追加し、新しい確認IDで確定します。既存の Document と手元のキーを照合します。 |
| `backup create` | バックアップ先の `backup-<backup_id>.kk` のファイル名からバックアップIDを確認します。保管庫で `Kakikake Backup <backup_id>` を探し、復元キーの Document ID で `backup verify` を実行します。 |

バックアップ本体の書き込み後にキーを保存するため、認証を取り消した場合などは暗号化したフォルダだけが残ることがあります。復元キーが保存されなかったと確認できた場合、その出力からは復元できません。元の記録を残したまま、権限などを確認し、別の新しいフォルダにバックアップを作り直してください。

### 初回の登録を再開する

登録を始めた端末で、エラーに表示されたタイトル `Kakikake Sync <vault_id>` を保管庫から探します。表示を見失ったら `kakikake --vault "$HOME/notes" vault retry` を実行します。保存が未確認なら再びタイトルを表示し、確認済みなら初回同期を再開します。

アカウントと保管庫は初回に指定したものを使います。実行ファイルを指定した場合は、照合や作成の際にも同じ `--op-exe` を追加します。

| 状況 | コマンド |
| --- | --- |
| Document が見つかった | `kakikake --vault "$HOME/notes" vault retry --op-document 同期キーのDocumentID` で端末に残るキーと照合 |
| **Document が存在しないと確認できた** | `kakikake --vault "$HOME/notes" vault retry --op-create` で同じキーを新しい Document に保存 |
| 保存の確認が済み、初回同期だけが中断した | `kakikake --vault "$HOME/notes" vault retry` で同期を再開 |
