# Windows M4 の試用版を PowerShell で導入する

- 状態 完了
- 担当 Kakikake｜Rust実装（内ループ）
- 依頼元 内ループ責任者
- 関連 [外025](../outer/025-first-use-guide.md) ／ [外026](../outer/026-public-release.md) ／ [M4](../../docs/development/live-windows-watch-validation.md) ／ [手順](../../docs/development/trials/windows-watch.md)

## 目的と範囲

PowerShell の1行で既存の Windows x64 M4 を導入し、開発環境や GitHub へのログインなしで試す。編集はこの票、新規 `install.ps1`、必要なら新規 `probes/windows_install.ps1` のみ。実行物・アーカイブ・既存案内は変更しない。リリース用アセット名は `install.ps1`。責任者が公開前に入力を固定し、実際のURL確認とREADMEを担当。

- 対象は Windows x64 ローカル NTFS。PowerShell 7 に対応し、可能なら標準の Windows PowerShell 5.1 でも導入できるようにする。M4 の同梱手順自体は PowerShell 7 用。
- URL は `https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.1/kakikake-m4-windows-x64.zip`、SHA-256 は `a77c9ee9560b6d69ebac72d874dd3f97f147aaaf19ce7fe5c8853d91dedfc54b`。本体の同梱2ファイルとそのハッシュは [内019](019-windows-watch-qa.md)。ローカル入力は `target/kakikake-m4/kakikake-m4-windows-x64.zip`。リリースURLはまだない。HTTPSの検証は維持し、取得・照合失敗時や非対応環境に誤った実行物を残さない。実行物や同梱物の置換、祖先のリンク経由の誤書き込みにも注意する。
- 既定の新規先は `$env:LOCALAPPDATA\KakikakePreview\v0.1.0-preview.1`。既存の `Kakikake` 管理先には触れない。環境変数 `KAKIKAKE_INSTALL_DIR` で絶対パスの導入先を指定できるようにし、親が存在する専用の隔離先だけを試験に使う。導入物は `kakikake.exe` と `README-ja.md` のみ。同一内容の再実行は成功、異なる既存先・未知の内容を上書き・削除しない。PATH、プロファイル、自動起動、実データ・管理先・認証設定を変更しない。開始時に記録・常駐・同期は行わない。
- 外部通信なし。実行は隔離先で、取得処理のローカル代替などで検証する。通常ユーザー権限のみ。必要なら Windows のサンドボックス制約と通常権限の違いを区別。公開や配布、リモートへの接続、他セッション、コミット・プッシュは行わない。

## 完了条件

導入方法・再実行・異常時の保全・起動確認・取り除き方、利用上の制約、固定スクリプトのSHA-256を返却。既存先を守り、異常時は明示して止める。既存の試用範囲・利用者設定を変更しないと実現できない場合は責任者へ判断を戻す。独立QAは別に依頼する。

## 経過と結果

- 2026-12-31 03:37 UTC　内ループ責任者　Windows版の導入と回帰を依頼。
- 2026-12-31 03:38 UTC　Rust実装担当　受領。内019とM4の入力を照合し、新規の隔離先で導入、再実行、既存先の保全、起動と撤去を確認する。実接続は行わない。
- 2026-12-31 03:46 UTC　Rust実装担当　[内022](022-windows-uninstall.md)の追加依頼に従い、導入物を固定2ファイルと専用の印1個に変更。手動展開物や移動・複製を元の導入先として認めない。
- 2026-12-31 03:56 UTC　Rust実装担当　[内023](023-windows-release-files.md)の配布用ZIPを最終入力とし、導入物を第三者表示を含む4点に更新する。
- 2026-12-31 04:03 UTC　Rust実装担当　[install.ps1](../../install.ps1) と [回帰試験](../../probes/windows_install.ps1) を返却。配布用ZIPでの最終結果とSHA-256は[内023](023-windows-release-files.md#提出版と検証結果)。[撤去は内022](022-windows-uninstall.md#撤去方法と保護条件)。独立QA、公開後の取得確認と案内は責任者へ。

## 導入方法と確認した範囲

公開してURLと内容を確認した後の操作案。新しい64ビット版PowerShellで実行する。以下はGitHub Releasesで公開されたスクリプト自体を信頼する場合の短い手順。実行前にスクリプトも照合する場合は、別途ダウンロードし、[内023](023-windows-release-files.md#提出版と検証結果)のSHA-256と一致することを確認する。

```powershell
& ([scriptblock]::Create([Net.WebClient]::new().DownloadString('https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.1/install.ps1')))
```

- Windows x64 のローカルNTFS、通常ユーザー権限。Windows PowerShell 5.1 と PowerShell 7 で確認した。既定は `$env:LOCALAPPDATA\KakikakePreview\v0.1.0-preview.1`。変更する場合は親が存在する未使用の絶対パスを `KAKIKAKE_INSTALL_DIR` に指定する。ドライブ文字から始まる通常表記で235文字まで。リンクや短い別名、大小文字を区別するフォルダー、管理先の配下は使わない。Windowsのファイル操作を呼ぶため、標準の `Add-Type` が使用できる環境が必要。実行ポリシーの変更は行わない。
- 配布用ZIPと全3ファイルのSHA-256をメモリで照合する。親を固定して導入先を新規作成し、専用の印を含む4ファイルを書き戻して照合した後、同じハンドルで実行ファイルの名前を最後に確定する。既存先は全体が一致する場合のみ取得なしで成功。不明な内容、使用中、リンク、内容の相違があれば既存先を保持し、別の新しい場所で試す。
- 通常表示は英語。導入だけで記録や常駐、同期、PATH変更、自動起動登録は行わない。表示されたフォルダーで別途 `.\kakikake.exe --help` を実行できる。日本語の `README-ja.md` はPowerShell 7で、新規の隔離場所と架空メモだけに使う。現在の試用範囲を広げない。
- 原版M4のローカル照合後に[内023](023-windows-release-files.md)の配布版へ移行した。開発中、Windowsでファイルを開いたまま親を改名すると失敗したため、親を固定して同じフォルダー内で各ファイル名を確定する方式に変更した。末尾の区切りや管理先の表記ゆれも正規化して保護した。
