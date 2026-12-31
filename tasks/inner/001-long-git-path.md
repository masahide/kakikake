# 長い管理パスでのローカル Git 参加を直す

- 状態 完了
- 担当 Kakikake｜Rust実装（内ループ）
- 依頼元 内ループ責任者
- 関連 [外004](../outer/004-git-path.md) ／ [再現条件](../../docs/development/live-validation.md#ローカルgitの並列試験)

## 目的と範囲

基準は本体 main の fd750031aa4043f09cb4ce80cf74dda6c132587e。Git for Windows の長い管理パスで、既存の控えや未送信分を壊さず、別環境から参加し追記を往復できるようにする。実装は src/live/storage/git.rs と src/live/storage/git/、回帰は同配下および tests/live/git.rs、手順は docs/live-vault.md の長いパス関連段落に限定。ほかの変更が必要なら範囲を責任者に連絡。共有ファイルの一括整形は避ける。ビルド出力は専用の target/inner-git を使用。

架空メモと隔離したローカル bare Git に限る。ユーザー設定の変更・外部接続・コミット・プッシュ・他セッションの起動はしない。環境や権限の変更が必要なら責任者に戻す。

## 完了条件

既知の失敗を基準版で再現し、変更後の参加、追記の往復と回帰を確認する。限界と失敗時の保全手順を示す。試験結果と変更ファイル、未確認事項を残して責任者に返す。独立判定は別途依頼する。

## 経過と結果

- 2026-12-31 00:36 UTC　内ループ責任者　実装・回帰を依頼。
- 2026-12-31 00:38 UTC　Rust実装担当　受領。基準版 fd750031 と対象ファイルの未変更を確認。隔離した一時 bare で参加と双方向の追記を検証する。
- 2026-12-31 00:48 UTC　Rust実装担当　修正と対象回帰を完了。内ループ責任者へ返却。独立判定と、さらに長い管理領域の作成失敗を別途扱うかの判断を依頼する。

### 結果

- Windows、Git for Windows 2.55.0.windows.3。基準版と新しい参加試験で、短い対照は成功、登録後の `cache.git` が205文字になる端末Bは `vault join` で終了7の `sync_unavailable`。別途、基準版で同じ場所の `vault retry` も終了7を確認した。
- [Git 起動処理](../../src/live/storage/git/repo.rs)に Windows 限定で `-c core.longpaths=true` を追加。システム・ユーザー・リポジトリの設定変更なし。[単体試験](../../src/live/storage/git/tests.rs)で有効値とローカル設定への書き込みがないことを確認。[実プロセス試験](../../tests/live/git.rs)で長い場所での参加、停止中の追記と送信待ち、再開、相手の追記の取り込み、履歴IDの一致を確認した。
- 版をまたぐ試験では、基準版で参加に失敗した端末Bを、同じ場所で修正版の `vault retry` により復旧した。端末Aの未送信分は更新後も送信待ちで、送信とBからの追記を往復後、同じ控えでCも新規参加した。A・B・Cのキャッシュは順に178・205・239文字。全端末で原文と3版のIDが一致し、控えとBのキャッシュ設定ファイルの実体・サイズ・更新時刻は変わらなかった。
- 並行作業を除くため、基準版のビルド入力100ファイルを `target/inner-git/input` に展開。下記のRust差分3ファイルだけが異なることを照合した。出力は `target/inner-git/isolated`。ビルド、整形検査、全ターゲット・全機能の Clippy（警告もエラー）、Git 単体18件、Git 実プロセス12件が成功。初回のコピーで基準版の実行ファイルが再利用されたため、再ビルドしてハッシュの変化を確認後に両試験群を再実行した。
- サンドボックス内では対照も端末Aの初期化で失敗したため、Git 試験は承認された通常の Windows ユーザー権限で実施。試験子プロセスの一時先だけを `target/inner-git/tmp` に揃えた。外部サービス、実データ、資格情報、ほかの Git バージョン、対象外の試験群は未検証。

### 限界と引き継ぎ

登録後のキャッシュが260・340文字になる別条件では `vault join` が終了1の `io_error`。260文字の例では参加前の照合用キャッシュまで、340文字の例では管理領域の親まで作成され、いずれも登録用の台帳には至らなかった。参加側の原本は未作成、元端末の原本と控えは残った。一般的な上限は未確定。追加調査の候補は `src/live/ledger.rs` と `src/live/crypto/windows.rs` の管理領域作成で、票の範囲外のため未変更。[利用手順](../../docs/guide/notes.md#windows-でデータフォルダのパスが長すぎる場合)に、登録済みの初期同期の再試行、元の管理領域・原本・控え・未送信分の保全、別の短い場所で参加し直す場合の注意を記載した。

### 再現用の対象試験

基準版では実プロセス試験ファイルだけを重ね、修正版では下記のRust差分3ファイルを重ねて、別々にビルドする。短い一時先を使える Windows 上で実行する。

```powershell
& "$HOME\.cargo\bin\cargo.exe" test --locked --offline --target-dir target/inner-git --test live git::long_git_cache_allows_join_and_round_trip -- --exact
& "$HOME\.cargo\bin\cargo.exe" test --locked --offline --target-dir target/inner-git --bin kakikake cli::live::storage::git::
& "$HOME\.cargo\bin\cargo.exe" test --locked --offline --target-dir target/inner-git --test live git:: -- --test-threads=3
```

### 提出ファイルの SHA-256

```text
5a8a758198c7fb08ae1ef122db48d19346cff4e215ca28353120ab840e7664c5  src/live/storage/git/repo.rs
e4b8d3e7f0bb90fb88fc3803d0d4f146d2444d0ea1d5ae0bd4c5f4c81f57bf1d  src/live/storage/git/tests.rs
7e371701c1fa30c46594daeb9662cec7dd05d48ab76db0dfa8d270944561fa15  tests/live/git.rs
dde7dd3290b892c8bb2663c2988068145719048e92ff8deb7f0684cd6b33067c  docs/live-vault.md
```
