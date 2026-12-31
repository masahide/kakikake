messages! {
    withheld {
        ja: "内容の検出（content_withheld）",
        en: "Flagged content (content_withheld)",
    }
    reason_count(reason, n) {
        ja: "{reason} {n}件",
        en: "{reason} {n}",
    }
    unsent(reasons) {
        ja: "保留のため未送信　{reasons}",
        en: "Unsent due to holds  {reasons}",
    }
    summary(sent, received, applied, conflicts) {
        ja: "送信 {sent}件　受信 {received}件　反映 {applied}件　競合 {conflicts}件",
        en: "Sent {sent}  Received {received}  Applied {applied}  Conflicts {conflicts}",
    }
    check_holds(held) {
        ja: "　{held}　kakikake status で確認してください",
        en: "  {held}  Run kakikake status for details",
    }
    paused {
        ja: "同期を停止しました。ローカルでの記録は続けられます。\n",
        en: "Sync paused. You can still record changes locally.\n",
    }
    git_erasure {
        ja: "過去の Git コミットとキャッシュの消去は確認できません。",
        en: "Erasure of earlier Git commits and cached data cannot be verified.",
    }
    gcs_erasure {
        ja: "GCS のオブジェクト・旧世代・保持期間内のデータの消去は確認できません。",
        en: "Erasure of GCS objects, older generations and data under retention cannot be verified.",
    }
    stop_distribution(count, versions, devices, why, token) {
        ja: "このファイルの同期済みバージョン（{count}件）の配布を停止します。各PCの作業ファイルと履歴データベースは残ります。\n表示できるバージョン  {versions}\n登録端末  {devices}\n{why}\n確認ID  {token}\n",
        en: "Distribution will stop for all synced versions of this file ({count}). Working files and history databases remain on each device.\nVisible versions  {versions}\nRegistered devices  {devices}\n{why}\nConfirmation ID  {token}\n",
    }
    distribution_stopped {
        ja: "配布停止を登録しました。作業ファイルや同期先の履歴は残っており、完全消去は未完了です。\n",
        en: "The request to stop distribution was registered. Working files and remote history remain. Erasure is incomplete.\n",
    }
    direct_children {
        ja: "（直下のみ）",
        en: " (direct children only)",
    }
    manual {
        ja: "この場所の置換保存は毎回確認する設定",
        en: "Always review replacement saves at this location",
    }
    gap {
        ja: "監視・読み取りの空白",
        en: "Gap in file monitoring or reading",
    }
    other_name {
        ja: "別名で旧ファイル番号を検出",
        en: "Previous file identity found under another name",
    }
    unverified_base {
        ja: "基準のバージョンまたは名前の競合",
        en: "Base version or file name in conflict",
    }
    parent_changed {
        ja: "元の親フォルダを確認できず",
        en: "Could not verify the original parent folder",
    }
    changed_again {
        ja: "照合中に再変更",
        en: "File changed again during verification",
    }
    rules {
        ja: "この端末で置換保存を毎回保留する場所（フォルダは直下のみ）\n",
        en: "Locations where replacement saves always require review on this device (direct children only for folders)\n",
    }
    hold {
        ja: "毎回保留する",
        en: "Always hold",
    }
    auto {
        ja: "自動判定に戻す",
        en: "Resume automatic detection for",
    }
    replacement(verb, option, path, scope) {
        ja: "この端末で置換保存を{verb}  --{option} {path}{scope}\n",
        en: "{verb} replacement saves on this device  --{option} {path}{scope}\n",
    }
    updated {
        ja: "設定を更新しました。既存の保留は変わりません。\n",
        en: "Setting updated. Existing holds are unchanged.\n",
    }
    cancel_candidate {
        ja: "候補の保留を取り下げ、記録済みのバージョンを残します。削除は別に確認します。\n",
        en: "The hold will be cleared and the recorded version kept. Review deletion separately.\n",
    }
    private {
        ja: "このバージョンは同期対象外です。\n",
        en: "This version is excluded from sync.\n",
    }
    resolution(target, kind, versions, candidates, writes, notice, token) {
        ja: "{target}  {kind}  現在の候補 {versions}件　置換候補 {candidates}件　保留した操作 {writes}件\n{notice}確認ID  {token}\n",
        en: "{target}  {kind}  Current versions {versions}  Replacement candidates {candidates}  Operations on hold {writes}\n{notice}Confirmation ID  {token}\n",
    }
    candidate_cleared {
        ja: "候補の保留を取り下げました。記録済みのバージョンは残っています。削除の判断は status で確認してください。\n",
        en: "The hold was cleared. The recorded version was kept. Run kakikake status to review deletion.\n",
    }
    write_cancelled {
        ja: "未完了の書き込みを取り消しました。ファイルには触れていません。\n",
        en: "The incomplete write was canceled. No files were changed.\n",
    }
    resolved(result_id) {
        ja: "指定した判断を記録しました。  {result_id}\n",
        en: "Resolution recorded.  {result_id}\n",
    }
}
