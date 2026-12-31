messages! {
    withheld {
        ja: "内容は非表示",
        en: "Content hidden",
    }
    scan_pending {
        ja: "判定待ち",
        en: "Awaiting review",
    }
    pruned {
        ja: "履歴を整理済み",
        en: "History pruned",
    }
    unreadable {
        ja: "読み取り失敗",
        en: "Read failed",
    }
    not_on_device {
        ja: "このPCに未ダウンロード",
        en: "Not downloaded to this device",
    }
    missing_version {
        ja: "指定したバージョンがこのPCに見つかりません",
        en: "Version not found on this device",
    }
    sync_unverified {
        ja: "同期を再確認できませんでした",
        en: "Could not recheck sync",
    }
    sync_paused {
        ja: "同期を停止しています",
        en: "Sync paused",
    }
    date(date) {
        ja: "対象日  {date}",
        en: "Date  {date}",
    }
    checked(date, time, offset) {
        ja: "同期先の最終確認  {date} {time}{offset}",
        en: "Last sync check  {date} {time}{offset}",
    }
    excluded(label, reason) {
        ja: "表示対象外  {label}（{reason}）",
        en: "Excluded  {label} ({reason})",
    }
    unavailable_item(index, label, code) {
        ja: "指定の{index}件目を確認できません  {label}（{code}）",
        en: "Could not check item {index}  {label} ({code})",
    }
    unverified(label, code) {
        ja: "未確認  {label}（{code}）",
        en: "Unconfirmed  {label} ({code})",
    }
    overview(total) {
        ja: "\nこのPCで確認できた変更  {total}件",
        en: "\nChanges found on this device  {total}",
    }
    hour(hour, offset, count) {
        ja: "{hour}時台{offset}  {count}件",
        en: "{hour}:00{offset}  {count}",
    }
    empty {
        ja: "このPCで確認できた範囲では、条件に合う記録は0件です。\n",
        en: "No matching records found on this device.\n",
    }
    log_count(count) {
        ja: "\n詳細  {count}件（このページ内は古い順）",
        en: "\nDetails  {count} (oldest first on this page)",
    }
    search_count(count) {
        ja: "\n検索結果  {count}件（新しい順）",
        en: "\nSearch results  {count} (newest first)",
    }
    more_log {
        ja: "さらに古い記録があります。",
        en: "Older records are available.",
    }
    more_search {
        ja: "続きがあります。",
        en: "More results are available.",
    }
    cursor(more, token) {
        ja: "\n{more}次の指定を付けてください。すでに指定している場合は前の値を置き換えてください。\n--cursor {token}",
        en: "\n{more} Add the following option or replace the existing cursor.\n--cursor {token}",
    }
    saved_at {
        ja: "保存時刻",
        en: "Saved",
    }
    recorded_at {
        ja: "記録時刻",
        en: "Recorded",
    }
    created {
        ja: "作成",
        en: "Created",
    }
    appended {
        ja: "追記",
        en: "Appended",
    }
    modified {
        ja: "変更",
        en: "Modified",
    }
    merged {
        ja: "統合",
        en: "Merged",
    }
    deleted {
        ja: "削除",
        en: "Deleted",
    }
    restored {
        ja: "復元",
        en: "Restored",
    }
    image {
        ja: "  画像",
        en: "  Image",
    }
    conflict(versions) {
        ja: "  競合中  {versions}",
        en: "  Conflict  {versions}",
    }
    added_line {
        ja: "＋",
        en: "+",
    }
    deleted_version {
        ja: "過去のバージョン（ファイルは削除済み）",
        en: "Past version (file deleted)",
    }
    current_version {
        ja: "現在のバージョン",
        en: "Current version",
    }
    past_version {
        ja: "過去のバージョン",
        en: "Past version",
    }
    version_group(first, last, count) {
        ja: "  {first} → {last}（バージョン数 {count}）",
        en: "  {first} → {last} (versions {count})",
    }
    current {
        ja: "現在",
        en: "Current",
    }
    match_line(line, excerpt) {
        ja: "  {line}行目  {excerpt}",
        en: "  Line {line}  {excerpt}",
    }
    match_name(excerpt) {
        ja: "  ファイル名  {excerpt}",
        en: "  File name  {excerpt}",
    }
    compare(base, target) {
        ja: "  比較  {base} → {target}",
        en: "  Compare  {base} → {target}",
    }
    identical {
        ja: "  テキストの差分はありません。\n",
        en: "  No differences in the text.\n",
    }
    no_diff {
        ja: "  テキストの差分を表示できない形式です。\n",
        en: "  This format does not support text comparisons.\n",
    }
    continuation(line) {
        ja: "  続きは{line}行目から",
        en: "  Continue at line {line}",
    }
    attachment(name) {
        ja: "  添付  {name}",
        en: "  Attachment  {name}",
    }
    previous_version {
        ja: "前のバージョン",
        en: "Previous version",
    }
    next_version {
        ja: "次のバージョン",
        en: "Next version",
    }
    in_history {
        ja: "このPCの履歴データベースに保存済み",
        en: "Stored in the local history database",
    }
    downloaded {
        ja: "ダウンロード済み",
        en: "Downloaded",
    }
    not_downloaded {
        ja: "未ダウンロード",
        en: "Not downloaded",
    }
    location_pruned {
        ja: "整理済み",
        en: "Pruned",
    }
    broken_link {
        ja: "リンク切れ",
        en: "Broken link",
    }
}
