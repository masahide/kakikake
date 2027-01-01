messages! {
    confirm_uninstall {
        ja: "対話端末で kakikake uninstall を実行してください。確認を省くには --force を指定します。",
        en: "Run kakikake uninstall in a terminal or use --force to skip confirmation.",
    }
    foreground_watch {
        ja: "手動で起動した watch が動いています。該当フォルダで kakikake watch stop を実行してからやり直してください。",
        en: "A foreground watch is running. Run kakikake watch stop in that folder and try again.",
    }
    invalid_language {
        ja: "表示言語は --lang ja または --lang en で一度だけ指定してください。",
        en: "Specify the display language once with --lang en or --lang ja.",
    }
    io {
        ja: "ファイルまたはデータフォルダにアクセスできません。保存先と権限を確認してください。",
        en: "Cannot access the file or data directory. Check the location and permissions.",
    }
    management_path_too_long {
        ja: "データフォルダのパスが長すぎるため、登録を中止しました。作業ファイル、未送信の変更、元のデータフォルダ、同期キーを残して、KAKIKAKE_HOME に別の短いパスを指定してください。参加時は同じ同期キーを使います。",
        en: "Registration stopped because the data directory path is too long. Keep the working files, unsent changes, original data directory and sync key. Set KAKIKAKE_HOME to a shorter path and use the same sync key when joining.",
    }
    incomplete_output {
        ja: "救出先に出力未完了の印があります。隔離は解除せず、新しい場所へ救出し直してください。",
        en: "The rescue folder contains an incomplete output marker. Keep the files in quarantine and rescue them again to a new folder.",
    }
    write_in_doubt {
        ja: "書き込み結果が未確認です。再度追記せず、status で保留を確認してください。",
        en: "The write could not be confirmed. Check for holds with kakikake status before trying to append again.",
    }
    busy {
        ja: "別の処理が実行中です。少し待ってから再試行してください。",
        en: "Another operation is in progress. Wait a moment and try again.",
    }
    invalid_argument {
        ja: "引数またはパスが正しくありません。--help で指定方法を確認してください。",
        en: "Invalid argument or path. Run kakikake --help for usage.",
    }
    invalid_cursor {
        ja: "このカーソルは使えません。最初のページからやり直してください。",
        en: "Invalid cursor. Start again from the first page.",
    }
    no_vault {
        ja: "vault init または vault join で準備し、--vault で対象を指定してください。",
        en: "Run kakikake vault init or kakikake vault join to register a folder, then select it with --vault.",
    }
    ambiguous_vault {
        ja: "登録が複数あります。kakikake vault list で確認し、登録フォルダに移動するか --vault で指定してください。",
        en: "Multiple folders are registered. Run kakikake vault list, then change to a registered folder or select one with --vault.",
    }
    ignore_file {
        ja: "作業フォルダ直下の .kakikakeignore を読み取れないか、書式が正しくありません。UTF-8 の通常ファイルとルールを確認してください。",
        en: "Cannot read or parse .kakikakeignore in the working folder. Check that it is a regular UTF-8 file and that its rules are valid.",
    }
    ignored {
        ja: "指定先は記録対象外です。標準の無視設定と .kakikakeignore を確認してください。",
        en: "This path is excluded from recording. Check the built-in ignore rules and .kakikakeignore.",
    }
    invalid_root {
        ja: "登録時と同じフォルダか確認できません。ファイルの変更と同期を停止しました。",
        en: "Cannot confirm that this is the folder you registered. File updates and sync have stopped.",
    }
    version_not_found {
        ja: "指定したバージョンがこのPCに見つかりません。",
        en: "The requested version was not found on this device.",
    }
    history_pruned {
        ja: "このバージョンの内容は履歴の整理で削除されました。バックアップを確認してください。",
        en: "The contents of this version were removed when history was pruned. Check your backups.",
    }
    not_downloaded {
        ja: "このPCにはまだ本文がありません。status で同期範囲と受信状況を確認してください。",
        en: "The contents are not yet available on this device. Run kakikake status to check the sync scope and downloads.",
    }
    path_not_found {
        ja: "指定のファイルが見つかりません。",
        en: "The requested file was not found.",
    }
    locked {
        ja: "データフォルダの保護設定または暗号化キーを確認できません。",
        en: "Cannot verify the data directory permissions or encryption key.",
    }
    corrupt {
        ja: "保存形式、キーまたは暗号文を検証できません。上書きせず停止しました。",
        en: "Cannot verify the storage format, key or encrypted data. Stopped before overwriting anything.",
    }
    withheld {
        ja: "認証情報の可能性があるため、表示や送信、追記を止めました。",
        en: "Possible credentials detected. Display, upload and append operations have been blocked.",
    }
    quarantine_changed {
        ja: "隔離中の作業ファイルが変更されました。scan で記録してから、救出先と対象を再確認してください。",
        en: "The quarantined working file has changed. Run kakikake scan to record it, then check the files and rescue destination again.",
    }
    needs_input {
        ja: "対象や保存先の指定が必要です。--help で設定手順を確認してください。",
        en: "Specify a target or destination. Run kakikake --help for setup instructions.",
    }
    join_command_remote {
        ja: "別の端末用の参加コマンドを出すには、GitHub または GCS と同期するフォルダを選んでください。",
        en: "Select a folder that syncs with GitHub or GCS to generate a join command for another device.",
    }
    shared_prune {
        ja: "同期先の履歴の整理はすべての端末に影響します。各端末で対応バージョンを使い、--shared --preview で確認してください。",
        en: "Pruning synced history affects every device. Use a compatible version on all devices and review the changes with --shared --preview.",
    }
    shared_prune_changed {
        ja: "同期先の一覧が変わり、端末や対象を確認できません。整理は行っていません。sync を実行し、同じ日数で vault prune --shared --preview をやり直してください。",
        en: "The remote catalog changed. Devices and versions could not be verified. Nothing was pruned. Run kakikake sync, then repeat kakikake vault prune --shared --preview with the same retention periods.",
    }
    scope {
        ja: "対象を確認してください。既存ファイルの取り込みには --include-existing、GitHubには --private を明示します。",
        en: "Check the scope. Use --include-existing to record existing files and --private to confirm a private GitHub repository.",
    }
    confirmation_required {
        ja: "--preview で変更内容を確認し、新しい確認IDを取得してください。",
        en: "Review the changes with --preview to get a new confirmation ID.",
    }
    stale {
        ja: "作業ファイルか現在のバージョンが変わりました。status で再確認してください。",
        en: "The working file or current version has changed. Check again with kakikake status.",
    }
    conflict {
        ja: "競合または保留中の変更があります。status で確認してください。",
        en: "There are conflicts or changes on hold. Run kakikake status for details.",
    }
    exists {
        ja: "同じ名前のファイルまたは設定がすでにあります。",
        en: "A file or setting with this name already exists.",
    }
    github_repository_not_empty {
        ja: "この非公開リポジトリには既存のファイルや履歴があります。新しい同期を始めるには確認が必要です。",
        en: "This private repository already contains files or history. Confirm before starting a new sync.",
    }
    github_cli_missing {
        ja: "この端末の PATH に GitHub CLI（gh）が見つかりません。",
        en: "GitHub CLI (gh) was not found on this device’s PATH.",
    }
    github_login {
        ja: "この端末の GitHub CLI（gh）で対象のサーバーにログインしていません。",
        en: "GitHub CLI (gh) is not signed in to the selected server on this device.",
    }
    github_status {
        ja: "GitHub CLI（gh）のログイン状態を確認できませんでした。",
        en: "Could not verify the GitHub CLI (gh) sign-in status.",
    }
    github_unavailable {
        ja: "GitHub のリポジトリ情報を取得できませんでした。",
        en: "Could not retrieve repository information from GitHub.",
    }
    github_missing {
        ja: "指定した GitHub リポジトリが見つからないか、アクセスできません。",
        en: "The GitHub repository was not found or is inaccessible.",
    }
    github_private {
        ja: "同期には、アーカイブされていない非公開の GitHub リポジトリが必要です。",
        en: "Sync requires a private GitHub repository that is not archived.",
    }
    github_sync_exists {
        ja: "このリポジトリには既に同期用ブランチ kakikake-v1 があります。",
        en: "This repository already has a kakikake-v1 sync branch.",
    }
    github_no_sync {
        ja: "このリポジトリには同期用ブランチ kakikake-v1 がありません。",
        en: "This repository has no kakikake-v1 sync branch.",
    }
    github_changed {
        ja: "GitHub のリポジトリ名か状態が確認時と異なるため、処理を中止しました。",
        en: "Setup stopped because the GitHub repository name or state changed.",
    }
    request_id_reused {
        ja: "同じリクエストIDに異なる入力が指定されました。",
        en: "This request ID was already used with different input.",
    }
    offline {
        ja: "同期先を確認できません。手元の記録を保持し、接続回復後に再試行します。",
        en: "Cannot reach the sync destination. Local records are safe. Sync will retry when the connection is restored.",
    }
    auth {
        ja: "同期先の認証または権限を確認してから再試行してください。",
        en: "Check your sign-in and permissions for the sync destination, then try again.",
    }
    op_unavailable {
        ja: "1Password CLI で操作できません。実行ファイル、ロック解除、指定した ID と権限を確認してください。キーファイルへの切り替えは行っていません。",
        en: "Cannot use the 1Password CLI. Check the executable, unlock 1Password and verify the IDs and permissions. Kakikake did not switch to a key file.",
    }
    op_unconfirmed {
        ja: "1Password への保存を確認できません。作成を繰り返さず、指定した保管庫で対応する Document を確認してください。",
        en: "Cannot confirm the save to 1Password. Check the selected vault for the Document before trying to create it again.",
    }
    quota {
        ja: "保存先の容量または割り当てを確認してください。",
        en: "Check the available space and quota at the destination.",
    }
    raced {
        ja: "同期先の一覧が変わりました。新しい一覧を取得して再試行してください。",
        en: "The remote catalog changed. Refresh it and try again.",
    }
    paused {
        ja: "同期は停止中です。範囲を確認して sync resume で再開してください。",
        en: "Sync is paused. Check the scope and run kakikake sync resume.",
    }
    limit {
        ja: "安全に扱える大きさまたは暗号化回数の上限に達しました。",
        en: "The safe size limit or the maximum number of encryption operations has been reached.",
    }
    partial {
        ja: "一部の記録を確認できませんでした。status で保留を確認してください。",
        en: "Some records could not be verified. Run kakikake status to check for holds.",
    }
    not_ready {
        ja: "初期設定が中断されています。vault retry で同じ設定を再確認してください。",
        en: "Setup was interrupted. Run kakikake vault retry to check the same settings again.",
    }
    diagnostic(msg, key) {
        ja: "{msg}（{key}）\n",
        en: "{msg} ({key})\n",
    }
    query_argument {
        ja: "引数を確認してください。使い方は kakikake --help で確認できます。",
        en: "Check the arguments. Run kakikake --help for usage.",
    }
    query_cursor {
        ja: "この条件では続きを開けません。同じ条件で最初から一覧を取得してください。",
        en: "Cannot continue with these filters. Start again from the first page with the same filters.",
    }
    query_not_downloaded {
        ja: "指定したバージョンはこのPCにまだダウンロードされていません。",
        en: "This version has not yet been downloaded to this device.",
    }
    query_pruned {
        ja: "指定したバージョンの内容は履歴の整理で削除されました。",
        en: "The contents of this version were removed when history was pruned.",
    }
    query_withheld {
        ja: "指定したバージョンの内容を表示できません。",
        en: "The contents of this version cannot be displayed.",
    }
    query_locked {
        ja: "Vaultはロック中です。",
        en: "The vault is locked.",
    }
    query_partial {
        ja: "指定した範囲の一部だけを確認できました。",
        en: "Only part of the requested range could be checked.",
    }
    query_io {
        ja: "読み取りに失敗しました。",
        en: "Could not read the requested data.",
    }
}
