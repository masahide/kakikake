# 既存の非公開試験先で以前の記録に触れずに新しい試験を分ける

- 状態 完了
- 担当 Kakikake｜Rust実装（内ループ）
- 依頼元 内ループ責任者
- 関連 [外006](../outer/006-two-pcs.md) ／ [外021](../outer/021-macos.md)

## 目的と範囲

以前の試験がある GitHub リポジトリで、新しい架空データ専用の独立したブランチを使用する。従来の固定ブランチの意味は変えない。任意の参照・URLや接続先設定を受け付けない。

- GitHubとして受理済みの URL にのみ末尾に #trial- と小文字の16進数32桁を指定できるようにする。この場合は厳密に refs/heads/kakikake-trial- と同じ32桁だけを参照する。Gitには末尾指定を除いたURLを渡す。通常は従来どおり。ローカルパスに含まれる # は従来の名前どおり扱う。新旧とも不正な入力、別の参照名、暗黙の代替・履歴の上書きを許さない。確認済みの直前の先頭にのみ正しい子をつなぎ、作成時には既存の先頭があれば拒否する。異なる試験先間で既存のキャッシュや検証済みの先頭を使い回さない。
- 編集は本票、src/live/storage/git.rs と src/live/storage/git/ 配下のみ。実機の接続・認証・外部サービス・実アカウントの使用なし。設定変更、他セッション、コミット、プッシュなし。試験は新規の一時領域、架空入力、テスト用ローカル bare Git のみ。既存の Windows Git 周辺試験では既に通常権限が必要と分かっている。必要時は同じローカル試験に限り承認のある通常権限が使える。製品の接続に関わる設定や認証手段は変更しない。
- 現在のテスト・ビルドと並行するため、対象外の全体整形を避ける。手元での合流試験・OS間での確認・実際の通信と手順は責任者が行う。

## 完了条件

複数の対象を同じ bare に分けて読み書きし、初期化・先頭の照合と再取得・競合・既存の参照と内容の保存を確認する。必要なら試験専用の設定をテスト内だけで用いる。対象の回帰、変更点と限界を本票に記し、責任者に返却。入力表現や利用者への影響で相談があれば先行して返す。

## 経過と結果

- 2026-12-31 01:51 UTC　内ループ責任者　内012を返却後に依頼。GitHubへの実接続は責任者のみが担当。
- 2026-12-31 01:51 UTC　Rust実装担当　受領。既存の参照とキャッシュの扱いを確認し、新規のローカル bare Git だけで分離と回帰を検証する。
- 2026-12-31 02:05 UTC　Rust実装担当　実装とWindowsローカルでの回帰を完了。対象の単体26件・実プロセス16件が成功。提出版を固定し、実接続とOS間の確認を内ループ責任者へ返す。

### 実装と利用時の条件

- 入力は従来の HTTPS、SCP形式のSSH、`ssh://git@github.com/` の3形式で、GitHub のリポジトリ名または `.git` の直後にだけ `#trial-<小文字16進32桁>` を許す。初期化側と参加側で同じ末尾を使う。Git の転送には従来と同じ正規化済みURLを渡す。指定なしとローカル bare の参照先は従来の `refs/heads/kakikake-v1`。ローカルパスの `#` はファイル名の一部。
- 試験指定時は `refs/heads/kakikake-trial-<同じ32桁>` を先頭照会・応答名の照合・取得・送信条件・更新先で共用。作成には先頭がないこと、更新には検証済みの先頭と新しいコミットの親が同一であることを求める。先頭の消失時は他の参照に切り替えない。通常・試験とも、競合相手が先に同一のコミットを作り、Git が「既に同じ」で終了0を返す場合も、今回の更新を成立とせず `Fault::Stale` で再照合する。
- 試験先ごとに管理領域内の別の bare を使用。通常の `cache.git` と同じ9文字になるように、試験用の名前を `t` と識別値の先頭8桁にした。指定キャッシュ名、正規化したURL、参照名から算出した識別値全体を `kakikake-trial` に保存し、Git 処理の前に照合する。同じ短い名前で識別値が違う場合、識別値が欠けた場合、試験用を通常用として開いた場合は拒否する。キャッシュを上書きしたり、別の試験の検証済み先頭を採用したりしない。
- 実装は `src/live/storage/git.rs`、同階層の `git/repo.rs` と `git/tree.rs`。試験は `git/tests.rs` と `git/repo.rs`。開始時点は `main@fd75003` と既存の未コミット差分。内001の長いパスの対応を維持した。接続設定、認証手段、CLIの引数、依存関係は変更していない。

