# 注意事項

[English](./notes.md) · 日本語

[環境](#対応環境とバージョン) ／ [ファイル](#記録するファイル) ／ [キー](#キーの保管) ／ [同期](#同期先) ／ [復元](#バックアップと復元) ／ [インストール](#インストールやアンインストールで止まった場合)

## 対応環境とバージョン

[インストール手順](../../README-ja.md#インストール)は最新の正式版を対象にしています。[リリース一覧](https://github.com/masahide/kakikake/releases)のアーカイブに同梱した `README.md` または `README-ja.md` から、その版のガイドが開けます。

| 動作を確認した環境 | 必要なもの |
| --- | --- |
| Windows x64 | ローカル NTFS、64ビットの Windows PowerShell 5.1 または PowerShell 7 |
| macOS 27.2、Apple Silicon | arm64 の bash または zsh、curl、tar、shasum |
| WSL Ubuntu 24.04 x86_64 | Linux 側の領域、glibc 2.39 以上、bash または zsh、curl、tar、sha256sum |

GitHub 同期や 1Password を使う場合は、[端末ごとに必要なコマンドとログイン状態](../../README-ja.md#使う端末ごとに準備するもの)も確認してください。

開発ビルドを試す場合は、新しい作業フォルダとデータフォルダを使ってください。同期する端末には同じビルドを入れ、専用の空の同期先で始めます。

## 記録するファイル

- 自分で管理するローカルフォルダを使い、元のファイルのバックアップを別に残します。ほかの自動同期との併用、リンク、登録後のフォルダ移動は避けてください。WSL では `/mnt/c` の外に置きます。
- 対象は1ファイル16 MiBまで。本文を検索できるのは UTF-8 の `txt md markdown mdown org rst adoc text csv tsv log json yaml yml` です。画像と PDF は名前で検索できます。
- 名前がドットで始まるファイルやフォルダ（`.git`、`.DS_Store`、`.Spotlight-V100`、`.Trashes`、`.venv` など）は標準で除外します。開発ビルドでは [`.vscode` と `.kakikakeignore`](./README-ja.md#記録しないファイルを選ぶ) を明示的に有効にできます。名前の先頭または末尾が `~` のファイルは記録しません。
- 開発ビルドでは、どの階層でも `__MACOSX`、`$RECYCLE.BIN`、`System Volume Information`、`node_modules`、`__pycache__` の各フォルダと `Thumbs.db`、`ehthumbs.db`、`desktop.ini` を標準で無視します。追加のルールは [`.kakikakeignore`](./README-ja.md#記録しないファイルを選ぶ) に書けます。
- 記録できるのは保存後に読み取れた内容です。未保存の入力や短時間の連続保存の途中経過は残らないことがあります。保存に失敗したら、エディタを閉じずに自動記録を止め、編集内容を別名で残してください。
- 同じ場所に別の文書を同じ名前で置くと、元の文書の変更として同期されることがあります。履歴を分けたい場合や、送信前に確認したい場合は、事前に[置換保存を保留する設定](./sync-ja.md#文書が入れ替わる場所だけ置換保存を保留する)を使えます。

## キーの保管

作業ファイルは平文です。Kakikake は履歴の本文と同期データを暗号化します。端末用キーは Windows では DPAPI、Mac・Linux では所有者専用ファイルで保護します。

- **同期キー**は、ほかの端末から同期に参加するときに使います。パスワードなしで使えるため、作業フォルダ、リポジトリ、チャットに入れないでください。
- `.recovery` ファイルで渡すときは、安全な経路で本人の端末にコピーし、自分だけが読める通常ファイルにします。Mac・Linux の例は `chmod 600 "$HOME/notes.recovery"` です。Windows は本人専用のフォルダにコピーします。
- **復元キー**はバックアップごとに作成されます。対応するバックアップが分かるようにし、別の安全な場所に保管してください。
- [1Password で管理する](./1password-ja.md)場合は、本人だけが読める保管庫を使います。同期キーとバックアップごとの復元キーは別々の Document に保存します。通常の自動記録や同期は端末内のキーで動きます。

## 同期先

- `--private` はリポジトリが非公開であると利用者が確認したことを示します。GitHub の公開設定は変更しません。過去のコミットには暗号文が残り、件数や通信時刻も分かり得ます。
- GitHub.com と GitHub Enterprise Server のどちらも、セットアップでは GitHub CLI が非公開リポジトリを確認します。日々の同期では `git` が端末の認証設定を使います。HTTPS では Git に設定した認証ヘルパー、SSH では `core.sshCommand` や SSH エージェントをそのまま使えます。
- 自動記録を使う前に、この端末の Git から入力なしで接続できるか確認します。同じリポジトリでも端末ごとに異なる接続設定を使えます。[Git の接続設定](../design/github-storage.md#urlと認証)
- 以前の `KAKIKAKE_GIT_AUTH=gh` は使いません。Git の HTTPS 認証に GitHub CLI を使う場合は、対象サーバーの [`gh auth setup-git --hostname HOST`](https://cli.github.com/manual/gh_auth_setup-git) の設定が適用されます。Kakikake は Git の設定を変更しません。
- 初回から送信を除外するには `vault init` に `--exclude "個人用"` のように相対パスを付けます。後から除外しても送信済みの内容は残ります。機密情報の[自動検出](../design/secret-access.md)には限界があります。
- `vault init` は最初の1回だけです。`already_exists` が出たら、既存の登録や同期キーを消さず、`kakikake --vault "$HOME/notes" status` で登録先を調べます。

### Windows でデータフォルダのパスが長すぎる場合

デフォルトのデータフォルダは `%LOCALAPPDATA%\Kakikake\vaults-v1` です。新規登録で `management_path_too_long` が出たら、短い専用の絶対パスを `KAKIKAKE_HOME` に指定します。目安は166文字以内です。登録後も同じ設定を使います。既存の履歴や未送信の変更は移動しないので、元のデータフォルダとキーファイルを残してください。

## バックアップと復元

- 作業フォルダ、データフォルダ、同期先の外に新しい絶対パスを指定します。エクスポートや復元で出力するファイルは平文です。作成済みのバックアップは `kakikake backup verify --from "$HOME/backup" --key-file "$HOME/backup.key"` で検証できます。
- 不足の表示や `.Kakikake-出力未完了.txt` が残っている場合、出力は未完了です。中断時は元の記録と復元キーを残し、新しい保存先でやり直します。
- 履歴の整理で削除した本文は戻せません。共有履歴の整理は全端末に影響します。

## インストールやアンインストールで止まった場合

- [インストール手順](../../README-ja.md#インストール)でスクリプトの取得元を確認し、OS が拒否した場合は保護設定を変えずに中止してください。
- Mac・Linux で `curl:` のエラーが出た場合は、[リリース一覧](https://github.com/masahide/kakikake/releases)に対象の版とスクリプトがあるか確認します。自動処理でダウンロードの失敗も終了コードに反映するには、bash または zsh で先に `set -o pipefail` を実行します。
- コマンドが見つからないときは、Windows では `Get-Command kakikake -All`、Mac・Linux では `type -a kakikake` で場所を調べます。Windows は `%USERPROFILE%\.local\bin`、Mac・Linux は `$HOME/.local/bin` に PATH を通します。
- 手動で起動した `watch run` は作業フォルダで `kakikake watch stop` を実行してから更新・削除してください。`KAKIKAKE_HOME` は開始時と同じ値を使います。他の保存先の常駐があれば、その環境でも停止します。
- 識別できない同名のファイルやリンクは自動で置換しません。先にインストール先のファイルを確認してください。Windows の削除待ちが続く場合は、表示された一時ファイルの場所を確認します。
