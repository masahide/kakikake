# 実装前の技術検証

2026年12月30日に Windows で実行した [Python の試作](https://github.com/masahide/kakikake/tree/997d43c6a361a7d0a31907313afb0825baab6982/probes)の検証記録です。履歴、ローカル保存、同期、復元の94件が成功しました。試作のコードと専用テストは Git の履歴に残しています。

現在の Rust 実装は[ビルドとテスト](./build-ja.md)、[履歴の読み取り](../../tests/live/read.rs)、[保存と同期の検証](./live-validation.md)を参照してください。

## 実行した範囲

1台のWindows PCに独立した作業フォルダ、SQLite DB、ローカル暗号化キーを二組作った。架空の原文、ランダムなテスト用キー、メモリ上の保存先、[fake-gcs-server v1.56.1](https://github.com/fsouza/fake-gcs-server/releases/tag/v1.56.1)、一時フォルダのGitリポジトリを使った。自動テストのHTTPは `127.0.0.1` のみ。実ユーザーのVaultは使わず、実際のクラウドへの書き込みも行っていない。

失敗とスキップはともに0件。同じ操作を保存先を替えて試した場合も、それぞれ1件に数えた。Windowsの通知とオブジェクトストレージのリクエスト数の測定は別に行った。

| テスト | 件数 | 確認したこと |
| --- | ---: | --- |
| [バージョン履歴と検索](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_model.py) | 10 | 同内容の3分岐を6通りの順で受信、非表示、通常削除、履歴検索、日付、ページ、整理候補の境界 |
| [WindowsとSQLite](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_local.py) | 26 | 別プロセスの書き込み、強制終了、再試行、照合、確認後の更新、容量不足、復元と取り消し、隔離 |
| [メモリ上の同期](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_sync.py) | 20 | 2台分の往復、同時編集、未公開の変更、削除との競合、応答喪失、破損時の停止 |
| [HTTPエミュレーター](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_emulator.py) | 17 | 同じ同期手順のうち16件と、オブジェクトの世代を直接指定する試験 |
| [バックアップ](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_archive.py) | 3 | キーの相違、破損、非表示の除外、別フォルダへの復元、上書き拒否 |
| [Gitリポジトリ](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_git_storage.py) | 18 | 専用ブランチの作成、暗号化した往復、同時編集、送信拒否、削除、履歴整理、容量、1,026件の一括送信 |

### 設計図とテストの対応

| 図 | 確認した条件 | 該当するテストの例 |
| --- | --- | --- |
| [同じ結果を持つ2台](../design/implementation.md#現在のバージョンを決める) | 両方のIDを次の親に残す | [test_equal_edits_stay_in_history](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_git_storage.py) |
| [非表示の親](../design/data-model.md#非表示の親を含む履歴) | 認証情報を含む途中のバージョンを送らずに後続を配布できる | [test_private_intermediate_does_not_cross](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_sync.py) |
| [書き込みの状態遷移](../design/implementation.md#書き込みの状態遷移) | 強制終了した場所によって確定と保留を分ける | [test_retry_after_crash と test_incomplete_write_fails_closed](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_local.py) |
| [スキャンと表示](../design/implementation.md#原文を表示できる条件) | 再判定で非表示になったら古いカーソルを拒否する | [test_revoke_after_first_page](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_model.py) |
| [GCSへの送信](../design/sync-protocol.md#送信の確定) | 本文の保存後に削除が先に確定したら再配布を止める | [test_purge_wins_between_upload_and_commit](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_sync.py) |
| [Gitでの同時送信](../design/github-storage.md#2台が同じ時点から送信した場合) | 先頭が変わった場合に両方の編集を残す | [test_stale_push_preserves_both_edits](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_git_storage.py) |
| [完全削除と隔離](../design/sync-protocol.md#完全削除と復帰したpc) | 未記録の編集を退避できなければ原本を残す | [test_quarantine_failure_keeps_original](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_local.py) |

### メモが一往復するまで

1. 自宅役のAが `調査.md` に「商品名を短くしてみよう」と保存する。Aは原文を記録して暗号化し、確定済みの一覧に加える。
2. 外出先役のBが原文を受信して新規ファイルを作り、「商品名」で検索する。Bが受信の通知を一覧に書き込んだ後、Aからも受信済みと確認できた。
3. Bが「280円が見えた」と追記する。Aは新しい接続で読み戻し、元の内容が変わっていないことを確認して適用する。両PCで現在のID、ファイルの全バイト、変更前の一行が一致した。
4. Bがまだ記録していない編集を残す。Aが完全削除を登録する。Bの旧IDでの再送を拒否し、Bの編集を暗号化して隔離した。元の編集は残り、通常の履歴からは読めず、消去完了とは表示できない。

ここで試したのは保存・復号・検索・反映をつないだ経路。実際に別の日に人が作業を再開した結果や、全CLIコマンドを通した試験とは区別する。

### Rustの設計例で確認した範囲

WindowsでRust 1.101.0（`x86_64-pc-windows-msvc`）を使い、[設計書のテスト](../design/rust-design.md#設計例のテスト)を4件実行した。照合結果と再起動時の判断の2件が通った。確定用の値を再使用する例は `E0382`、Gitの先頭をGCSの更新条件に使う例は `E0308` で意図どおりコンパイルに失敗した。どちらも誤った操作を直すとコンパイルできた。

別に一時ファイルを使い、Rustで既存のメモを [`share_mode(0)`](../design/rust-design.md#sqliteとwindowsの境界) で開いた。別プロセスからの直接保存と置き換えは拒否され、閉じると両方とも成功した。保持したハンドルで追記、`sync_all`、全バイトの読み戻しができ、既存のパスへの `create_new` は失敗した。この確認には親ディレクトリの固定、SQLiteとの連携、実際のエディタ、電源断は含まない。

## 失敗から決めたこと

### 保存と停止

| 実験 | 観測結果 | 設計への反映 |
| --- | --- | --- |
| 最終照合後に別の保存を挟んでファイルを置換 | 先の編集が作業ファイルから消え、バックアップにだけ残った | 照合後に開き直して置換する手順を使わない |
| [排他ハンドル](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/windows_io.py)を保持し、別プロセスが直接保存と置換を実行 | 両方とも拒否。ハンドルを閉じると同じ操作が成功 | 同じハンドルで照合・書き込み・読み戻し。エディタ側の保存失敗に注意 |
| サイズと更新時刻をそろえて本文だけ変更 | `unrecorded`。追記を拒否 | 変更前のバイト列と実体を照合 |
| 同じ内容の別ファイルに置換、複数の置換を連続実行 | 同一性を保留し、古い確認を拒否。手動解決時に同内容の再記録を省き、異なる候補を順に保全 | 確認が必要な候補は通常の送信待ちから分離 |
| DBのページ数に上限を設けて書き込み | SQLiteが `SQLITE_FULL` を返し、原文は変わらなかった | 操作記録を永続化できるまでファイル変更禁止 |
| 隔離の保存中にI/Oエラーを挿入 | 原本は残り、読み取りと再配布を停止。再試行できた | 退避の検証と本人の判断を消去の前提とする |

[書き込みの状態遷移](../design/implementation.md#書き込みの状態遷移)に沿って、[操作記録](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/ledger.sql)と[復旧処理](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/local_store.py)を確認した。別プロセスを `os._exit` で強制終了し、終了処理を通さずにDBを開き直した。各回で整合性と外部キーを確認した。

| 強制終了の位置 | 再開時の状態 | 再試行の結果 |
| --- | --- | --- |
| 予定をDBに保存した直後 | `prepared` | 元の状態を再照合し、予約したIDで一度だけ追記 |
| 書き込み開始の記録直後 | `writing` | 原文が元のままでも再追記せず `blocked` にする |
| 追記を途中まで書いた時点 | `writing` | 変更前、予定結果、現在の内容を残して `blocked` にする |
| 書き込みとフラッシュの完了後 | `writing` | 一致した内容を再度書かずDBだけ確定 |
| DBでバージョンを作成し、成功を確定する前 | `writing` | 途中のDB更新が取り消され、予定IDで再確定 |
| DBの成功確定後、応答前 | `done` | 元のIDを返す。後から保存された別の編集も残す |

プロセス終了と電源断は別の試験になる。書き込み中に止まれば作業ファイルが一部だけ更新される場合がある。自動的に正解を決めず、復旧用の原文と案を残す。

### 監視だけでは見分けられない保存

[Windowsの試験](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/windows_checks.ps1)を5回繰り返した。一時ファイルで置き換える操作と、元を削除してから同名に移す操作で、毎回次の同じ通知列になった。

```text
Created draft.tmp
Changed draft.tmp
Deleted memo.md
Renamed draft.tmp -> memo.md
```

また、短い間隔で2回保存してから読むと、変更通知は複数返っても読めた原文は最後の内容だけだった。[FileSystemWatcherの注意事項](https://learn.microsoft.com/en-us/dotnet/api/system.io.filesystemwatcher)も踏まえ、通知の件数をバージョン数に使わない。試験の通知列は環境で変わり得る。履歴の連続性は[別に確認する](../design/implementation.md#置き換えを確認する)。

### 同じパスへの置換保存

[Issue #2](https://github.com/masahide/kakikake/issues/2) の[自動記録のテスト](../../tests/live/watch/replacement.rs)は、端末ごとに分けた一時 Vault とローカルの bare Git を使う。Git と Vim を PATH から起動できる環境で、次のコマンドを実行する。通常の `cargo test` では外部の Vim を使う試験だけを省く。

```sh
cargo test --locked --test live replacement -- --include-ignored
```

Windows、WSL の Ubuntu、Apple Silicon の Mac（macOS 27.2、標準の Vim 9.1）で、Vim と一時ファイルによる置換をそれぞれ試した。置換を再現するため、試験用 Vim だけに `backupcopy=no` などを指定した。各環境で2つの Vault の自動記録を開始し、次の点を確認した。

- デフォルトのまま同じ内容で置き換えてもバージョンが増えず、追記2回と全文変更が手動の同期なしで相手に届く。各バージョンの親は直前の1件だけで、1つのファイルIDから全履歴をたどれる。
- `replacement hold --path note.md` を確定してから置き換えると、`identity_unknown` になり、通信に成功してもその変更は届かない。
- [設定と履歴の試験](../../tests/live/replacement.rs)では、フォルダの指定は直下だけに適用され、`replacement auto` の確認中に保存した置換も保留された。画像を置き換えた場合もデフォルトで同じ履歴を引き継いだ。

Linux の[ファイル番号の再利用試験](../../tests/live/replacement.rs)では置換直後に別名ファイルを作成する。WSL で元の inode 番号が再利用された回は、どちらの変更も送信されず、相手には初稿だけが残った。番号が再利用されない場合は独立した2文書として照合する。

### 暗号化と送受信

[暗号化](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/model.py)にはライブラリのAES-GCMを使った。誤ったキー、保存場所の相違、破損、同じIDでの原文の差し替えを拒否できた。WindowsのDPAPIでランダムなキーを保護し、このPCの同じユーザーで取り出せた。端末の紛失、別アカウント、キーの更新は未検証だ。

[同期処理](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/sync.py)と[保存先への接続](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/objects.py)をメモリ上の保存先とHTTPエミュレーターで試した。

| 試した条件 | 観測結果 |
| --- | --- |
| 同じ世代に対する同時書き込みを保存先ごとに20回 | 毎回一方だけが確定した。異なる編集は両方を残し、同じ内容なら両方のバージョンを次の編集の親にした |
| 送信前、送信後、公開後に例外を発生させ、ローカルDBを閉じて新しい接続で再開 | 同じ保存場所が一つだけ残った。再開前に完全削除を登録した場合は復活しなかった。送信対象から外した場合は予約を回収し、公開済みのものは消さなかった |
| エミュレーターで古い削除要求を実行 | `ifGenerationMatch` だけでは古い要求が通った。`generation` と `ifGenerationMatch` の両方で同じ世代を指定すると新しい本文を残せた。実際の保存先でもこの条件を確認する |

受信確認と消去確認はテストから呼び出した。未解決の隔離、未接続のPC、消去を確認できない旧世代のいずれかが残ると完了にならなかった。実際のクラウドで保持期間を経て消去した証明には使えない。

### GitHub用のGit接続

[Git接続の試験](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/git_storage.py)にはGit for Windowsの実コマンドを使った。書き込み先は一時フォルダのベアリポジトリ。GitHubの[公開サンプル](https://github.com/octocat/Hello-World)で自動テストとは別にHTTPS経由で `ls-remote` と `fetch --depth=1` を実行し、先頭コミットIDの一致を確認した。GitHubへはpushしていない。

| 試した操作 | 一時リポジトリでの結果 |
| --- | --- |
| 日本語のメモを往復 | Aで保存した内容をBで開き、追記してAに戻せた。作業フォルダに `.git` は作られず、リモートの既存の `main` も変わらなかった |
| 2台で同時に送信 | 古い先頭に基づく送信を拒否した。再取得後に両方の編集が残った。同じ内容に更新した場合は2件をともに次の変更の親にした |
| 応答を失って再送 | 新しいコミットは増えなかった |
| 専用ブランチの削除と巻き戻し | 削除後に自動で作り直さなかった。再起動後も以前の状態への巻き戻しを検知した |
| 送信直前の変更 | 同期対象から外した原文、認証情報を検出したバージョン、誤ったキーを拒否した |
| 完全削除と整理 | 最新ツリーから暗号文を除いた後も古いコミットから取得できた。完全削除後に新規参加したPCの浅い取得には含まれなかった |

実機では非公開リポジトリでのHTTPS・SSH認証、認証切れ、ブランチ保護、実際のサイズと頻度の制限、別PCのオフライン編集を確認する。ほかの試験に合格しても、[Git履歴から消去できたとは確認できない](../design/github-storage.md#削除と容量)。

### 読み取りと処理量

同じメモを使い回した[1,026件の例](./resumption-experiments.md#同じメモを使い回した日)で `r2` は20件ずつの52ページ目にあった。1ページ目の後で別の記録が届いても、当初の1,026件を過不足なく取得できた。非表示に変更すると古いカーソルを拒否した。

検出の試験には架空の固定文字列を使った。検索語が非表示部分だけにある場合と、どこにもない場合で結果が一致した。表示対象の読み取り失敗が加わると両方とも終了8になった。実際の検出精度、CLIの全出力、診断ログは別に検証する。

同じ1,026件の配置で小さいテスト用の原文をまとめて送った。次は成功時の回数とサイズで、途中停止からの再開は単独のバージョンで試した。

| 測定項目 | 結果 |
| --- | --- |
| [Gitへの一括送信](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/test_git_storage.py) | 1回の `fast-import` と1回のpushで公開。1,001ファイルの原文と履歴の参照が残り、受信側で `r2` と `v25` を確認できた |
| Gitでの受信確認 | メモの26件分を1回のpushで返した。同じ確認を繰り返しても追加のpushはなかった |
| [メモリ上のオブジェクトストレージへの一括送信](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/probes/scale.py) | 初期化を除いて保存は計2,053回。場所の確保が1,026回、本文の保存が1,026回、一覧の更新が1回 |
| 読み取りと一覧のサイズ | 読み取りは1,028回。公開前の本文の読み戻しは各原文につき1回。暗号化した一覧は144,162バイト |

実際の画像サイズ、大きな実ファイルの転送時間、ネットワーク、料金、書き込み頻度の制限は測っていない。

## 再実行する

[削除前のソース](https://github.com/masahide/kakikake/tree/997d43c6a361a7d0a31907313afb0825baab6982)で[当時の環境と実行手順](https://github.com/masahide/kakikake/blob/997d43c6a361a7d0a31907313afb0825baab6982/docs/development/verification.md#再実行する)を使います。

## 実装の完了条件

[CLIの受け入れ条件](../design/cli-spec.md#受け入れ条件)と照合すると、次の試験が残る。これらを製品実装時の完了条件として扱う。

| 範囲 | 今回通った部分 | 製品で通す試験 |
| --- | --- | --- |
| 中断と再開、結果不明 | 原文の往復、消えた一行の所在、履歴のまとめ方 | 通常表示とJSONで同じIDを開く。画像・日誌の欠落、未着、何も残らない日を含めて本人が再開できるか測る |
| 日付と保存直後 | 時刻の境界、同じサイズ・更新時刻の別内容、通知の重複 | 自動記録で連続保存、休止、再開、時差の変更、監視の欠落を通す。よく使うエディタごとに保留頻度と保存失敗を記録 |
| 追記と受信 | 確認後の変更、応答喪失、同時書き込み、部分書き込み、通常の復元と取り消し | 実際のアプリとの競合、書き込み中のOS停止と再起動、容量不足からの再開、保留時の手動救出を空の試験環境で確認 |
| 同期と競合 | 送信確認、受信確認、同内容の合流、異なる編集の保持、同時公開 | 物理的に別の2台とテスト用の保存先で両方向に往復。対象外、認証切れ、通信再開、容量不足、添付未取得、片方を残す操作、通常削除保留も確認 |
| 認証情報 | 非表示、差分の遮断、再スキャン時のカーソル失効、暗号文の検証 | [検出試験](../design/secret-access.md#試作で確かめること)を実スキャナー、標準出力、標準エラー、ログ、全キャッシュ、再送で通す |
| 完全削除と整理 | 削除の前後での再配布拒否、隔離失敗時の原本保護、日数の境界 | オフラインPCと古いバックアップ、未確定の保存場所、旧世代、復元用保持期間、全端末の消去を確認。整理後の原文も復元する |
| 故障、バックアップ、エクスポート | キー違い、破損、別フォルダへのテキストと画像用バイト列の復元 | 新しいPCでキーファイルから復元し、階層、添付、欠落一覧、未送信分、キーの更新と紛失、Vaultなしで読めるエクスポートを確認 |

実際の端末や保存先がない段階では、試作に架空のデータを使う。データを失った、非表示の内容が出た、未確認を完了と示した、古いIDを再配布した場合はその経路の自動処理を止め、再現テストを追加してから再開する。
