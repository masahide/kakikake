# 開発記録

まず[各版の検証結果と未確認点](./current-iteration.md)で、対象の版と OS を確認してください。各記録の試験条件やコマンドは当時のものです。現在の操作手順は[ユーザーガイド](../guide/README.md)にあります。

## 実機での検証と配布

| 記録 | 確認した内容 |
| --- | --- |
| [初期版の検証](./live-validation.md) | Windows 上での保存、履歴の照合、別環境への同期 |
| [M3 の検証](./live-maintenance-validation.md) | Windows・WSL Ubuntu・Mac 間の同期、復元、隔離、履歴整理。Windows の常駐中に発生した保存の競合 |
| [Windows M4 の常駐と保存](./live-windows-watch-validation.md) | M3 で競合した保存と置換の再試験、常駐の継続と再起動 |
| [試用版の配布確認](./release-validation.md) | 公開したアーカイブ、取得から撤去までの確認 |
| [Windows PowerShell 5.1 への対応](./windows-powershell-compat.md) | 旧版の導入失敗の原因と修正後の確認 |

## 試作と調査

- [実装前の技術検証](./verification.md)と[検証コード](../../probes/)に、保存や同期を試した条件と再実行手順があります。
- [読み取り試作の記録](./r1-r4.md)に、初期の一覧、検索、原文参照の試験結果を残しています。
- [既存製品との比較](./memory-product-comparison.md)と[作業再開の実験計画](./resumption-experiments.md)では、過去の一行を見つけて仕事を再開するまでの手間を扱います。

[ドキュメントの目次](../README.md) ／ [設計](../design/README.md) ／ [過去の作業記録](../../tasks/README.md)
