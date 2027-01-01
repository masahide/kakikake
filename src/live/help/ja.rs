pub(super) const SETUP: &str = r#"Kakikake  セットアップ

  kakikake setup                         対話形式で設定
  kakikake setup init <フォルダ>          ローカル記録または同期を開始
  kakikake setup join <フォルダ>          既存の同期に参加
  kakikake setup status <フォルダ>        登録状況と自動記録を確認
  kakikake setup resume <フォルダ>        保存済みキーを照合して再開
  kakikake setup doctor                  Git・gh・1Password CLI を診断
  kakikake setup reset <フォルダ> --dry-run
  kakikake setup reset <フォルダ> --vault-id <ID> --yes

自動化には --non-interactive --json を使います。--dry-run で予定を表示、
--yes で最終確認を省略します。reset は端末の登録と履歴を退避します。

対話形式の「GitHub で同期する」では、同期先を確認して新規開始か参加を案内します。
既存のファイルや履歴を保ったまま初めて同期する場合、非対話の init には --yes が必要です。
kakikake-v1 がある場合は元の同期キーで join を使います。

  kakikake setup init notes --github https://github.com/OWNER/REPO --create-private-repo --1password --include-existing --watch
  kakikake setup join notes --github https://github.com/OWNER/REPO --1password --watch

端末名は --device <名前> で変更できます。GitHub のセットアップでは通常 git と gh を使います。
参加する端末でも gh auth login --hostname github.com でログインしてください。
社内サーバーでは github.com を対象のホスト名に置き換えます。--1password には op が必要です。
対象が非公開だと確認済みの既存同期には join --git-only --private で参加できます。
--github にクローン用 URL を渡すと、GitHub CLI の照会を省いて Git で接続します。
端末の Git 設定で同期します。SSH の URL を指定するには --ssh を使います。
ローカル Git は --git <ベアリポジトリの絶対パス> を指定します。
キーは --key-file <パス> または --1password で指定します。自動選択を変更する場合は
--op-account <ID>、--op-vault-name <名前> または --op-vault <ID>、参加と再開には
--op-document <ID>、CLI 指定には --op-exe <絶対パス> を使います。
resume は作成済みの Document を確認します。未作成と確認した場合だけ --op-create を追加します。
"#;

pub(super) const VAULT: &str = r#"Kakikake  作業フォルダの登録と管理

  kakikake vault list     この端末で登録したフォルダの一覧
  kakikake vault current  選択中のフォルダを表示

--vault <登録済みフォルダ> を優先します。省略すると現在地から親をたどって選びます。
登録先の外では、登録が1件ならそれを使い、複数なら指定が必要です。
メモの相対パスは登録フォルダが基準です。

  kakikake vault init <フォルダ> --device <端末名> [--default <相対パス>]
  kakikake vault init <フォルダ> --device <端末名> --git <GitHub URL> --private --key-file <同期キーの保存先>
  kakikake vault join <フォルダ> --device <端末名> --git <同じURL> --private --key-file <同期キーのファイル>
  kakikake vault join-command <フォルダ> --device <端末名> --key-file <同期キーのファイル> [--shell sh|powershell]
  kakikake vault retry  中断した初期設定を再開

最初の端末で init を実行します。既存のファイルも取り込む場合は --include-existing、
同期から外す場合は --exclude <相対パス> を付けます。別の端末では join を使います。
登録済みの端末で join-command を実行すると、GitHub または GCS の同期先を使い、シェルごとに参加コマンドを1行で表示します。
フォルダとキーファイルは参加する端末でのパスを指定します。1種類だけ出すには、bash・zsh は --shell sh、
PowerShell 7 は --shell powershell を指定します。
記録も同期も不要な場合は、登録フォルダ直下の .kakikakeignore に UTF-8 で1行ずつ
build/ や *.generated.json などを書きます。!/.vscode/ で直下の .vscode を対象にできます。
設定ファイル自体も共有する端末では、vault または setup の init・join に --sync-ignore を付けます。
GitHub は専用の非公開リポジトリを推奨します。公開範囲を確認して --private を付けます。
--private は利用者による確認です。Git の過去のコミットには暗号文が残ります。
試験用に URL 末尾に #trial-<小文字16進32桁> を付けたら、参加時も同じ末尾が必要です。
ローカルのベアリポジトリは絶対パスを指定します。GCS は --gcs gs://bucket/prefix です。

