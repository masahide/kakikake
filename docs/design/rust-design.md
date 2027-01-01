# Kakikake の Rust 実装設計

[全体設計](./design.md) ／ [型と保存形式](./data-model.md) ／ [CLI仕様](./cli-spec.md) ／ [復旧](./implementation.md) ／ [同期](./sync-protocol.md)

月曜に記録した `r2` は送信済みだ。火曜にエディタで一行足すと、記録が追いつくまでそのファイルには送信結果がない。`status r2` と `status --path` が両方とも「送信済み」と答えたら、利用者は最後の一行も別のPCに届くと思ってしまう。

この誤りを防ぐため、**照合結果に応じて持てる情報をRustの型で分ける**。一方、いまのファイルが本当に `r2` と同じか、停止直前の追記がどこまで済んだかは、実際のファイルとSQLiteを照合して決める。

## モジュールと処理の分担

WindowsのローカルNTFSを対象に、[Rust 2024 Edition](https://doc.rust-lang.org/edition-guide/rust-2024/index.html) と[stable ツールチェーン](../../rust-toolchain.toml)を使う。[一つのCargoパッケージ](../../Cargo.toml)の [`lib.rs`](../../src/lib.rs) が履歴・閲覧方針・読み取りを公開する。[`main.rs`](../../src/main.rs) が [`cli`](../../src/cli/mod.rs) から [ファイルの記録・同期・閲覧](../guide/README-ja.md) を呼び出す。CLI の結合試験では一時フォルダのファイルを登録し、保存・上書きした内容と履歴を照合する。

今の試作では [`live/watch.rs`](../../src/live/watch.rs) が監視と定期照合、[`live/ipc.rs`](../../src/live/ipc.rs) が本人用の名前付きパイプを担当する。自動記録の停止中は呼び出したプロセス内で同じ [履歴データベース](../../src/live/ledger.rs) と [書き込み処理](../../src/live/writer.rs) を使う。ファイル操作を含む更新はVaultごとの排他ファイルで直列化する。[同期処理](../../src/live/sync.rs) は別の排他を持ち、受信、配布、[原本への反映](../../src/live/sync/apply.rs) を分ける。保存先固有の処理は [Git](../../src/live/storage/git.rs) と [GCS](../../src/live/storage/gcs.rs) に置く。

以下の表と起動の流れは今後の分割案も含む。[`devtools/`](../../devtools/) には配布と検証用のツールがある。

| `src/` 内の担当 | 引き受ける処理 | 境界 |
| --- | --- | --- |
| `main.rs`・`cli`・`ipc` | 起動、引数と標準入力の解釈、依頼と応答、通常表示とJSON | CLIはDB、保管済みのキー、同期先を直接開かない |
| `lib.rs`・`daemon` | Vaultを開き、各処理を接続。起動時の復旧と停止を管理 | 1台のPCで同じVaultの更新を担うプロセスは一つ |
| `history`・`policy` | 親子関係、代表ID、競合、閲覧と配布の可否 | 入力から判断を返す。OS、DB、通信へは依存しない |
| `query` | `Reader` が `log`、`search`、`show`、`status` の結果を作る | ローカル参照のみ。`--path` はファイルも照合する |
| `writer`・`ledger` | `Writer` が変更の順序を決め、`Ledger` が操作記録と履歴を確定する | 更新用のSQLite接続を持つのは `Writer` だけ |
| `windows`・`crypto` | ファイルの実体と排他、変更通知、名前付きパイプ、キーの保護、暗号化と復号 | Windows APIの呼び出しとハンドルの後始末を閉じ込める |
| `sync`・`sync::gcs`・`sync::git` | `SyncEngine` が配布、受信確認、削除を調整。保存先ごとに更新条件を検証する | 作業ファイルへの反映とDB更新は `Writer` に依頼する |

引数の解析には [`clap`](https://docs.rs/clap/latest/clap/)、JSONには [`serde_json`](https://docs.rs/serde_json/latest/serde_json/) を使う。標準ライブラリで足りないWindows APIは [`windows`](https://github.com/microsoft/windows-rs) 経由で呼ぶ。自前の `unsafe` を必要とする箇所はWindowsとの境界に絞り、呼び出しの前提と解放の責任を明記する。

### 起動と依頼の流れ

1. バックグラウンドプロセスは本人専用のデータフォルダでVault別のロックファイルを共有なしで開き、終了まで保持する。二重起動時にロックファイルを消して奪わない。DBの形式を確認し、既知の完全削除と未完了の操作を先に処理する。保留したファイルへの自動反映と再送を止めてから、監視と同期を再開する。
2. CLIは選んだVaultの[ローカル名前付きパイプ](https://learn.microsoft.com/en-us/windows/win32/api/namedpipeapi/nf-namedpipeapi-createnamedpipew)に接続する。リモート接続を拒否し、[アクセス制御](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)を本人に限定する。接続相手の所有者、対象Vault、通信形式を確認してから本文を渡す。接続不能時に読み取りコマンドが独自に復旧や同期を始めることはない。
3. 読み取りは `Reader` に渡す。監視からの記録、追記、復元、スキャン結果、同期の進捗は、上限を設けた[チャネル](https://doc.rust-lang.org/std/sync/mpsc/fn.sync_channel.html)を通じて専用スレッドの `Writer` に集める。キューが満杯なら監視は再スキャンの必要を記録する。CLIは受理を確認できなければ成功を返さない。
4. スキャンと通信は別の処理で行う。`Writer` はその完了を待ってファイルやDBをロックし続けない。結果が戻ったら、対象ID、親の集合、スキャンした内容、方針と同期範囲の世代を照合する。古い結果で新しい判断を上書きしない。

チャネル内の依頼は停止すると失われる。再試行の根拠はSQLiteの `writes` と送信の記録に置く。CLIとの接続が切れても、書き込み開始後の操作は結果の照合まで続ける。同じリクエストIDと入力で再試行したときに初回の結果を返せるようにする。

## 現在の内容と送信結果を結び付ける

`status r2` は記録済みの `VersionStatus` を返す。`status --path` では、照合した時刻と次の `PathStatus` を返す。`Matched` だけがその時点の内容に対応する `VersionStatus` を持てる。例は送受信の詳細を省いて、[JSONの `ref` と `cloud`](./cli-spec.md#ファイルと記録を照合した結果) が同時に空になる条件を示す。

```rust
#[derive(Clone, Copy, PartialEq, Eq)]
struct VersionId([u8; 16]);

enum Cloud { Pending, Held, Excluded, Unconfirmed, Sent }

struct VersionStatus {
    id: VersionId,
    cloud: Cloud,
}

enum PathStatus {
    Matched(VersionStatus),
    Unrecorded { last_recorded: Option<VersionId> },
    Conflict { current_refs: Vec<VersionId> },
    Unverifiable,
}

impl PathStatus {
    fn current(&self) -> Option<&VersionStatus> {
        match self {
            Self::Matched(version) => Some(version),
            Self::Unrecorded { .. } | Self::Conflict { .. } | Self::Unverifiable => None,
        }
    }
}

let r2 = VersionId([2; 16]);
let saved = PathStatus::Matched(VersionStatus { id: r2, cloud: Cloud::Sent });
assert!(matches!(saved.current(), Some(v) if v.id == r2 && matches!(v.cloud, Cloud::Sent)));

let edited = PathStatus::Unrecorded { last_recorded: Some(r2) };
assert!(edited.current().is_none());
assert!(PathStatus::Conflict { current_refs: vec![r2, VersionId([4; 16])] }.current().is_none());
assert!(PathStatus::Unverifiable.current().is_none());
```

- `FileId`、`VersionId`、`RequestId` は別々の型にする。[製品が発行するID](./data-model.md)と、利用者が渡す `--request-id trip-01` を区別する。DBや通信で未知の状態を受け取ったら、成功や未送信に読み替えず処理を止める。
- 実際には一致したバージョンの `local`、`cloud`、`peers`、`attachments` をまとめて返す。`current()` が `None` なら `ref` とその4項目はすべて `null`。直前の記録、競合相手、保留理由は許可された範囲で別に示す。`sent` と別PCの `received` は独立している。
- [`match` の網羅性検査](https://doc.rust-lang.org/book/ch06-02-match.html#matches-are-exhaustive)が働くよう、状態の分岐では各ケースを列挙する。`Matched` の生成は実体、全バイト、現在の候補を再確認した照合処理に限る。照合不能なら `Unverifiable` とし、保存し直したものを以前の送信実績で補わない。

## 読み取りと表示の境界

1. `Reader` は短い読み取りトランザクションで履歴と表示方針の世代を読む。`History` は[親子関係](./data-model.md#ファイルとバージョンの関係)を親から子の順に構築する。検索用のマップと処理順を分け、`versions.seq` を端末間の時系列には使わない。非表示の子も含めて現在と競合を決めた後、本文を使える範囲を絞る。
2. 許可された本文だけを検索し、直接比較できる親子だけから変更箇所を作る。`log` の日付は質問したPCの現地暦で区切る。初回の対象ID、順序、組の境界、方針の世代をバックグラウンドプロセスに保持し、次ページはランダムなカーソルで参照する。ページ間でDBのトランザクションを開いたままにしない。
3. 応答を渡す直前に、現在のロック、表示方針、隔離、削除を新しい読み取りで確認する。失効時は古い本文を破棄し、再計算するか `invalid_cursor` を返す。初回の読み取り時点で許可されたことを恒久的な権限にしない。
4. 通常表示とJSONは同じ確認済みの結果を使う。`coverage.exclusions` は検索語と無関係な除外理由、`coverage.issues` は失敗や未確認の情報を表す。ローカルで調べられた範囲と[終了コード](./cli-spec.md#終了コード)を一緒に決める。例えば `search` では、方針による除外だけなら終了0、対象の一部を読めなければ終了8になる。

原文、検出した値、キー、確認待ちの案を持つ型に汎用の `Debug` や出力用の `Serialize` を付けない。スキャン前の本文を含む入力、暗号化前の保存形式、CLI応答には別の型を用意する。診断は許可したエラーコードと説明から作る。[認証情報の試験](./secret-access.md#試作で確かめること)には引数の解析失敗、標準エラー、Gitの診断、再スキャン後の古いページも含める。

## 追記と復旧

### 書き込みを引き継ぐ型

`add --to r2` では、まずロック、完全削除、隔離、非表示を確認し、同じPCとVaultのリクエストIDを調べる。**過去の成功を照合してから**新規の追記元を検査する。すでに `r4` を作った依頼が戻ったとき、`r2` が古くなったことを理由に成功を取り消さない。入力の違う再利用は `request_id_reused` とする。

新しい依頼は[書き込みの実行順](./implementation.md#実行順)に従う。以下は既存テキストへの追記を例に、`Writer` 内部で値を引き渡す順番を示す。各行は成功したときだけ次に進む。

| 渡す値 | 必要な確認と操作 | 永続化した `writes.stage` |
| --- | --- | --- |
| `Prepared` | 変更前後をスキャンし、予約IDと、全親、実体、変更前後の内容を含む暗号化した操作記録をDBに確定 | `prepared` |
| `Writing` | 親ディレクトリと対象を開いたまま全条件を再照合し、書き込み開始をDBに確定。以後はこの値がハンドルを所有する | `writing` |
| `Verified` | 同じハンドルで末尾だけに書き、フラッシュ後に先頭から全バイトを照合。ハンドルを引き継ぐ | `writing` |
| `Receipt` | 履歴、親子関係、反映状況、送信待ち、依頼結果を一つのトランザクションで確定。ハンドルを閉じてから応答 | `done` |

`Prepared`、`Writing`、`Verified` は非公開のフィールドを持ち、`Copy` や `Clone` を実装しない。次の段階に進むときは値の所有権を渡す。これで、同じ処理内で使用済みの書き込みを再度実行しようとすると[コンパイルが失敗する](https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html)。次の例はその失敗をテストする。

```compile_fail,E0382
struct Verified(std::fs::File);

fn finish(verified: Verified) {
    let _file = verified.0;
}

fn respond(verified: Verified) {
    finish(verified);
    finish(verified); // 一度渡した確定用の値を再使用できない
}
```

### 再起動時の判断

停止後はメモリ上の型もハンドルも残らない。`Ledger` は記録を検証し、`Writer` がディスクを開き直して[再起動後の判断](./implementation.md#再起動後の判断)を行う。次の例は、既知の完全削除や表示制限を先に処理し、元の依頼と入力が一致した既存ファイルへの追記に限る。`prepared` からの続行には同じ依頼の再試行が必要だ。

```rust
enum Before { Unchanged, Changed, Busy }
enum After { Verified, Uncertain }
enum Entry {
    Prepared(Before), Writing(After), Done, Blocked, Cancelled,
}
#[derive(Debug, PartialEq)]
enum Action { Resume, Cancel, Wait, CommitOnly, Block, ReturnId, Stop }

fn recover(entry: Entry) -> Action {
    match entry {
        Entry::Prepared(Before::Unchanged) => Action::Resume,
        Entry::Prepared(Before::Changed) => Action::Cancel,
        Entry::Prepared(Before::Busy) => Action::Wait,
        Entry::Writing(After::Verified) => Action::CommitOnly,
        Entry::Writing(After::Uncertain) => Action::Block,
        Entry::Done => Action::ReturnId,
        Entry::Blocked | Entry::Cancelled => Action::Stop,
    }
}

use Entry::*;
assert_eq!(recover(Prepared(Before::Unchanged)), Action::Resume);
assert_eq!(recover(Prepared(Before::Changed)), Action::Cancel);
assert_eq!(recover(Prepared(Before::Busy)), Action::Wait);
assert_eq!(recover(Writing(After::Verified)), Action::CommitOnly);
assert_eq!(recover(Writing(After::Uncertain)), Action::Block);
assert_eq!(recover(Done), Action::ReturnId);
assert_eq!(recover(Blocked), Action::Stop);
assert_eq!(recover(Cancelled), Action::Stop);
```

`After::Verified` は同一実体で予定した結果と全バイトが一致し、フラッシュと再照合も済んだ場合だけに作る。予約IDでDBを確定し、追記はしない。`writing` で元の内容が見えても、追記後に本人が戻した可能性がある。途中までの変更、消失、別実体と同様に `Uncertain` とし、変更前、予定結果、確認できた現在の内容を保全して `status` の保留理由に `write_in_doubt` を示す。

## SQLiteとWindowsの境界

- **SQLite**　[`rusqlite`](https://docs.rs/rusqlite/latest/rusqlite/struct.Connection.html) を使い、更新用と読み取り用の接続を分ける。初期化時にローカルの [WAL](https://www.sqlite.org/wal.html) を設定し、[外部キー](https://www.sqlite.org/foreignkeys.html#fk_enable)と [`synchronous=FULL`](https://www.sqlite.org/pragma.html#pragma_synchronous) を接続ごとに設定して読み戻す。`prepared` と `writing` の確定は別々のコミットにする。コミットの成否が不明なら再照合するまで先へ進まない。[製品のテーブル定義](../../src/live/ledger.rs)とマイグレーションは[試作時のスキーマ](./data-model.md#ローカルの保存先)から独立して管理する。
- **ファイル**　親を起点から順に開き、移動を許さないハンドルを保持する。既存ファイルは [`OpenOptionsExt::share_mode(0)`](https://doc.rust-lang.org/std/os/windows/fs/trait.OpenOptionsExt.html#tymethod.share_mode) で読み書き用に開く。作成と切り詰めは指定しない。[再解析ポイント、ハードリンク、パスと実体の検査](./implementation.md#windowsでの排他とパスの確認)を通し、[`sync_all()`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all) の結果を確認する。`Drop` は解放を担い、保存の成功を決めない。新規作成には `create_new(true)` を使う。
- **監視**　[変更通知](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-readdirectorychangesw)は読み直すきっかけにする。起動、休止からの復帰、通知欠落、定期スキャンで補う。列挙の失敗を削除と判定しない。置き換えの由来が不明なら候補を暗号化して保留し、`identity_unknown` の頻度とエディタ側の保存失敗を測る。
- **キーと原文**　[DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) で保護する端末専用キーとVaultキーを分ける。乱数は [`getrandom`](https://docs.rs/getrandom/latest/getrandom/)、暗号化は [RustCryptoの `Aes256Gcm`](https://docs.rs/aes-gcm/latest/aes_gcm/) を使う。[認証する付加データの順序、nonce、キー更新](./sync-protocol.md#原文と一覧の検証)は保存形式に含めて検証する。キーや本文をログに残さない。

## 同期先を切り替える

[`SyncEngine<B>`](./data-model.md#同期のクラス図) が一覧の検証、受信、競合、公開する親の決定、受信確認、完全削除を担当する。`B: Backend` は保存先への操作を受け持つ。Vaultを開くときにGCSかGitを一度選ぶ。`Backend` の[関連型](https://doc.rust-lang.org/book/ch20-02-advanced-traits.html#defining-traits-with-associated-types)で一覧の更新条件と送信準備の結果を組にする。

| 操作 | `GcsBackend` | `GitBackend` |
| --- | --- | --- |
| `read_head` で取得する `View<B::Revision>` | 暗号化した一覧とその `HeadGeneration` | 専用ブランチの一覧と先頭の `CommitId` |
| `stage` で用意する `B::Staged` | 予約した場所と空の世代を記録し、条件付きで本文を保存。読み戻した `BodyGeneration` と場所を返す | 暗号文のblobを作って読み戻し、ツリーに入れるパスと `BlobId` を返す |
| `publish` で確定する条件 | 読み直した一覧の世代が一致する | 取得した先頭を唯一の親にして、同じ先頭を条件に専用ブランチへpushする |
| 削除後に確認すること | 予約を含む全世代、復元用の保持、対象の全PC | 最新ツリーでの配布停止まで。過去のコミットを消去したとは判断しない |

`stage` は中断可能な手順とし、外部に書く前に必要な再開情報を `Writer` 経由で永続化する。[GCSの予約後の再照合](./sync-protocol.md#送信の確定)と[Gitの先頭確認](./github-storage.md#取得から公開まで)を各実装に残す。GCSの空の世代、本文の世代、一覧の世代は別の型にする。GCSの接続には [`google-cloud-storage`](https://docs.rs/google-cloud-storage/latest/google_cloud_storage/) を候補とし、[世代を指定した読み取りと削除](./sync-protocol.md#世代とエラーの扱い)を実機でも試す。Gitは [`std::process::Command`](https://doc.rust-lang.org/std/process/struct.Command.html) で既存のGitコマンドに個別の引数を渡す。

次は一覧を確定する引数に絞った例だ。Gitで読んだ先頭をGCSに渡すと、`GcsBackend` の要求する `HeadGeneration` に一致せずコンパイルが失敗する。

```compile_fail,E0308
struct HeadGeneration(u64);
struct CommitId(String);
struct View<R> { revision: R }

trait Backend { type Revision; }
struct GcsBackend;
impl Backend for GcsBackend { type Revision = HeadGeneration; }

fn publish<B: Backend>(_: &B, _: View<B::Revision>) {}

let git_head = View { revision: CommitId("abc".into()) };
publish(&GcsBackend, git_head);
```

型が一致していても、もう一方のPCが更新すれば期待値は古くなる。保存先で必ず条件付き更新を行う。

- **送信**　本文の送信前と一覧の確定前に、範囲、スキャン結果、削除・整理を確認する。条件不一致なら一覧を再取得する。応答喪失なら `unconfirmed` を維持し、同じIDと原文を照合してから再試行する。確認できたときだけ `Writer` が `sent` を記録する。
- **受信**　再接続時は[削除と整理](./sync-protocol.md#受信と再配布)を先に処理する。後続のIDを `announced` に記録して古い追記を止め、本文を検証、再スキャン、記録して読めたら受信を通知する。作業ファイルへの反映は `Writer` が未記録の編集を照合して決める。
- **完全削除**　登録済みの旧IDは再配布しない。未確認の編集を隔離して読み戻せない限り原本を残す。[すべての確認](./sync-protocol.md#完全削除と復帰したpc)がそろったときだけ完了を返す。Gitでは常に消去未完了となる。

## 設計例のテスト

[開発環境](../development/build-ja.md#rustの開発環境)でリポジトリ直下から `cargo test --locked` を実行すると、[`src/lib.rs`](../../src/lib.rs) がテスト時にこの文書を取り込む。照合と復旧の2例を実行し、使用済みの値や別の保存先の期待値を渡す2例はコンパイルに失敗することを確認する。この文書だけを [`rustdoc`](https://doc.rust-lang.org/rustdoc/command-line-arguments.html#--test-run-code-examples-as-tests) で検証する場合は次のコマンドを使う。

```powershell
rustdoc --edition=2024 --test docs/design/rust-design.md
```

設計例に加え、Cargoでは[履歴の組み合わせ](../../tests/history_contract.rs)と[CLIの起動試験](../../tests/cli_read.rs)、[ファイルの原文までたどる試験](../../tests/live/read.rs)、[実ファイルの自動記録・追記・同期試験](../../tests/live.rs)も実行する。[試作の検証記録](../development/current-iteration.md#進行記録)も参照。以下は[実装の順序](./implementation.md#実装の分割)に沿った確認項目だ。

| 段階 | Rust の実装で確認すること | 参照する検証 |
| --- | --- | --- |
| 1　履歴と読み取り | 1,026件を20件ずつたどり、遅着を混ぜず52ページ目の `r2` を通常表示とJSONの両方から開く。非表示への変更で古いカーソルが失効する | [履歴と検索](../../tests/live/read.rs)・[表示例](./cli-spec.md#jsonと終了コード) |
| 2　ローカル保存 | 別プロセスの保存と置換、[6か所での強制終了](../development/verification.md#保存と停止)、同じ依頼の再送、容量不足、接続ごとの外部キー、二重起動を試す | [ローカル試験](../../tests/live/local.rs)・[監視](../../devtools/windows_checks.ps1) |
| 3　同期 | メモリ、GCSエミュレーター、ローカルのベアリポジトリで、競合・応答喪失・削除との競合を試す。別の2台で `r2` を読み、`r4` を返す | [競合解決](../../tests/live/resolve.rs)・[GCS](../../devtools/src/gcs/mod.rs)・[Git](../../tests/live/git.rs) |
| 4　復元と日常利用 | 空のPCへの復元、隔離の救出、検出値の非表示、エクスポートと消去確認を実機で試す | [バックアップ](../../tests/live/recovery.rs)・[受け入れ条件](./cli-spec.md#受け入れ条件) |

最初の実装は `history` と `policy` のテストから始める。時刻、ID生成、スキャナー、ファイル操作、同期先を試験時に差し替え、架空のデータで再現する。Pythonの検証結果と製品仕様の範囲が違う場合は、[CLI仕様](./cli-spec.md)と[製品で追加する記録](./data-model.md#製品で追加する記録)を優先する。
