messages! {
    active {
        ja: "自動記録は実行中です。\n",
        en: "Automatic recording is running.\n",
    }
    inactive {
        ja: "自動記録は停止しています。\n",
        en: "Automatic recording is stopped.\n",
    }
    incomplete {
        ja: "終了時に確認できなかった変更があります。作業フォルダとファイルを確認し、scan を実行してください。\n",
        en: "Some changes could not be checked at shutdown. Check the working folder and files, then run kakikake scan.\n",
    }
    notifications {
        ja: "変更通知あり",
        en: "File notifications enabled",
    }
    polling {
        ja: "変更通知なし、定期スキャンのみ",
        en: "File notifications unavailable, periodic scans only",
    }
    started(mode, interval_ms, sync_interval_secs) {
        ja: "自動記録を開始　{mode}　全体スキャン {interval_ms}ms　同期間隔 {sync_interval_secs}秒",
        en: "Automatic recording started  {mode}  Full scan every {interval_ms} ms  Sync every {sync_interval_secs} s",
    }
    startup {
        ja: "起動時",
        en: "startup",
    }
    notification {
        ja: "変更通知",
        en: "file notification",
    }
    periodic {
        ja: "定期",
        en: "periodic",
    }
    before_sync {
        ja: "同期前",
        en: "before sync",
    }
    shutdown {
        ja: "停止時",
        en: "shutdown",
    }
    scan(why, recorded, held) {
        ja: "スキャン（{why}）　新しい記録 {recorded}件　新しい保留 {held}件",
        en: "Scan ({why})  New records {recorded}  New holds {held}",
    }
    partial {
        ja: "　一部未確認（partial_result）",
        en: "  Some changes unconfirmed (partial_result)",
    }
    deletion {
        ja: "削除の確認待ち（deletion_pending）",
        en: "Deletion awaiting review (deletion_pending)",
    }
    held {
        ja: "表示・送信の保留（content_withheld）",
        en: "Display and upload on hold (content_withheld)",
    }
    hold_count(reason, count) {
        ja: "　{reason} {count}件",
        en: "  {reason} {count}",
    }
    blocked(reason) {
        ja: "　置換の継続を保留（{reason}）",
        en: "  Replacement on hold ({reason})",
    }
    check_status {
        ja: "　status で確認してください",
        en: "  Run kakikake status for details",
    }
    unconfigured {
        ja: "　同期先なし",
        en: "  No sync destination",
    }
    paused {
        ja: "　同期停止中（sync_paused）",
        en: "  Sync paused (sync_paused)",
    }
    scan_failed(code) {
        ja: "スキャン失敗（{code}）",
        en: "Scan failed ({code})",
    }
    sync_started {
        ja: "自動同期開始",
        en: "Automatic sync started",
    }
    sync_partial {
        ja: "　照合は一部未確認（partial_result）",
        en: "  Some checks incomplete (partial_result)",
    }
    sync_finished(state, summary) {
        ja: "自動同期　同期先との通信成功{state}　{summary}",
        en: "Automatic sync  Connected to sync destination{state}  {summary}",
    }
    sync_failed(code) {
        ja: "自動同期失敗（{code}）",
        en: "Automatic sync failed ({code})",
    }
    retry(secs) {
        ja: "　{secs}秒後に再試行予定",
        en: "  Retrying in {secs} s",
    }
    stopped {
        ja: "自動記録を停止　最終スキャン完了",
        en: "Automatic recording stopped  Final scan complete",
    }
    stopped_incomplete {
        ja: "自動記録を停止　最終スキャンで確認できなかった変更があります。kakikake scan で確認してください",
        en: "Automatic recording stopped  The final scan could not verify all changes. Run kakikake scan to check",
    }
    failed(code) {
        ja: "自動記録エラー（{code}）",
        en: "Automatic recording error ({code})",
    }
    gap(missed) {
        ja: "保存できなかった動作ログ {missed}件",
        en: "Log entries that could not be saved  {missed}",
    }
    empty {
        ja: "この端末には自動記録のログがまだありません。\n",
        en: "No automatic recording logs on this device yet.\n",
    }
}
