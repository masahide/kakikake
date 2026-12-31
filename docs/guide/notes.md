# 注意事項

[環境](#対応環境とバージョン) ／ [ファイル](#記録するファイル) ／ [鍵](#鍵の保管) ／ [同期](#同期先) ／ [復元](#バックアップと復元) ／ [インストール](#導入や削除で止まった場合)

## 対応環境とバージョン

[インストール](../../README.md#インストール)で入る本体は [v0.1.0-preview.1](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.1) です。コマンド別のヘルプと `watch logs` は[ソースからビルドした開発版](../development/build.md)で使えます。

| 動作を確認した環境 | 必要なもの |
| --- | --- |
| Windows x64 | ローカル NTFS、64ビットの Windows PowerShell 5.1 または PowerShell 7 |
| macOS 27.2、Apple Silicon | arm64 の bash または zsh、curl、tar、shasum、削除時に lsof |
| WSL Ubuntu 24.04 x86_64 | Linux 側の領域、glibc 2.39 以上、bash または zsh、curl、tar、sha256sum、削除時に lsof |

旧版との互換性は[開発記録](../development/current-iteration.md)にまとめています。Windows の自動記録には保存時の競合を修正した M4 以降を使います。公開中の Windows 本体は M4 です。

## 記録するファイル

- 自分で管理するローカルフォルダを使い、元のファイルのバックアップを別に残します。ほかの自動同期との併用、リンク、登録後のフォルダ移動は避けてください。WSL では `/mnt/c` の外に置きます。
- 対象は1ファイル16 MiBまで。本文を検索できるのは UTF-8 の `txt md markdown mdown org rst adoc text csv tsv log json yaml yml` です。画像と PDF は名前で検索できます。
- 名前がドットで始まるファイルやフォルダ、名前の先頭または末尾が `~` のファイルは記録しません。
- 記録できるのは保存後に読み取れた内容です。未保存の入力や短時間の連続保存の途中経過は残らないことがあります。保存に失敗したら、エディタを閉じずに自動記録を止め、編集内容を別名で残してください。

## 鍵の保管

作業ファイルは平文です。Kakikake は履歴の本文と同期データを暗号化します。端末内の鍵は Windows では DPAPI、Mac・Linux では所有者専用ファイルで保護します。

- `.recovery` は別の端末で同期に参加するための控えです。パスワードなしで使えるため、作業フォルダ、リポジトリ、チャットに入れず、安全な経路で本人の端末に渡します。
- 受け取り先では自分だけが読める通常ファイルにします。Mac・Linux の例は `chmod 600 "$HOME/notes.recovery"` です。Windows は本人専用のフォルダにコピーします。
- バックアップ用の鍵は作成のたびに変わります。対応するバックアップが分かるようにし、別の安全な場所に保管してください。

## 同期先

- `--private` はリポジトリが非公開であると利用者が確認したことを示します。GitHub の公開設定は変更しません。過去のコミットには暗号文が残り、件数や通信時刻も分かり得ます。
- HTTPS は既定で Git Credential Manager を使います。SSH には登録済みのホスト鍵と対話なしで使える鍵が必要です。同じリポジトリなら端末ごとに接続方式を選べます。[Git の接続設定](../design/github-storage.md#urlと認証)
- 初回から送信を除外するには `vault init` に `--exclude "個人用"` のように相対パスを付けます。後から除外しても送信済みの内容は残ります。機密情報の[自動検出](../design/secret-access.md)には限界があります。
- `vault init` は最初の1回だけです。`already_exists` が出たら、既存の登録や鍵を消さず、`kakikake --vault "$HOME/notes" status` で登録先を調べます。

### Windows で管理領域のパスが長すぎる場合

既定の管理先は `%LOCALAPPDATA%\Kakikake\vaults-v1` です。新規登録で `management_path_too_long` が出たら、短い専用の絶対パスを `KAKIKAKE_HOME` に指定します。目安は166文字以内です。登録後も同じ設定を使います。既存の履歴や未送信の変更は移動しないので、元の管理先と鍵を残してください。

## バックアップと復元

- 作業・管理・同期フォルダの外に新しい絶対パスを指定します。取り出しと復元の出力は平文です。作成済みのバックアップは `kakikake backup verify --from "$HOME/backup" --key-file "$HOME/backup.key"` で検査できます。
- 不足の表示や `.Kakikake-出力未完了.txt` が残っている場合、出力は未完了です。中断時は元の記録と鍵を残し、新しい保存先でやり直します。
- 履歴整理で取り除いた本文は戻せません。共有履歴の整理は全端末に影響します。隔離の解除・破棄や履歴整理の後は旧版で台帳を開けない場合があります。

## 導入や削除で止まった場合

- Windows は [v0.1.0-preview.3 のスクリプト](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.3)、Mac・Linux は `main` の [install.sh](../../install.sh) と [uninstall.sh](../../uninstall.sh) を実行します。取得元を確認し、OS が拒否した場合は保護設定を変えずに中止してください。
- Mac・Linux で `curl:` のエラーが出たら、終了コードだけで成功と判断しないでください。自動処理では bash または zsh で先に `set -o pipefail` を有効にします。
- コマンドが見つからないときは端末を開き直します。Windows では `Get-Command kakikake -All`、Mac・Linux では `type -a kakikake` で場所を調べられます。
- アンインストールはインストール先の外で行います。使用中やファイルの変更で止まった場合は、追加したファイルを保全し、アプリを閉じてから再実行してください。

### 別の場所に導入済みの場合

`KAKIKAKE_INSTALL_DIR` で保存先を指定した場合は PATH が変わりません。実行ファイルの絶対パスで起動し、削除時も導入時と同じ指定を使います。既定の場所にも導入したい場合は、変数を設定していない端末で[インストール](../../README.md#インストール)します。