1Password で同期キーを管理する場合
  kakikake vault init <フォルダ> --device <端末名> --git <GitHub URL> --private --op-account <アカウントID> --op-vault <保管庫ID>
  kakikake vault join <フォルダ> --device <端末名> --git <同じURL> --private --op-account <アカウントID> --op-vault <保管庫ID> --op-document <同期キーのDocument ID>
  join-command でも --key-file の代わりに --op-account、--op-vault、--op-document を使えます。
  kakikake --vault <登録済みフォルダ> vault key-upload --key-file <既存の同期キー> --op-account <アカウントID> --op-vault <保管庫ID> --preview

init は新しい Document に保存し、読み戻してから同期します。join には保存後に表示された ID を使います。
key-upload は既存の同期キーを保存し、元のファイルを残します。--preview を --confirm <確認ID> に置き換えて確定します。
1Password の ID は26文字の英小文字と数字です。アカウントIDは英大文字も使えます。
PATH 上の op を使います。実行ファイルを選ぶ場合は --op-exe <絶対パス> を追加します。WSL から Windows 側の op.exe も使えます。

保存結果が不明なら、指定した保管庫で Kakikake Sync <vault_id> を探します。
  init で作成済みなら kakikake --vault <フォルダ> vault retry --op-document <Document ID> で照合
  未作成と確認できた場合だけ kakikake --vault <フォルダ> vault retry --op-create で同じキーを保存
  key-upload で作成済みなら --op-document <Document ID> を追加し、再度プレビューと確認を行って照合
保存が確認済みで初回同期だけが中断した場合は、オプションなしの vault retry で再開します。

Windows はローカル NTFS、WSL は Linux 側、macOS はローカルの専用領域を使います。
作業ファイルは平文です。履歴の本文と送信内容を暗号化します。同期キーは作業フォルダの外に保管します。
Ubuntu・macOS では端末用キーを本人だけが読めるファイルに保存します。OS による暗号化はありません。

  kakikake vault scope [--default <相対パス>] [--exclude <相対パス>] [--include <相対パス>]
  kakikake vault scope --sync-ignore[=false] --preview  .kakikakeignore の同期を切り替える
  kakikake vault scope --send-current <バージョンID> --preview  除外したファイルの現在のバージョンだけを送信対象に戻す
  kakikake vault export --to <新規フォルダ> [--history] [--deleted] --preview  平文でエクスポート
  kakikake vault purge --file <バージョンID> --preview  配布停止を登録する。完全消去は未完了
  kakikake vault prune [--text-days 180] [--attachment-days 30] [--shared] --preview

変更前に --preview で内容を確認し、同じ条件で --confirm <確認ID> に置き換えます。
同期する履歴の整理には --shared が必要です。全端末で対応バージョンを使ってください。削除した内容は履歴から復元できません。
同期先の一覧が変わったら sync を実行し、同じ日数で --shared --preview をやり直してください。
作業ファイル、同期先の旧世代、バックアップは残ります。出力先については kakikake restore --help を参照してください。
"#;

pub(super) const WATCH: &str = r#"Kakikake  自動記録と同期

  kakikake watch start                 バックグラウンドで開始
  kakikake watch status                自動記録の状態を確認
  kakikake watch stop                  自動記録を停止
  kakikake watch                       このターミナルで実行
  kakikake watch logs                  この端末の動作ログを直近50件表示
  kakikake watch logs -f               新しいログも追いかける。Ctrl+C で表示のみ終了
  kakikake watch logs -n 0 -f          新着のみ表示

対象を選ぶ例  kakikake --vault <フォルダ> watch logs -f
-n / --lines で件数（0～10000）を指定できます。-f / --follow と --json の併用で1件ずつ1行で出力します。
開始時に --interval-ms 15000 と --sync-interval-secs 30 でスキャンと同期の間隔を指定できます。
同期の保留は kakikake status で、ファイルの変更履歴は kakikake log で確認します。
"#;

pub(super) const REPLACEMENT: &str = r#"Kakikake  Vim などで同じ名前のファイルを置き換えて保存するとき