### 検証

1. 先行試験で有効な末尾が `Invalid` となることを再現。修正後は許可済み3形式の `.git` 有無を確認。桁数違い、大文字、非ASCII、重複・任意の参照・その他の余分な文字、不正URLは拒否した。実在するローカルの `#data` と `#trial-<32桁>` 付きフォルダには通常の参照で書き込めた。
2. 同じ一時 bare に通常と試験2本の独立した履歴を作り、同名のデータに別の内容を持たせた。新しい端末で取得・検証して更新し、最初の端末で再取得と再起動後の先頭を確認した。圧縮済みの参照、通常と試験の履歴・内容、`main`、タグ、似た名前の別ブランチを照合した。先頭を検証する前の読み取り・更新や別のキャッシュにしかないデータの再利用も拒否した。
3. 同じ秒・同じ内容での作成競合が一度成功扱いになることを再現し、修正。既にある作成・更新候補そのものを再度送る試験で時計に依存せず拒否を確認した。別の編集との競合、先頭の削除、別の参照を指す場合、識別値不一致・欠落も確認した。
4. 試験用の長いディレクトリ名では Windows の管理パス251文字相当で初期化に失敗した。9文字に収めた後は同じ境界で初期化、別端末からの取得と更新、元の端末での再取得に成功。通常の実プロセス試験も再実行した。

対象の単体26件、既存の実プロセス16件が全件成功。同一内容の作成・更新と先頭消失の競合試験は、修正後さらに5回続けて成功した。ビルド、変更した4ファイルの `rustfmt --check`、Clippy、対象の `git diff --check` も成功した。以下は実行した対象コマンド。専用の `target/inner-git015/tmp` を一時先に指定し、Git 補助プロセスが必要な試験は承認された通常の Windows ユーザー権限で実行した。

```powershell
rtk proxy "$HOME\.cargo\bin\cargo.exe" build --locked --offline --target-dir target/inner-git015 --bin kakikake
rtk proxy "$HOME\.cargo\bin\rustfmt.exe" --check --edition 2024 --config skip_children=true src/live/storage/git.rs src/live/storage/git/repo.rs src/live/storage/git/tree.rs src/live/storage/git/tests.rs
rtk proxy "$HOME\.cargo\bin\cargo.exe" clippy --locked --offline --target-dir target/inner-git015 --bin kakikake --tests --all-features -- -D warnings
rtk proxy "$HOME\.cargo\bin\cargo.exe" test --offline --locked --target-dir target/inner-git015 --bin kakikake cli::live::storage::git:: -- --test-threads=2
rtk proxy "$HOME\.cargo\bin\cargo.exe" test --offline --locked --target-dir target/inner-git015 --test live git:: -- --test-threads=2
```

実接続なし。試験専用の `#[cfg(test)]` で、GitHub 形式の入力から選択した参照を新規のローカル bare に向けて検査した。実際の GitHub での通信・認証・権限、OS間の相互運用、全体の合流確認は責任者の担当。既存のリポジトリに対する書き込み、実アカウントの利用、設定変更は行っていない。

### 提出版の SHA-256

対象検査の前後で一致した。

```text
88f75061afde65f3a119120dda12b0ed591bac78ff7312847d238d2ec5e0538e  src/live/storage/git.rs
f7345724b42b61a95994c828c0d16d4f35efb9692c5a8769aca59b91f97e90d1  src/live/storage/git/repo.rs
2c4dc0453b42d5bf2effceb80ff318e93e2245dd933b83ecdfcd3c861a96e506  src/live/storage/git/tests.rs
b9cfc6f3a80e82589f4443994927dc1efe511ddb77233e6722948f000963d49b  src/live/storage/git/tree.rs
```
