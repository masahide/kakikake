messages! {
    prune(count, bytes) {
        ja: "整理対象のバージョン数 {count}  データサイズ {bytes} バイト　空き容量の増加は未確認です。\n",
        en: "Versions to prune  {count}  Data size  {bytes} bytes  Space savings are unknown.\n",
    }
    prune_item(id, path, size, at) {
        ja: "{id}  {path}  {size} バイト  更新日時 {at}",
        en: "{id}  {path}  {size} bytes  Superseded {at}",
    }
    prune_warning {
        ja: "削除したバージョンの内容は履歴から復元できません。先にバックアップを確認してください。\n",
        en: "Pruned content cannot be restored from history. Check your backups first.\n",
    }
    devices(backend, count, devices) {
        ja: "同期先 {backend} で確認した端末は {count} 台です。\n対象端末  {devices}",
        en: "Devices found at sync destination {backend}  {count}\nAffected devices  {devices}",
    }
    prune_shared {
        ja: "ほかの端末にも次の接続時に整理結果が反映されます。\n",
        en: "Other devices will apply these changes the next time they connect.\n",
    }
    prune_retained {
        ja: "過去のコミット、同期先の旧世代、別に保存したバックアップは残ります。\n",
        en: "Previous commits, older remote generations and separate backups will remain.\n",
    }
    pruned {
        ja: "指定したバージョンの内容を履歴から削除しました。作業ファイルは変更していません。\n",
        en: "Removed the selected versions' contents from history. Working files are unchanged.\n",
    }
    guidance {
        ja: "中断時に .Kakikake-出力未完了.txt があれば未完了です。指定先に平文が残る場合があります。元のファイルを残し、新しい場所でやり直してください。\n",
        en: "If .Kakikake-出力未完了.txt remains after an interruption, the output is incomplete. Plaintext files may remain at the destination. Keep the originals and retry in a new location.\n",
    }
    with_history {
        ja: "あり",
        en: "included",
    }
    without_history {
        ja: "なし",
        en: "excluded",
    }
    with_deleted {
        ja: "含む",
        en: "included",
    }
    without_deleted {
        ja: "含めない",
        en: "excluded",
    }
    incomplete_notice {
        ja: "このフォルダの出力は完了していません。原本と既存の控えを残し、新しい出力先でもう一度実行してください。\r\n",
        en: "Output to this folder is incomplete. Keep the originals and any existing copies. Run the command again with a new destination.\r\n",
    }
    quarantine(file, count) {
        ja: "隔離ID  {file}  このPCの未送信分 {count}件\n",
        en: "Quarantine ID  {file}  Unsent on this device  {count}\n",
    }
    hidden {
        ja: "非表示・救出対象外",
        en: "Hidden and excluded from rescue",
    }
    quarantine_item(index, time, name, size) {
        ja: "{index}  {time}  {name}  {size} バイト",
        en: "{index}  {time}  {name}  {size} bytes",
    }
    rescue_to(path) {
        ja: "救出先  {path}",
        en: "Rescue destination  {path}",
    }
    discard {
        ja: "この隔離IDの未送信の記録本文をすべて破棄します。非表示分も含みます。\n",
        en: "All unsent content under this quarantine ID will be discarded, including hidden records.\n",
    }
    release {
        ja: "救出済みの全件を照合し、この隔離IDの未送信の記録本文を取り除きます。\n",
        en: "All rescued files will be verified before the unsent content under this quarantine ID is removed.\n",
    }
    rescue {
        ja: "表示できる分を暗号化せず新規出力します。隔離は継続します。\n",
        en: "Visible files will be written to a new destination without encryption. Quarantine will remain in effect.\n",
    }
    defer {
        ja: "判断を保留します。--rescue <新規フォルダ> で救出し、内容を確認後に --release <救出先> で解除できます。--discard で破棄できます。\n",
        en: "Decision deferred. Use --rescue <new-folder> to save copies. After checking them, use --release <rescue-folder> to end quarantine. Use --discard to discard the content.\n",
    }
    quarantine_note {
        ja: "作業ファイルは変更せず、配布停止も維持します。後で保存した変更は scan で再び隔離します。完全削除は未完了です。\n",
        en: "Working files will stay unchanged and distribution will remain stopped. Running kakikake scan will quarantine later edits again. Erasure is incomplete.\n",
    }
    rescued {
        ja: "救出した内容を確認してください。隔離は解除していません。\n",
        en: "Check the rescued files. Quarantine remains in effect.\n",
    }
    partial_rescue {
        ja: "非表示の記録は救出していません。隔離を維持します。",
        en: "Hidden records were not rescued. Quarantine remains in effect.",
    }
    quarantine_complete {
        ja: "このPCでの隔離処理を完了しました。\n",
        en: "Quarantine processing is complete on this device.\n",
    }
    restored(time) {
        ja: "{time} の記録を別の場所に復元しました。同期は開始していません。\n",
        en: "Restored the version recorded at {time} to a new location. Sync has not started.\n",
    }
    op_unavailable {
        ja: "1Password CLI を起動できず、復元キーは保存されませんでした。元の記録を残し、実行環境を確認してから新しい出力先にバックアップを作成してください。",
        en: "The 1Password CLI could not start. The recovery key was not saved. Keep the original records, check your setup and create a backup at a new destination.",
    }
    op_uncertain(vault) {
        ja: "暗号化した出力と元の記録を残してください。再作成せず、1Password で「Kakikake Backup {vault}」を探し、その Document ID を --op-document に指定して kakikake backup verify を実行してください。",
        en: "Keep the encrypted output and the original records. Do not create another copy. Find “Kakikake Backup {vault}” in 1Password and run kakikake backup verify with its Document ID as --op-document.",
    }
    options(history, deleted) {
        ja: "履歴 {history}　削除したファイルの記録 {deleted}",
        en: "History  {history}  Deleted files  {deleted}",
    }
    check_backup {
        ja: "暗号化バックアップの記録を確認します。\n",
        en: "Checking records in the encrypted backup.\n",
    }
    export_scope {
        ja: "このPCで記録済みのバージョンが対象です。未記録の変更は含みません。\n",
        en: "Only versions recorded on this device are included. Unrecorded changes are excluded.\n",
    }
    restore_scope {
        ja: "復元元にない未送信の編集は戻せません。\n",
        en: "Unsent edits missing from the source cannot be restored.\n",
    }
    destination(path) {
        ja: "出力予定  {path}",
        en: "Planned destination  {path}",
    }
    key_file(file) {
        ja: "復元キーの保存先  {file}",
        en: "Recovery key file  {file}",
    }
    verify_file {
        ja: "作成後はバックアップと復元キーを指定して kakikake backup verify を実行してください。\n",
        en: "After creation, run kakikake backup verify with the backup and recovery key.\n",
    }
    op_location(account, vault) {
        ja: "復元キーの保存先  1Password  アカウント {account}  保管庫 {vault}",
        en: "Recovery key location  1Password  Account {account}  Vault {vault}",
    }
    backup_id(id) {
        ja: "バックアップID  {id}",
        en: "Backup ID  {id}",
    }
    op_verify {
        ja: "このバックアップ専用の復元キーを新しい Document に保存します。作成後は Document ID を指定して kakikake backup verify を実行してください。\n",
        en: "A new Document will hold the recovery key for this backup only. After creation, run kakikake backup verify with the Document ID.\n",
    }
    plaintext {
        ja: "暗号化されていないファイルを出力します。\n",
        en: "Files will be written without encryption.\n",
    }
    versions(count, size) {
        ja: "対象バージョン数 {count}  データサイズ {size} バイト  同期は開始しません",
        en: "Versions  {count}  Data size  {size} bytes  Sync will not start",
    }
    omitted(reason, count) {
        ja: "確認が必要  {reason}  {count}件",
        en: "Needs review  {reason}  {count}",
    }
    needs_scan {
        ja: "未記録の変更があるか、作業ファイルを読み取れませんでした。出力には記録済みのバージョンだけが含まれます。元のPCで保存を終え、ファイルを読める状態にしてから scan と status を実行し、--preview で再確認してください。",
        en: "There are unrecorded changes or unreadable working files. Only recorded versions are included. Finish saving on the original device, make the files readable, run kakikake scan and kakikake status, then check again with --preview.",
    }
    partial {
        ja: "欠落または競合があります。出力と対象外の理由を確認してください。",
        en: "Some versions are missing or in conflict. Check the output and the reasons for omissions.",
    }
    failed_restore {
        ja: "バックアップの欠損があるため出力先は作成していません。\n",
        en: "The backup is incomplete. No destination was created.\n",
    }
}