デフォルトでは、同じ親フォルダの同じ相対パスへの置換保存を同じ文書の変更として記録します。
テキスト、画像、PDF が対象です。内容が同じならバージョンは増えません。
同名の別文書への差し替えも編集として同期されることがあります。文書が入れ替わる場所では、
差し替える前に hold で置換保存を保留するよう設定してください。auto でデフォルトに戻せます。

  kakikake replacement hold --path note.md --preview
  kakikake replacement hold --folder notes --preview
  kakikake replacement list
  kakikake replacement auto --path note.md --preview
  kakikake replacement auto --folder notes --preview

--path は指定したファイル、--folder は指定フォルダの直下だけが対象です。設定はこの端末のこの Vault だけに残ります。
対象を確認し、--preview を --confirm <確認ID> に置き換えて確定します。既存の保留は変わりません。
自動記録の開始前の置き換え、監視の空白、同名の競合などで判断できない場合は、auto でも保留します。
保留の理由と次の操作は kakikake status --path note.md で確認できます。
"#;

pub(super) const SYNC: &str = r#"Kakikake  同期と保留の解決

  kakikake sync             今すぐ同期
  kakikake sync pause       同期を一時停止
  kakikake sync resume      同期を再開
  kakikake status           保留中の候補を確認
  kakikake sync resolve <保留ID> (--use <バージョンID> | --stdin | --keep-local | --same | --separate | --delete) --preview
  kakikake sync resolve <保留ID> --as <空いている相対パス> --preview  同名のファイルがある場合に別名で保存
  kakikake sync resolve <保留ID> --cancel --preview  ファイルがない未完了の書き込みを取り消す

保留した同名ファイルを以前の続きと確認できたら --same、別の文書として始めるなら --separate を選びます。
この判断は今回の候補だけに適用されます。今後の置換保存を保留するには kakikake replacement --help を参照してください。
Unix のロックは協調式です。他のアプリで保存中は追記・同期しないでください。
画像と PDF で検査できるのは名前と一部の平文だけです。画像中の文字や圧縮された本文は読めません。

  kakikake sync resolve <隔離ID> --preview | --defer
  kakikake sync resolve <隔離ID> (--rescue <新規フォルダ> | --release <救出先> | --discard) --preview
救出したファイルは平文です。すべてのファイルが一致したら隔離を解除できます。破棄すると選んだ隔離IDの非表示分も失います。
内容を確認し、同じ条件で --preview を --confirm <確認ID> に置き換えて確定します。
履歴の整理、隔離の解除・破棄、配布停止後のファイル名変更には対応バージョンが必要です。
"#;

pub(super) const SCAN: &str = r#"Kakikake  保存済みの変更を今すぐ記録

  kakikake scan
  kakikake --vault <フォルダ> scan

保存が終わってから実行します。記録された内容は kakikake log で確認できます。
記録対象の設定は kakikake vault --help で確認できます。
自動記録は kakikake watch start、同期は kakikake sync で行います。
"#;

pub(super) const STATUS: &str = r#"Kakikake  記録と同期の状況

  kakikake status                     記録済みの状況と保留を確認
  kakikake status --path <相対パス>   作業ファイルと記録を比較
  kakikake status <バージョンID>      指定したバージョンの状態を確認

登録先とその配下では自動で選びます。指定するには kakikake --vault <フォルダ> status を使います。
自動記録の状態は kakikake watch status で確認できます。
"#;

pub(super) const LOG: &str = r#"Kakikake  ファイルの変更履歴

  kakikake log [today | yesterday | YYYY-MM-DD | --last-active-day]
               [--path <フォルダ>] [--file <バージョンID>] [--device <端末名>]
               [--before <バージョンID>] [--limit <件数>] [--cursor <カーソル>]

最近の変更をデフォルトで20件表示します。--last-active-day は昨日以前で最後に記録のある日を開きます。
--json の next_cursor を同じ条件の --cursor に渡すと、次のページを開けます。
各バージョンの内容は kakikake show <バージョンID>、自動記録のログは kakikake watch logs で確認します。
"#;

