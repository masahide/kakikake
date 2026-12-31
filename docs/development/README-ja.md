# 開発記録

[English](./README.md) · 日本語

[バージョンごとの検証結果と未確認点](./current-iteration.md)から、対象の OS を確認できます。各記録の試験条件やコマンドは当時のものです。現在の操作手順は[ユーザーガイド](../guide/README-ja.md)にあります。

[ソースからビルドする](./build-ja.md) ／ [配布ファイルを作る](./build-ja.md#github-actions-で配布ファイルを作る) ／ [開発者向けの再現手順](#開発者向けの再現手順)

## 実機での検証と配布

| 記録 | 確認した内容 |
| --- | --- |
| [初期ビルドの検証](./live-validation.md) | Windows 上での保存、履歴の照合、別環境への同期 |
| [M3 の検証](./live-maintenance-validation.md) | Windows・WSL Ubuntu・Mac 間の同期、復元、隔離、履歴整理。Windows の自動記録中に発生した保存の競合 |
| [Windows M4 の自動記録と保存](./live-windows-watch-validation.md) | M3 で競合した保存と置換の再試験、自動記録の継続と再起動 |
| [配布ファイルの検証](./release-validation-ja.md) | GitHub Actions の成果物の照合とインストール・削除の確認 |
| [同期パックの比較](./sync-packs.md) | 1,000 件の転送量、GCS リクエスト数、1 件の読み取り、障害時の再試行 |

## 開発者向けの再現手順

以下は動作を再現するためのスクリプトです。通常の利用には[ユーザーガイド](../guide/README-ja.md)を使ってください。

- [上書き前の一行を取り出す](./trials/history.md)では、既存ファイルの取り込みと履歴検索を各 OS で確認します。
- [Windows の登録・追記と Git 同期](./trials/windows-vault.md)には、2 台目で同期キーを受け取るフォルダの作成例もあります。
- 試験用アーカイブには、[Windows の自動記録](./trials/windows-watch.md)、[Windows の復元と履歴整理](./trials/windows-maintenance.md)、[Ubuntu と macOS の記録と同期](./trials/unix.md)のうち対象の手順を同梱します。

## 試作と調査

- [実装前の技術検証](./verification.md)に、Python の試作で行ったテストと当時のコードへのリンクがあります。
- [読み取り試作の記録](./r1-r4.md)に、初期の一覧、検索、原文参照の試験結果を残しています。
- [既存製品との比較](./memory-product-comparison.md)と[作業再開の実験計画](./resumption-experiments.md)では、過去の一行を見つけて仕事を再開するまでの手間を扱います。

[ドキュメントの目次](../README-ja.md) ／ [設計](../design/README-ja.md) ／ [過去の作業記録](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/README-ja.md)
