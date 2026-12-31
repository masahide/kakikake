# 配布版の Windows 導入・撤去に第三者表示を含める

- 状態 完了
- 担当 Kakikake｜Rust実装（内ループ）
- 依頼元 内ループ責任者
- 関連 [外025](../outer/025-first-use-guide.md) ／ [外026](../outer/026-public-release.md) ／ [外027](../outer/027-uninstaller.md) ／ [内020](020-windows-install.md) ／ [内021](021-third-party-notices.md) ／ [内022](022-windows-uninstall.md)

## 目的と範囲

試験済みの M4 原版は保持し、単独取得でも第三者表示が届く配布用 ZIP を用意した。内020・022 と合わせ、今回の公開向けには次の最終条件で `install.ps1`、`uninstall.ps1` と `probes/windows_install.ps1` を調整・再確認する。編集はこれらのファイルと自身の票のみ。

- 使用する固定 ZIP は `target/v0.1.0-preview.1/kakikake-v0.1.0-preview.1-windows-x64.zip`（5,109,690バイト）、SHA-256 は `c3714eab7c2e1705422d321dab496d3dbec0b1580e2d799f906ecb4a9c734ca7`。URL は `https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.1/kakikake-v0.1.0-preview.1-windows-x64.zip` に変更する。
- 実行物・案内の内容は原版と同一。追加の `THIRD-PARTY-NOTICES.txt` は3,430,285バイト、SHA-256 は `e340d09a864c433bd5b5765e33a951b761543cbb05d87934eab601bdbc8b8f89`。専用の印も合わせた4ファイルを導入・再確認・撤去する。追加した表示ファイルの変更・欠落にも注意する。
- 以前の試験先は使わない。導入先・保全・使用中・通信なし等の条件は内020・022を維持。スクリプトは LF で固定する。本人の実データ・認証・環境設定に触れず、外部接続・コミット・プッシュはしない。配布用アーカイブと表示の原本は変更しない。

## 完了条件

配布用 ZIP を使用した結果、試験条件、スクリプトの SHA-256 と注意点を返す。独立QAは固定後に依頼する。

## 経過と結果

- 2026-12-31 03:55 UTC　内ループ責任者　配布用 ZIP に対する Windows 側の対応を依頼。
- 2026-12-31 03:56 UTC　Rust実装担当　受領。配布版の3ファイルに導入先の印を加え、新規の試験先で導入と撤去の全条件を再確認する。
- 2026-12-31 04:03 UTC　Rust実装担当　配布版による両PowerShellのローカル回帰を完了。内020・022と合わせて編集停止。独立QAと公開後の実URL確認は内ループ責任者へ。

## 提出版と検証結果

下記はLFのまま固定したSHA-256。対象は上記の配布用ZIPで、5,109,690バイトと全3ファイルのハッシュを照合した。実行物と案内は内019のM4原版と一致。原版・配布用ZIPは前後で不変。

| ファイル | SHA-256 |
| --- | --- |
| [install.ps1](../../install.ps1) | `12ef7dd4f663cc03f1b94fe85aab493c68bdef67dd09cc855c70c20f27491881` |
| [uninstall.ps1](../../uninstall.ps1) | `d3a458c69c4b3b3f77adb8ed0d8414b2a8d1056152e28fce7a6fdb6068e30483` |
| [probes/windows_install.ps1](../../probes/windows_install.ps1) | `e0bc35cde83d71d5c3b2b18f2ccb2ba3c070fd6866e30b6fd5d20ab0ae1efc59` |

操作案は[導入](020-windows-install.md#導入方法と確認した範囲)と[撤去](022-windows-uninstall.md#撤去方法と保護条件)。通常のWindowsユーザー権限で、リポジトリ直下から次の2本を実行した。

```powershell
rtk proxy pwsh.exe -NoProfile -NonInteractive -File .\probes\windows_install.ps1
rtk proxy powershell.exe -NoProfile -NonInteractive -File .\probes\windows_install.ps1
```

| 環境 | 回帰結果 |
| --- | --- |
| PowerShell 7.7.0 | 131件成功、終了0 |
| Windows PowerShell 5.1.26100.10248 | 129件成功、終了0 |

- 試験ごとに新規の隔離先を使い、取得する1か所をメモリ内で差し替えた。HTTPSの転送成功、HTTPへの転送拒否、通信エラー、404、ZIP破損、各ファイルの照合不一致を模擬した。CPU・ファイルシステムの対象外条件も模擬。実URLへの接続、認証、公開操作は行っていない。
- 導入4点、既定先と日本語・空白・角括弧を含む指定先、同一内容の無変更再実行、ヘルプと内蔵デモ、使用中、撤去・再撤去・再導入を確認。デモは架空の出力を使い、管理先の新設はなかった。別版と既存の架空管理先を保持し、処理前後でPATH・作業場所・試験用環境変数の不変を確認した。
- 第三者表示の内容変更・欠落・同内容別実体・使用中・読み取り専用を含む保護を確認した。導入時の一時ファイルの破損、改名途中の例外、別ファイルとの競合、削除予約中と確定後の追加も試験した。予備試験ではサンドボックスが標準モジュールとジャンクション作成を制限した。最終試験は通常権限で実施。フォルダーの名前付きストリームを作る2件はPowerShell 7のみ。ファイルの名前付きストリームは両環境で検証した。専用一時先の残りは0件。
- 条件を満たしたのはこの固定版での実装回帰。独立QA、公開実物のダウンロード・リダイレクト・TLS・配布時の改行維持、管理端末固有の制限、異なる物理環境や電源断は未確認。公開用のスクリプトは改行変換せず、固定したSHA-256を照合する。
