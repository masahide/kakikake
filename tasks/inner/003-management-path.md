# 管理領域自体が長すぎる場合の初期化・参加と保全を確認する

- 状態 完了
- 担当 Kakikake｜Rust実装（内ループ）
- 依頼元 内ループ責任者
- 関連 [外004](../outer/004-git-path.md) ／ [内001の260・340文字の結果](001-long-git-path.md#限界と引き継ぎ)

## 目的と範囲

基準は内001提出版（fd750031 + 内001のRust差分3件）。内001の分離ビルドを再利用できる。キャッシュが260・340文字になる場合の初期化・参加で、利用者が原因と保全・復旧方法を判断できるようにする。無理に全長を通す必要はない。動く範囲を維持し、対応できない場合は登録・控え・原本を作る前に利用者が分かる形で停止することを優先。長さ以外の原因を断定しない。

編集対象は src/live/setup.rs の登録処理のみ（並行作業で追加した Export は維持）、src/live/crypto/windows.rs、src/live/error.rs（長いパス関連のみ）、tests/live/git.rs と docs/live-vault.md の長いパス段落。同じファイルのほかの変更を戻さない。別の対象が必要ならその範囲を責任者に知らせる。実験とビルドは target/inner-git 下で分離。一括整形は避ける。既存のパス検査や権限検査を緩めない。架空メモ、隔離ローカルGitのみ。設定変更、外部通信、追加セッション、コミット、プッシュなし。

## 完了条件

既知の成功範囲の維持、範囲外の結果と利用者への案内、原本・未送信・既存の控えの保護を回帰で確認し、結果、入力差分、残る制約を責任者に返す。

## 経過と結果

- 2026-12-31 00:49 UTC　内ループ責任者　外004の追加分を依頼。
- 2026-12-31 00:50 UTC　Rust実装担当　受領。内001提出版の分離ビルドを基準に、登録前の判定と失敗時の保全を確認する。
- 2026-12-31 01:00 UTC　Rust実装担当　修正と対象回帰を完了。内ループ責任者へ返却。並行作業との統合、独立QAへの引き渡しと受け入れ判定を依頼する。

### 原因と対処

内001の Windows 版では、Git の長いパスを許可しても、登録時に作る管理用ディレクトリと台帳には別の制約があった。`cache.git` と `ledger.db` の絶対パスは同じ長さ。台帳を初期化する際の `ledger.db-journal` はさらに8文字長く、終端も必要になる。通常のドライブ表記で測定した結果は次のとおり。単位は UTF-16 コード単位。

| 登録後のキャッシュ予定長 | 内001 | 修正版 |
| --- | --- | --- |
| 205・239 | 参加成功 | 参加成功 |
| 251 | 初期化・参加成功 | 初期化・参加成功 |
| 252 | 終了1。初期化では控えと台帳ファイルまで作成 | 登録前に終了1 |
| 260 | 終了1。初期化では作業フォルダと控え、参加では照合用キャッシュが残る | 登録前に終了1 |
| 340 | 終了1。管理領域の親まで作成 | 登録前に終了1 |

[登録処理](../../src/live/setup.rs)で、管理領域・控え・作業フォルダの作成や参加用キャッシュの取得に先立ち、初期化時のパスが終端込みで260に収まるか検査する。通常表記の `KAKIKAKE_HOME` は166まで。拡張ドライブ表記でも Git を使う場合は通常表記に換算する。拡張表記で台帳だけ作れる場所でも Git の初期同期が終了7になったため。ローカル専用で通っていた拡張表記は維持した。保護・アクセス検査と `crypto/windows.rs` に変更なし。

[診断](../../src/live/error.rs)は終了1と `io_error` を維持し、この事前判定だけに `error.reason = management_path_too_long` を追加。通常表示と JSON の案内は同じ。原本・未送信分・元の管理領域・控えを残し、別の短い管理先で新規作成または同じ控えで参加する。[旧版で途中まで進んだ場合の手順](../../docs/live-vault.md#困ったとき)も記載した。

### 保全と回帰

- [実プロセス試験](../../tests/live/git.rs)を先行。内001で初期化・参加とも新しい理由がなく失敗。修正版では保全と復旧、拡張表記、別原因の対照を含む追加4件が成功。既存の控えへの初期化は終了6の `already_exists`、控えの親がなければ長さの理由を付けず終了1。
- 252・260・340で新しい管理先、控え、作業フォルダや原本を作らず、通常表示と JSON でパスや入力を出さずに停止。既存の原本、控え、同期先の先頭、元端末の送信待ちを維持。別の短い管理先に同じ控えで参加してから元端末が追記を送信し、本文と版IDが一致した。別途、内001が260で残した照合用キャッシュ6ファイルと控えの実体・サイズ・更新時刻も修正版での再試行で不変。
- Windows、Git for Windows 2.55.0.windows.3。分離版の build、fmt --check、全ターゲット・全機能の Clippy（警告もエラー）、Git 単体18件、Git 実プロセス16件、ローカル実プロセス9件が成功。Git の補助プロセスは承認済みの通常ユーザー権限で実行。一時先は試験プロセス内で `target/inner-git/tmp` を指定した。外部サービス、他の環境、並行作業を含む統合版は未検証。この判定で作業フォルダや控え自体の長さ、権限など別の失敗は予測しない。

### 再現と入力差分

内001の分離入力100ファイルのうち下記の Rust 3ファイルのみ更新。共有ツリーの `setup.rs` はこのほかに並行作業の `Export`・`Prune` 定義と呼び出しを保持。再検査時は短い一時先で次を実行する。

```powershell
rtk proxy "$HOME\.cargo\bin\cargo.exe" test --manifest-path target/inner-git/input/Cargo.toml --target-dir target/inner-git/isolated --locked --offline --test live git:: -- --test-threads=3
rtk proxy "$HOME\.cargo\bin\cargo.exe" test --manifest-path target/inner-git/input/Cargo.toml --target-dir target/inner-git/isolated --locked --offline --test live local::
rtk proxy "$HOME\.cargo\bin\cargo.exe" test --manifest-path target/inner-git/input/Cargo.toml --target-dir target/inner-git/isolated --locked --offline --bin kakikake cli::live::storage::git::
```

検証入力と利用手順の SHA-256

```text
08a1f6c2a8c8f22881869f8eab0d0a68a6fed9bffdfe8e2556b4d640cbc7c88a  src/live/setup.rs（分離版）
a2e14dc1f0a940c0bb16af8550dc2510376b0887247a8225c4b6902f91397ec8  src/live/error.rs
601235e103f60feea7e22cda62191ba2713b41a3fe1880c2d3b80c04bad5b089  tests/live/git.rs
37133f5d489d80308d542a7320f4bafbc8140eaac047e7a4e8adac7f4e58c576  docs/live-vault.md
```
