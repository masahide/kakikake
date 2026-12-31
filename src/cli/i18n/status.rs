messages! {
    checked(time) {
        ja: "同期先の最終確認  {time}",
        en: "Last sync check  {time}",
    }
    possible_key {
        ja: "復元キーや端末用キーの可能性があります",
        en: "Possible recovery key or device key",
    }
    possible_credentials {
        ja: "認証情報の可能性",
        en: "Possible credentials",
    }
    encoding {
        ja: "文字コードを判定できません",
        en: "Unknown text encoding",
    }
    unsupported_format {
        ja: "未対応のファイル形式",
        en: "Unsupported file format",
    }
    test_rule {
        ja: "テスト用の検出規則",
        en: "Test detection rule",
    }
    detected {
        ja: "検出あり",
        en: "Content flagged",
    }
    line(n) {
        ja: "  {n}行目",
        en: "  Line {n}",
    }
    pruned {
        ja: "このバージョンの内容は履歴の整理で削除されました。\n",
        en: "The contents of this version were removed when history was pruned.\n",
    }
    recorded_version(id) {
        ja: "記録済みのバージョン  {id}  作業ファイルとは比較していません。\n",
        en: "Recorded version  {id}  The working file has not been compared.\n",
    }
    version(id, reason) {
        ja: "バージョン  {id}  {reason}",
        en: "Version  {id}  {reason}",
    }
    held(id, label) {
        ja: "送信保留  {id}  {label}",
        en: "Upload on hold  {id}  {label}",
    }
    received {
        ja: "受信・記録済み",
        en: "Received and recorded",
    }
    recorded {
        ja: "記録済み",
        en: "Recorded",
    }
    local(local, saved, at) {
        ja: "ローカル  {local}  {saved}  {at}",
        en: "Local device  {local}  {saved}  {at}",
    }
    excluded {
        ja: "対象外",
        en: "Excluded",
    }
    unconfirmed_upload {
        ja: "送信未確認",
        en: "Upload unconfirmed",
    }
    remote(id, label) {
        ja: "同期先  {id}  {label}",
        en: "Sync destination  {id}  {label}",
    }
    receipt(name, t) {
        ja: "{name}  設定は未確認  受信確認  {t}",
        en: "{name}  Scope unknown  Received  {t}",
    }
    no_receipt(name) {
        ja: "{name}  設定は未確認  受信は未確認",
        en: "{name}  Scope unknown  Receipt unconfirmed",
    }
    no_peers {
        ja: "別のPCでの受信は未確認です。\n",
        en: "Receipt on another device has not been confirmed.\n",
    }
    identity_unknown {
        ja: "同名ファイルの置き換えを確認してください",
        en: "Check whether the same-name replacement is the same document",
    }
    identity_changed {
        ja: "ファイルの実体が変わりました",
        en: "The file identity has changed",
    }
    identity_conflict {
        ja: "名前と実体が別々のファイルに一致しました",
        en: "The name and file identity match different files",
    }
    deletion_pending {
        ja: "削除を保留しています",
        en: "Deletion on hold",
    }
    write_in_doubt {
        ja: "書き込み結果が未確定です。追記を繰り返さないでください",
        en: "The write is unconfirmed. Do not append again",
    }
    conflict {
        ja: "複数のバージョンが競合しています",
        en: "Multiple versions conflict",
    }
    path_occupied {
        ja: "同じパスに別のファイルがあります",
        en: "Another file occupies this path",
    }
    remote_move {
        ja: "別のPCでの移動を確認してください",
        en: "Review the move on the other device",
    }
    local_edit {
        ja: "このPCでの変更を確認してください",
        en: "Review the changes on this device",
    }
    not_downloaded {
        ja: "このPCにまだダウンロードされていないバージョンがあります",
        en: "Some versions have not been downloaded to this device",
    }
    scope_excluded {
        ja: "このPCの同期対象外です",
        en: "Outside the sync scope on this device",
    }
    excluded_parent {
        ja: "元のバージョンが同期対象外のため、ダウンロードできません",
        en: "Cannot download because the parent version is excluded from sync",
    }
    version_changed {
        ja: "作業ファイルと履歴のバージョンが異なります",
        en: "The working file differs from the recorded version",
    }
    resaving {
        ja: "保存中か、安定して読み取れません",
        en: "The file is being saved or cannot be read consistently",
    }
    access_denied {
        ja: "読み取りを拒否されました",
        en: "Read access denied",
    }
    scan_failed {
        ja: "表示できないバージョンがあります",
        en: "Some versions cannot be displayed",
    }
    auth_expired {
        ja: "認証切れまたは権限不足",
        en: "Sign-in expired or permissions are insufficient",
    }
    cloud_full {
        ja: "同期先の空き容量不足または利用制限",
        en: "The sync destination is out of space or a quota has been reached",
    }
    sync_unavailable {
        ja: "同期先を確認できません",
        en: "Cannot reach the sync destination",
    }
    sync_paused {
        ja: "同期を一時停止しています",
        en: "Sync is paused",
    }
    verification_failed {
        ja: "同期先の内容を検証できません",
        en: "Cannot verify the data at the sync destination",
    }
    unverifiable {
        ja: "確認できません",
        en: "Cannot verify",
    }
    sign_in {
        ja: "同期先の権限を確認し、再認証してください。",
        en: "Check permissions at the sync destination and sign in again.",
    }
    retry {
        ja: "kakikake sync で再試行してください。",
        en: "Run kakikake sync to try again.",
    }
    check_quota {
        ja: "同期先の空き容量を確保し、利用制限を確認してください。",
        en: "Free up space at the sync destination and check your quota.",
    }
    retry_upload {
        ja: "kakikake sync で送信を再試行してください。",
        en: "Run kakikake sync to retry the upload.",
    }
    resume {
        ja: "同期範囲を確認し、kakikake sync resume で再開できます。",
        en: "Check the sync scope and run kakikake sync resume to continue.",
    }
    check_key {
        ja: "同期先とキーを確認してください。既存の保存先は初期化しないでください。",
        en: "Check the sync destination and key. Do not reinitialize existing storage.",
    }
    reconnect {
        ja: "接続と同期先を確認し、kakikake sync で再試行してください。",
        en: "Check your connection and sync destination, then run kakikake sync to retry.",
    }
    quarantined(id) {
        ja: "  隔離中  {id}  未送信の変更または保留があります。sync resolve {id} --preview で選択肢を確認できます。",
        en: "  Quarantined  {id}  There are unsent changes or holds. Run kakikake sync resolve {id} --preview to review your options.",
    }
    distribution(pending, retired) {
        ja: "配布停止処理中 {pending}件  配布停止済み {retired}件  完全削除は未完了です。",
        en: "Stopping distribution  {pending}  Distribution stopped  {retired}  Erasure is incomplete.",
    }
    stopping(id) {
        ja: "  処理中  {id}  登録結果は未確認",
        en: "  In progress  {id}  Stop request unconfirmed",
    }
    retired(id) {
        ja: "  配布停止済み  {id}",
        en: "  Distribution stopped  {id}",
    }
    git_retained {
        ja: "各PCの作業ファイルやGitの過去のコミットに記録が残ります。\n",
        en: "Working files remain on each device and earlier Git commits retain the history.\n",
    }
    erasure_unconfirmed {
        ja: "各PCの作業ファイルや同期先の旧世代、保持中のデータの消去は未確認です。\n",
        en: "Erasure of working files, older remote generations and retained data is unconfirmed.\n",
    }
    file_conflict(file) {
        ja: "競合中  {file}",
        en: "Conflict  {file}",
    }
    folder(root) {
        ja: "対象フォルダ  {root}\n",
        en: "Working folder  {root}\n",
    }
    storage(used, history, reclaimable) {
        ja: "履歴データベースと関連ファイル {used} バイト　過去のバージョン {history} バイト　整理対象 {reclaimable} バイト",
        en: "History database and related files  {used} bytes  Past versions  {history} bytes  Eligible for pruning  {reclaimable} bytes",
    }
    available(bytes) {
        ja: "データフォルダの空き容量 {bytes} バイト",
        en: "Space available in the data directory  {bytes} bytes",
    }
    space_unknown {
        ja: "データフォルダの空き容量は不明です。\n",
        en: "Free space in the data directory is unknown.\n",
    }
    prune_estimate {
        ja: "整理対象のサイズは削除前のデータの合計です。実際に増える空き容量は不明です。\n",
        en: "The size eligible for pruning is the total before deletion. Actual space savings are unknown.\n",
    }
    git_storage {
        ja: "Gitの過去のコミットには暗号文が残ります。同期先の空きは未確認です。\n",
        en: "Earlier Git commits retain encrypted data. Available remote space is unknown.\n",
    }
    gcs_storage {
        ja: "GCSの旧世代、保持設定と空きは未確認です。\n",
        en: "Older GCS generations, retention settings and free space have not been checked.\n",
    }
    all_tracked {
        ja: "記録対象の全体",
        en: "All tracked files",
    }
    selected {
        ja: "選択した範囲",
        en: "Selected files",
    }
    recorded_only {
        ja: "記録済みの情報を表示しています。作業ファイルは再スキャンしていません。\n",
        en: "Showing recorded information. Working files have not been rescanned.\n",
    }
    holds_configured {
        ja: "置換保存を毎回保留する設定があります。対象は kakikake replacement list で確認できます。\n",
        en: "Some locations require review for every replacement save. Run kakikake replacement list to see them.\n",
    }
    scope(label) {
        ja: "同期範囲  {label}",
        en: "Sync scope  {label}",
    }
    last_success(time) {
        ja: "同期先との通信が最後に成功した時刻  {time}",
        en: "Last successful connection to the sync destination  {time}",
    }
    stop_reason(label, code, time) {
        ja: "同期の停止理由  {label}（{code}）  {time}",
        en: "Sync stopped  {label} ({code})  {time}",
    }
    check_stop {
        ja: "kakikake sync で配布停止の登録結果を再確認してください。",
        en: "Run kakikake sync to check whether the request to stop distribution was registered.",
    }
    last_scan_incomplete {
        ja: "前回の記録で確認できないファイルがありました。\n",
        en: "Some files could not be checked during the last scan.\n",
    }
    check_files {
        ja: "作業ファイルを残し、読み取り権限やファイルサイズを確認してください。",
        en: "Keep the working files and check their read permissions and sizes.",
    }
    check_holds {
        ja: "送信が保留された理由をこのPCで確認してください。",
        en: "Check why uploads are on hold on this device.",
    }
    next_step(step) {
        ja: "次の操作  {step}",
        en: "Next step  {step}",
    }
    held_change {
        ja: "この変更は保留のため未送信です。\n",
        en: "This change is on hold and has not been sent.\n",
    }
    current {
        ja: "現在の内容",
        en: "Current contents",
    }
    matched(what, version, checked) {
        ja: "{what}  {version} と一致（{checked} 確認）\n",
        en: "{what}  Match for {version} (checked {checked})\n",
    }
    deleted {
        ja: "削除",
        en: "deleted",
    }
    created {
        ja: "新規",
        en: "new",
    }
    modified {
        ja: "変更",
        en: "modified",
    }
    unrecorded(label, at) {
        ja: "現在の内容  未記録（{label}、{at} 確認）",
        en: "Current contents  Not yet recorded ({label}, checked {at})",
    }
    previous(version) {
        ja: "直前の記録  {version}",
        en: "Last recorded version  {version}",
    }
    upload_unknown {
        ja: "この変更の送信は確認できません。記録後にもう一度確認してください。\n",
        en: "Cannot confirm that this change was sent. Check again after recording it.\n",
    }
    cannot_compare(label, reason, at) {
        ja: "比較できません  {label}（{reason}）  {at}",
        en: "Cannot compare  {label} ({reason})  {at}",
    }
    hold_id(id) {
        ja: "保留ID  {id}",
        en: "Hold ID  {id}",
    }
    check_permissions {
        ja: "読み取り権限とファイルの種類を確認してください。",
        en: "Check read permissions and the file type.",
    }
    cannot_verify {
        ja: "現在の内容を確認できません。status で保留を確認してください。",
        en: "Cannot verify the current contents. Run kakikake status to check for holds.",
    }
    conflicting_versions(file, versions) {
        ja: "競合中  {file}  表示できるバージョン  {versions}",
        en: "Conflict  {file}  Visible versions  {versions}",
    }
    review_scope {
        ja: "kakikake vault scope で同期範囲を確認してください。",
        en: "Run kakikake vault scope to check the sync scope.",
    }
    rename_files {
        ja: "それぞれのファイルを別名で保存し、kakikake scan で再スキャンしてください。",
        en: "Save each file under a different name and run kakikake scan again.",
    }
    review_replacement(resolve) {
        ja: "同じファイルの続きとして扱うなら {resolve} --same --preview\n  別ファイルとして残すなら {resolve} --separate --preview\n  元のファイルも置換候補もなく、候補の保留を取り下げるなら {resolve} --cancel --preview",
        en: "To continue the same document, run {resolve} --same --preview\n  To keep it as a separate document, run {resolve} --separate --preview\n  If both the original and replacement are gone, clear the hold with {resolve} --cancel --preview",
    }
    rename_local {
        ja: "このPCでファイル名を変更して kakikake scan を実行するか、未反映のバージョンを別名で保存してください。",
        en: "Rename the file on this device and run kakikake scan, or save the incoming version under a different name.",
    }
    save_as(resolve) {
        ja: "同名のファイルを残し、未使用の相対パスを指定して {resolve} --as <相対パス> --preview",
        en: "To keep the existing file, choose an unused relative path and run {resolve} --as <relative-path> --preview",
    }
    review_move(resolve) {
        ja: "別のPCでの移動を確認し、このPCの作業ファイルを残すなら {resolve} --keep-local --preview",
        en: "Review the move on the other device. To keep this working file, run {resolve} --keep-local --preview",
    }
    review_deletion(resolve) {
        ja: "このPCで削除したファイルを確認し、削除を記録するなら {resolve} --delete --preview",
        en: "Check the file deleted on this device. To record the deletion, run {resolve} --delete --preview",
    }
    restore_version(resolve) {
        ja: "バージョンを選んで元の場所に復元するなら {resolve} --use <バージョンID> --preview\n  統合した本文を標準入力で渡すなら {resolve} --stdin --preview",
        en: "To restore a version to its original location, run {resolve} --use <version-id> --preview\n  To provide merged text on standard input, run {resolve} --stdin --preview",
    }
    keep_local(resolve) {
        ja: "このPCの作業ファイルを残すなら {resolve} --keep-local --preview",
        en: "To keep this device's working file, run {resolve} --keep-local --preview",
    }
    review_write(resolve) {
        ja: "現在の内容を残すなら {resolve} --keep-local --preview\n  ファイルが存在せず、書き込みを取り消すなら {resolve} --cancel --preview",
        en: "To keep the current contents, run {resolve} --keep-local --preview\n  If the file is absent, cancel the write with {resolve} --cancel --preview",
    }
    resolve_conflict(resolve) {
        ja: "残すバージョンを選ぶなら {resolve} --use <バージョンID> --preview\n  手元の内容を残すなら {resolve} --keep-local --preview\n  統合した本文を標準入力で渡すなら {resolve} --stdin --preview",
        en: "To choose a version, run {resolve} --use <version-id> --preview\n  To keep the local contents, run {resolve} --keep-local --preview\n  To provide merged text on standard input, run {resolve} --stdin --preview",
    }
    review_resume {
        ja: "同期範囲を確認し、再開するなら kakikake sync resume",
        en: "Check the sync scope. To resume, run kakikake sync resume",
    }
    review_connection {
        ja: "接続を確認した後、kakikake sync",
        en: "Check your connection, then run kakikake sync",
    }
    review_access {
        ja: "読み取り権限とファイルの状態を確認し、kakikake scan で再確認してください。",
        en: "Check read permissions and the file's condition, then run kakikake scan again.",
    }
    hold(file, reason, code, step) {
        ja: "保留  {file}  {reason}（{code}）\n  {step}",
        en: "On hold  {file}  {reason} ({code})\n  {step}",
    }
    downloads(pending, excluded, excluded_parent) {
        ja: "未ダウンロード  受信待ち {pending}件  同期対象外 {excluded}件  元のバージョンが同期対象外 {excluded_parent}件",
        en: "Not downloaded  Pending {pending}  Excluded {excluded}  Parent excluded {excluded_parent}",
    }
    awaiting(id) {
        ja: "  受信待ち  {id}",
        en: "  Pending download  {id}",
    }
}
