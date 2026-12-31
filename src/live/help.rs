//! 登録や台帳の読み込みを行わずに、選んだコマンドの使い方を返す。
pub(super) fn usage(command: &str) -> &'static str {
    match command {
        "vault" => {
            r#"Kakikake  作業フォルダの登録と管理

  kakikake vault init <フォルダ> --device <端末名> [--default <相対パス>]
  kakikake vault init <フォルダ> --device <端末名> --git <GitHub URL> --private --key-file <新しい控え>
  kakikake vault join <フォルダ> --device <端末名> --git <同じURL> --private --key-file <控え>
  kakikake vault retry  中断した初期設定を再確認

最初の端末で init を実行します。既存のファイルも取り込む場合は --include-existing、
同期から外す場合は --exclude <相対パス> を付けます。別の端末では join を使います。
GitHub は空の専用リポジトリを非公開で用意し、設定を確認して --private を付けます。
--private は利用者による確認です。Git の過去のコミットには暗号文が残ります。
試験用に URL 末尾に #trial-<小文字16進32桁> を付けたら、参加時も同じ末尾が必要です。
ローカルのベアリポジトリは絶対パスを指定します。GCS は --gcs gs://bucket/prefix です。

Windows はローカル NTFS、WSL は Linux 側、macOS はローカルの専用領域を使います。
作業ファイルは平文です。履歴の本文と送信内容を暗号化します。鍵の控えはフォルダの外に保管します。
Ubuntu・macOS の管理キーは所有者専用ファイルで、OS による暗号化はありません。

  kakikake vault scope [--default <相対パス>] [--exclude <相対パス>] [--include <相対パス>]
  kakikake vault scope --send-current <版ID> --preview  除外していた現在版だけを送信対象に戻す
  kakikake vault export --to <新規フォルダ> [--history] [--deleted] --preview  平文で取り出す
  kakikake vault purge --file <版ID> --preview  配布停止を登録する。完全消去は未完了
  kakikake vault prune [--text-days 180] [--attachment-days 30] [--shared] --preview

変更前に --preview で内容を確認し、同じ条件で --confirm <確認ID> に置き換えます。
同期する履歴の整理には --shared が必要です。整理した本文は戻せず、全端末に対応版が必要です。
一覧が変わったら sync で照合し、同じ日数で --shared --preview をやり直してください。
原本・旧世代・別の控えは消去されません。取り出し先の注意は kakikake restore --help を参照してください。
"#
        }
        "watch" => {
            r#"Kakikake  自動記録と同期

  kakikake watch start                 バックグラウンドで開始
  kakikake watch status                常駐の状態を確認
  kakikake watch stop                  常駐を停止
  kakikake watch                       前景で実行
  kakikake watch logs                  この端末の動作ログを直近50件表示
  kakikake watch logs -f               新しいログも追いかける。Ctrl+C で表示のみ終了
  kakikake watch logs -n 0 -f          新着のみ表示

対象を選ぶ例  kakikake --vault <フォルダ> watch logs -f
-n / --lines で件数（0～10000）を指定できます。-f / --follow と --json の併用で1件ずつ1行で出力します。
開始時に --interval-ms 15000 と --sync-interval-secs 30 で照合と同期の間隔を指定できます。
同期の保留は kakikake status で、ファイルの変更履歴は kakikake log で確認します。
"#
        }
        "sync" => {
            r#"Kakikake  同期と保留の解決

  kakikake sync             今すぐ同期
  kakikake sync pause       同期を一時停止
  kakikake sync resume      同期を再開
  kakikake status           保留中の候補を確認
  kakikake sync resolve <保留ID> (--use <版ID> | --stdin | --keep-local | --same | --separate | --delete) --preview
  kakikake sync resolve <保留ID> --as <空いている相対パス> --preview  同名で未反映の版を別名で保存
  kakikake sync resolve <保留ID> --cancel --preview  ファイルがない未完了の書き込みを取り消す

同名ファイルを以前の続きと確認できたら --same、別の文書として扱うなら --separate を選びます。
Unix のロックは協調式です。他のアプリで保存中は追記・同期しないでください。
画像と PDF で検査できるのは名前と一部の平文だけです。画像中の文字や圧縮された本文は読めません。

  kakikake sync resolve <隔離ID> --preview | --defer
  kakikake sync resolve <隔離ID> (--rescue <新規フォルダ> | --release <救出先> | --discard) --preview
救出先は平文です。全件照合後に解除できます。破棄すると選んだ隔離IDの非表示分も失います。
内容を確認し、同じ条件で --preview を --confirm <確認ID> に置き換えて確定します。
履歴整理、隔離の解除・破棄、配布停止後の改名を記録した台帳は対応版で開いてください。
"#
        }
        "scan" => {
            r#"Kakikake  保存済みの変更を今すぐ記録

  kakikake [--vault <フォルダ>] scan

保存が終わってから実行します。記録された内容は kakikake log で確認できます。
自動記録は kakikake watch start、同期は kakikake sync で行います。
"#
        }
        "status" => {
            r#"Kakikake  記録と同期の状況

  kakikake status                     記録済みの状況と保留を確認
  kakikake status --path <相対パス>   作業中のファイルを照合
  kakikake status <版ID>              指定した版の状況を確認

対象が複数あるときは kakikake --vault <フォルダ> status を使います。
常駐の状態は kakikake watch status で確認できます。
"#
        }
        "log" => {
            r#"Kakikake  ファイルの変更履歴

  kakikake log [today | yesterday | YYYY-MM-DD | --last-active-day]
               [--path <フォルダ>] [--file <版ID>] [--device <端末名>]
               [--before <版ID>] [--limit <件数>] [--cursor <続き>]

最近の変更を既定で20件表示します。--last-active-day は昨日以前で最後に記録のある日を開きます。
--json の next_cursor を同じ条件の --cursor に渡すと、次のページを開けます。
版の内容は kakikake show <版ID>、常駐の動作ログは kakikake watch logs で確認します。
"#
        }
        "search" => {
            r#"Kakikake  記録済みのメモを検索

  kakikake search <語>... [--history] [--deleted] [--path <フォルダ>]
                  [--limit <件数>] [--cursor <続き>]

過去の版を含めるには --history、削除済みも含めるには --deleted を付けます。
--json の next_cursor を同じ条件の --cursor に渡すと、次のページを開けます。
"#
        }
        "show" => {
            r#"Kakikake  記録済みの版を表示

  kakikake show <版ID>...                       指定した版を表示
  kakikake show <版ID> --lines 2-5              2行目から5行目を表示
  kakikake show <版ID> --compare current        現在の版と比較
  kakikake show <版ID> --compare <別の版ID>    版を指定して比較

版IDは kakikake log や kakikake search で確認できます。
"#
        }
        "add" => {
            r#"Kakikake  作業フォルダへ書き込む

  kakikake add --new <相対パス> <本文>
  kakikake add --to <版ID> --stdin [--request-id <ID>]
  kakikake add --to <版ID> --stdin --preview
  kakikake add --to <版ID> --stdin --confirm <確認ID> --request-id <ID>

--stdin は標準入力から本文を読みます。Unix では他のアプリで保存中は追記しないでください。
"#
        }
        "backup" => {
            r#"Kakikake  暗号化バックアップ

  kakikake backup create --to <新規フォルダ> --key-file <新規の控え> [--history] [--deleted] --preview
  kakikake backup verify --from <バックアップ> --key-file <対応する控え>

保存後に scan し、作業・管理・同期領域の外の新しい絶対パスを指定します。
--history は通常削除済みの履歴も含みます。内容を確認し、同じ条件で --preview を
--confirm <確認ID> に置き換えます。作成後は対応する控えで backup verify を実行してください。
復元手順は kakikake restore --help で確認できます。
"#
        }
        "restore" => {
            r#"Kakikake  記録やバックアップから取り出す

  kakikake restore <版ID> --to <新規ファイル>
  kakikake restore --from <バックアップ> --key-file <対応する控え> --to <新規フォルダ>
  kakikake restore --from cloud --git <ローカルbare絶対パス> --key-file <同期用の控え> --to <新規フォルダ> [--history] [--deleted]
  kakikake vault export --to <新規フォルダ> [--history] [--deleted] --preview

同期先からの復元はローカルbare、または --gcs <URI> --gcs-emulator 127.0.0.1:<ポート> だけです。
作業・管理・同期領域の外の新しい絶対パスを使います。空でも既存先は使いません。
対象は記録済みの版です。保存後に scan し、complete と omissions を確認してください。
平文の export に通常削除済みの版を含めるには --deleted が必要です。
.Kakikake-出力未完了.txt が残っていればその出力は未完了です。原本を残して新しい先で再実行します。
Unix では中断した単一版の出力も残り得ます。完了が不明なときは新しい先に再度取り出して照合します。
"#
        }
        _ => include_str!("help.txt"),
    }
}
