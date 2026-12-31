# ユーザーガイド

| やりたいこと | 手順 |
| --- | --- |
| 初めて使う | [インストールと起動確認](./first-use.md#導入と起動確認)・[取り除く](./first-use.md#取り除く) |
| 上書き前の内容を開く | [ファイルを保存し、以前の一行を検索する](./first-use.md#実ファイルで履歴を確かめる) |
| すでにあるファイルを取り込む | [コピーを登録する](./first-use.md#手元のファイルのコピーを登録する) |
| 複数の端末で同期する | [同期前の確認](./live-vault.md#同期を使う前に)・[GitHub](./live-vault.md#githubで同期する)・[Google Cloud Storage](./live-vault.md#gcsで同期する) |
| 作業中の変更を自動で記録する | [常駐の開始・停止](./live-vault.md#常駐中の記録)・[Windows の例](./live-watch-windows.md)・[Mac と WSL Ubuntu の例](./live-unix.md) |
| 保存した内容が他の端末に届かない | [動作ログ](./live-vault.md#常駐の動作ログ)・[送信と受信を確認する](./live-vault.md#どこまで届いたかを確かめる)・[競合と保留を解決する](./live-vault.md#競合と保留を解決する) |
| 履歴を取り出す、バックアップから戻す | [平文の取り出し](./live-maintenance.md#平文で取り出す)・[バックアップと復元](./live-maintenance.md#暗号化して保存し別の場所へ復元する)・[履歴整理](./live-maintenance.md#隔離編集と履歴整理の判断) |

複数端末で使う場合は、最初の端末で `vault init` を実行するときに同期先を指定します。ほかの端末では `vault join` を使います。

公開済みの導入スクリプト `v0.1.0-preview.3` が取得する本体は `v0.1.0-preview.1` です。コマンド別のヘルプや `watch logs -f` は[開発版](../../README.md#開発用にソースからビルドする場合)で使えます。

[ドキュメントの目次](../README.md) ／ [各版の検証結果](../development/current-iteration.md)