pub(super) const SEARCH: &str = r#"Kakikake  記録済みのメモを検索

  kakikake search <キーワード>... [--history] [--deleted] [--path <フォルダ>]
                  [--limit <件数>] [--cursor <カーソル>]

過去のバージョンを含めるには --history、削除済みも含めるには --deleted を付けます。
--json の next_cursor を同じ条件の --cursor に渡すと、次のページを開けます。
"#;

pub(super) const SHOW: &str = r#"Kakikake  バージョンを指定して内容を表示

  kakikake show <バージョンID>...                        指定したバージョンを表示
  kakikake show <バージョンID> --lines 2-5                                2行目から5行目を表示
  kakikake show <バージョンID> --compare current         現在のバージョンと比較
  kakikake show <バージョンID> --compare <比較先ID>      別のバージョンと比較

バージョンIDは kakikake log や kakikake search で確認できます。
"#;

pub(super) const ADD: &str = r#"Kakikake  作業フォルダへ書き込む

  kakikake add --new <相対パス> <本文>
  kakikake add --to <バージョンID> --stdin [--request-id <ID>]
  kakikake add --to <バージョンID> --stdin --preview
  kakikake add --to <バージョンID> --stdin --confirm <確認ID> --request-id <ID>

--stdin は標準入力から本文を読みます。Unix では他のアプリで保存中は追記しないでください。
"#;

pub(super) const BACKUP: &str = r#"Kakikake  暗号化バックアップ

  kakikake backup create --to <新規フォルダ> --key-file <復元キーの保存先> [--history] [--deleted] --preview
  kakikake backup verify --from <バックアップ> --key-file <復元キーのファイル>

1Password で復元キーを管理する場合
  kakikake backup create --to <新規フォルダ> --op-account <アカウントID> --op-vault <保管庫ID> [--history] [--deleted] --preview
  kakikake backup verify --from <バックアップ> --op-account <アカウントID> --op-vault <保管庫ID> --op-document <復元キーのDocument ID>

バックアップごとに新しい復元キーを保存します。表示された Document ID を対応するバックアップと一緒に控えます。
保存結果が不明なら再作成せず、保管庫で Kakikake Backup <backup_id> を探し、Document の ID で backup verify を実行します。
PATH 上の op 以外を使う場合は --op-exe <絶対パス> を追加します。

保存後に scan し、作業フォルダ、データフォルダ、同期先の外にある新しい絶対パスを指定します。
--history は通常削除済みの履歴も含みます。内容を確認し、同じ条件で --preview を
--confirm <確認ID> に置き換えます。作成後は同じ復元キーで backup verify を実行してください。
復元手順は kakikake restore --help で確認できます。
"#;

pub(super) const RESTORE: &str = r#"Kakikake  履歴やバックアップから復元する

  kakikake restore <バージョンID> --to <新規ファイル>
  kakikake restore --from <バックアップ> --key-file <復元キーのファイル> --to <新規フォルダ>
  kakikake restore --from <バックアップ> --op-account <アカウントID> --op-vault <保管庫ID> --op-document <復元キーのDocument ID> --to <新規フォルダ>
  kakikake restore --from cloud --git <ローカルのベアリポジトリの絶対パス> --key-file <同期キーのファイル> --to <新規フォルダ> [--history] [--deleted]
  kakikake vault export --to <新規フォルダ> [--history] [--deleted] --preview

同期先からの復元はローカルのベアリポジトリ、または --gcs <URI> --gcs-emulator 127.0.0.1:<ポート> だけです。
--from cloud でも --key-file <同期キーのファイル> の代わりに --op-account <アカウントID> --op-vault <保管庫ID> --op-document <同期キーのDocument ID> が使えます。
PATH 上の op 以外を使う場合は --op-exe <絶対パス> を追加します。
作業フォルダ、データフォルダ、同期先の外にある新しい絶対パスを指定します。既存のフォルダは空でも使えません。
記録済みのバージョンが対象です。保存後に scan し、complete と omissions を確認してください。
削除したファイルもエクスポートするには --deleted が必要です。
.Kakikake-出力未完了.txt が残っていればその出力は未完了です。元のファイルを残し、別の場所に出力してください。
Unix では復元を中断すると、一部だけ書き込まれたファイルが残ることがあります。
"#;
