messages! {
    already_saved {
        ja: "保存済みの依頼を確認",
        en: "Request already saved",
    }
    saved {
        ja: "このPCに保存済み",
        en: "Saved on this device",
    }
    not_set {
        ja: "未設定",
        en: "Not set",
    }
    scan(recorded, held) {
        ja: "新しい記録 {recorded}件　保留 {held}件\n",
        en: "New records  {recorded}  On hold  {held}\n",
    }
    candidates(refs) {
        ja: "記録上の候補  {refs}\n",
        en: "Recorded candidates  {refs}\n",
    }
    add_preview(path, summary, token) {
        ja: "プレビュー  {path}（まだ保存していません）\n{summary}\n確認ID  {token}\n",
        en: "Preview  {path} (not yet saved)\n{summary}\nConfirmation ID  {token}\n",
    }
    excluded {
        ja: "同期対象外",
        en: "Excluded from sync",
    }
    receipt(path, version, saved, note, request) {
        ja: "{path}  {version}  {saved}・{note}\nリクエストID  {request}\n",
        en: "{path}  {version}  {saved} · {note}\nRequest ID  {request}\n",
    }
    registered(device, kind, count) {
        ja: "{device} に登録しました（{kind}）。記録 {count}件\n自動記録を始めるには kakikake watch start を実行してください。\n",
        en: "Registered {device} ({kind}). Records  {count}\nRun kakikake watch start to record changes automatically.\n",
    }
    no_folders {
        ja: "登録済みのフォルダはありません。\n",
        en: "No folders are registered.\n",
    }
    unreadable_folders {
        ja: "一部の登録を読み取れませんでした。",
        en: "Some registrations could not be read.",
    }
    unreadable_count(unreadable) {
        ja: "登録を {unreadable} 件読み取れませんでした。\n",
        en: "Unreadable registrations  {unreadable}\n",
    }
    none {
        ja: "指定なし",
        en: "None",
    }
    scope(path, directories, rules, sync_ignore, excluded) {
        ja: "デフォルトのメモ  {path}\n標準で記録しない項目  ドットで始まる名前、一時ファイル、{directories} など\n.kakikakeignore  {rules} 件のルール／ファイルの同期 {sync_ignore}\n同期だけを除外（--exclude）  {excluded}\n",
        en: "Default note  {path}\nIgnored by default  Names starting with a dot, temporary files, {directories} and others\n.kakikakeignore  {rules} rules / file sync {sync_ignore}\nExcluded from sync only (--exclude)  {excluded}\n",
    }
    on {
        ja: "有効",
        en: "enabled",
    }
    off {
        ja: "無効",
        en: "disabled",
    }
    scope_history {
        ja: "--exclude で除外中のバージョンは、対象に戻しても自動送信しません。現在のバージョンを送るには kakikake vault scope --send-current <バージョンID> --preview を使います。\n除外前に送信したバージョンは同期先に残ります。\n",
        en: "Versions recorded while excluded with --exclude are not uploaded automatically when you include the path again. To send the current version, run kakikake vault scope --send-current <version-id> --preview.\nVersions sent before exclusion remain at the sync destination.\n",
    }
    send_current(path, reference, bytes, backend, ticket) {
        ja: "除外していた {path} の現在のバージョン {reference}（{bytes} バイト）だけを {backend} への送信対象に戻します。過去のバージョンは送信しません。\n確認ID  {ticket}\n",
        en: "Only the current version of {path}, {reference} ({bytes} bytes), will be queued for upload to {backend}. Older versions will stay excluded.\nConfirmation ID  {ticket}\n",
    }
    queued(reference) {
        ja: "{reference} を送信待ちにしました。到着は status で確認できます。\n",
        en: "Queued {reference} for upload. Run kakikake status to check delivery.\n",
    }
    op_pending_init {
        ja: "保管庫でタイトルを確認し、vault retry --op-document <ID> で照合してください。未作成と確認した場合だけ vault retry --op-create で同じキーを保存できます。",
        en: "Find this title in your 1Password vault and verify it with vault retry --op-document <ID>. Only use vault retry --op-create to save the same key if you have confirmed that the Document was never created.",
    }
    op_pending_upload {
        ja: "元のファイルを残し、保管庫でタイトルを確認してください。vault key-upload に --op-document <ID> を追加して照合できます。",
        en: "Keep the original file and look for this title in your 1Password vault. Add --op-document <ID> to vault key-upload to verify it.",
    }
    op_match(id) {
        ja: "Document {id} と照合します",
        en: "verify against Document {id}",
    }
    op_save {
        ja: "新しい Document に保存します",
        en: "save as a new Document",
    }
    op_upload(vault, action, account, store, token) {
        ja: "同期キー Kakikake Sync {vault} を 1Password の{action}。元のファイルは残ります。\nアカウント {account}  保管庫 {store}\n確認ID  {token}\n",
        en: "Sync key Kakikake Sync {vault} in 1Password — {action}. The original file will be kept.\nAccount  {account}  Vault  {store}\nConfirmation ID  {token}\n",
    }
    op_verified {
        ja: "同期キーを照合しました。元のファイルは残っています。\n",
        en: "Sync key verified. The original file was kept.\n",
    }
    op_join_note(repository, folder, windows, unix) {
        ja: r#"## 別の端末で同期に参加

- **同期先**　{repository}
- **参加する端末の保存先**　ホームの `{folder}`（変更可）

### Windows（PowerShell）

```
{windows}
```

### Linux / macOS（bash・zsh）

```
{unix}
```"#,
        en: r#"## Join from another device

- **Repository** {repository}
- **Folder on this device** `{folder}` in your home directory (change as needed)

### Windows (PowerShell)

```
{windows}
```

### Linux / macOS (bash or zsh)

```
{unix}
```"#,
    }
    op_note_saved {
        ja: "Windows と Linux / macOS 用の参加コマンドを 1Password のメモに保存しました。\n",
        en: "The 1Password notes contain join commands for Windows and Linux / macOS.\n",
    }
    op_note_manual(command) {
        ja: "同期キーは保存済みです。1Password のメモに参加コマンドがあるか確認できませんでした。\nメモに次の行がなければ貼り付けてください。\n{command}\n",
        en: "The sync key was saved. Kakikake could not confirm the join command in the 1Password notes.\nIf the following command is missing, paste it into the notes.\n{command}\n",
    }
    document(account, vault, document) {
        ja: "1Password  アカウント {account}  保管庫 {vault}  Document {document}\n",
        en: "1Password  Account {account}  Vault {vault}  Document {document}\n",
    }
}
