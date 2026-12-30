# 上書き前のメモをCLIで探す

2026年12月29日（火）の朝、ノートPCで仕事を再開する。昨日、自宅で書いたメモを夕方に別の仕事で上書きした。ファイル名も検索語も思い出せないところから始める。

ここで読むのはすべて架空の記録。実際の作業フォルダやクラウドからは読み取らない。コマンドを実行しても、メモの変更、送信、受信は発生しない。

`--demo` と `--demo=<名前>` はそれぞれ別の例を選ぶ。同じ短いIDでも例によって指す記録が違うため、一覧から原文や状態を確かめるときは、同じ例を指定する。

## ビルドする

[Rustの開発環境](../README.md#rustの開発環境)でリポジトリ直下からビルドする。以降の例はWindowsのPowerShellで実行する。

```powershell
rtk proxy cargo build --locked
```

このPCで `cargo` が見つからないセッションでは、`rtk proxy "$HOME\.cargo\bin\cargo.exe" build --locked` でもビルドできる。RTKを使わない環境では例から `rtk proxy` を省く。

## 仕事の名前が出てこないとき

```powershell
rtk proxy .\target\debug\kakikake.exe --demo log yesterday
```

17時台は26件あるのに候補は `v25` 一つ。1時間に同じファイルを何度書き換えても、概要では最後の版を代表として表示する。18時台には別件の変更が1,000件ある。すべてを20件ずつ見ていくと、古いメモは52ページ目だ。

ここで17時台の候補 `v25` を使い、その直前に絞る。

```powershell
rtk proxy .\target\debug\kakikake.exe --demo log yesterday --before v25 --limit 25
```

先頭は17時10分の `r2`。続く `v1` では同じ「作業中.md」にレビューの下書きが入っている。次の2つのコマンドで、現在のファイルを変更せずに当時の2行目と、その直後の変更を確かめられる。

```powershell
rtk proxy .\target\debug\kakikake.exe --demo show r2 --lines 2-2
rtk proxy .\target\debug\kakikake.exe --demo show r2 --compare v1
```

> スマホで値段が見えない。商品名を短くしてみよう

記録にあるのは提案。実際に試したか、この後も価格が見えなかったかはこの一行からは分からない。

## JSONで出典を追う

PowerShellで最初のページから3ページ目までたどる。日付や絞り込み、件数の条件を変えずに、直前のページの `next_cursor` を渡す。毎回 `--cursor` は一つだけ。3ページ目を開くときは、2ページ目で受け取った値に置き換える。

```powershell
$page = rtk proxy .\target\debug\kakikake.exe --demo log yesterday --json | ConvertFrom-Json
$page.overview
$page = rtk proxy .\target\debug\kakikake.exe --demo log yesterday --cursor $page.next_cursor --json | ConvertFrom-Json
$page.items
rtk proxy .\target\debug\kakikake.exe --demo log yesterday --cursor $page.next_cursor --json
rtk proxy .\target\debug\kakikake.exe --demo show r2 --lines 2-2 --json
```

詳細は新しい側から20件ずつ取り出し、各ページの中で古い順に並べる。最初のページは `x981` から `x1000`、2ページ目は `x961` から `x980`、3ページ目は `x941` から `x960` になる。最初に表示した時間帯ごとの概要は一日全体を集計している。

JSONの `items` にある `ref`、`path`、`device`、`recorded_at` と原文を確かめる。`saved_at` が `null` なら保存操作の時刻は不明で、一覧の基準は元のPCでの記録時刻。`received_at` はこのPCへの到着時刻を示す。

デモ用の継続値は実行のたびに同じデータを使うことが前提。データや条件が変わったときは最初から検索する。ライブラリの読み取りセッションでは初回の対象をメモリに保持し、閲覧できる範囲が変わったら古いカーソルを無効にする。

## 手がかりがこのPCにないとき

今日の記録がない場合と、昨日の記録の一部だけがない場合を比べる。

```powershell
rtk proxy .\target\debug\kakikake.exe --demo log today
rtk proxy .\target\debug\kakikake.exe --demo log --last-active-day --limit 1
```

最初のコマンドは12月29日の0件をそのまま表示する。変更があった直近の日を明示的に選ぶと、12月28日の1,026件から最後の1件を読める。

```powershell
rtk proxy .\target\debug\kakikake.exe --demo=missing log yesterday --before v25 --limit 25
rtk proxy .\target\debug\kakikake.exe --demo=missing show r2 --json
$LASTEXITCODE
```

昨日の一部だけがない例では、17時台を調べてもレビューから始まる。`show` は終了3の `ref_not_found`。元のPCで記録しなかったのか、記録したものがまだ届いていないのかは、このPCで確認できた内容からは決められない。

## 言葉を思い出したとき

「商品名」という言葉だけを覚えているとする。現在の内容では見つからない。履歴まで調べると、値段についてのメモを残した `r2` が見つかる。

```powershell
rtk proxy .\target\debug\kakikake.exe --demo search 商品名
rtk proxy .\target\debug\kakikake.exe --demo search 商品名 --history --json
rtk proxy .\target\debug\kakikake.exe --demo show r2 --lines 2-2
```

複数の語を別々の引数で渡すと、同じ版にすべての語があるものを探す。1つの引数に改行を含めて渡すと、貼り付けた文字列を改行ごと照合する。この場合は LF と CRLF の違いも区別する。

### 同じ一行が20版に残っているとき

```powershell
rtk proxy .\target\debug\kakikake.exe --demo=history search 商品名 値段 --history
rtk proxy .\target\debug\kakikake.exe --demo=history search 納品 --deleted
rtk proxy .\target\debug\kakikake.exe --demo=history search 納品 --history --deleted
```

最初の検索では連続する `h1` から `h20` が1件にまとまり、3か月前の別件 `r0` も見える。`r0` の記述は次の版 `r1` で消えているため、`--history` を外すと `h20` だけが残る。

まとまった結果の行番号と抜粋は最後の版のもの。同じ記述が残っていても、別の行には変化があり得る。必要な範囲を `--demo=history log --file h20` と `--demo=history show h1 h20` で読み返せる。

「納品」の例では、`--deleted` で通常削除直前の `d2`、`--history` も付けると `d1` まで検索できる。

### 二つのPCで別々に書き換えたとき

```powershell
rtk proxy .\target\debug\kakikake.exe --demo=conflict search 朝
rtk proxy .\target\debug\kakikake.exe --demo=conflict show c0 --compare current
```

同じ記録から別々に書き進めた `c1` と `c2` がある。時刻は同じで、一方には「南風」、もう一方には「北風」とある。どちらが正しいかは未確定。比較では元の版 `c0` からの差分を両方開ける。

### 0件の意味を確かめる

次の例で使う語は、どの記録にもない。検出結果・読み取り失敗・通信状態も架空の入力で再現する。

```powershell
rtk proxy .\target\debug\kakikake.exe --demo=withheld search 雪の停留所 --history --json
rtk proxy .\target\debug\kakikake.exe --demo=partial search 雪の停留所 --history --json
rtk proxy .\target\debug\kakikake.exe --demo=unverified search 雪の停留所 --history --json
```

| 条件 | JSONで見る箇所 | 終了 | 分かること |
| --- | --- | ---: | --- |
| 非表示の記録を除外 | `coverage.exclusions` に `content_withheld` | 0 | 閲覧できる範囲で一致なし |
| 上記に加え、別の版を読み取れない | `coverage.issues` に `unreadable` | 8 | 検索対象の一部は確認できていない |
| 同期だけ再確認できない | `coverage.issues` に `sync_unverified` | 0 | このPCでの検索は完了。ほかのPCの最新の状態は不明 |

保留の例では訂正後の版を `--demo=withheld show s2` で開ける。保留版との比較はどちら向きも終了4。複数を指定する `--demo=withheld show s1 s2` では読めた `s2` だけを返し、部分成功の終了8になる。

## いまの内容はどこまで届いたか

ここからは「パン屋/調査メモ.md」を使う別の例。同じ朝の、保存直後と自動記録後を比べる。照合結果はすべて架空の入力で、パスはデモの中の場所だけを指す。

```powershell
rtk proxy .\target\debug\kakikake.exe --demo=unrecorded status r2
rtk proxy .\target\debug\kakikake.exe --demo=unrecorded status --path "パン屋/調査メモ.md" --json
rtk proxy .\target\debug\kakikake.exe --demo=recorded status --path "パン屋/調査メモ.md" --json
```

1. `status r2` の「送信済み」は、履歴にある `r2` 自身の記録。
2. 保存直後は `working_copy.state` が `unrecorded`。直前の記録が `r2` でも、現在の `ref`、`local`、`cloud`、`peers`、`attachments` はすべて `null`。
3. 記録後は `matched` で `r4` に一致し、`cloud.state` は `sent`。自宅PCは設定確認時点で対象外、受信は未確認。送信の確認だけでは自宅PCで読めるとは言えない。

### 画像も届いたか

```powershell
rtk proxy .\target\debug\kakikake.exe --demo=recorded status --path "パン屋/資料.png"
rtk proxy .\target\debug\kakikake.exe --demo=recorded status --path "図版/案内.md" --json
```

「パン屋/資料.png」は名前の判定待ちで送信保留。メモとの関連付けがないため、個別に調べる。一方、「図版/案内.md」では関連が確認できている。本体の送信は確認できても、`attachments` にある「見本.png」は送信待ち。

「作業室」のPCは、案内を9時3分に受信済み。その後、9時8分に確認した設定では対象外になっている。対象外にした後も、以前に届いた記録が残る場合がある。

### 「ない」と「調べられない」を区別する

```powershell
rtk proxy .\target\debug\kakikake.exe --demo=partial status --json
rtk proxy .\target\debug\kakikake.exe --demo=unrecorded status --path "パン屋/消失.md"
rtk proxy .\target\debug\kakikake.exe --demo=unrecorded status --path "パン屋/保存中.md" --json
rtk proxy .\target\debug\kakikake.exe --demo status --path "別件/1.png" --json
```

- 引数なしの `status` では記録済みの状態を一覧にする。全ファイルを照合し直す操作は行わない。`partial` の例では、このPCの空き容量は0バイト、クラウドの空き容量は不明（`null`）。
- 管理していた「消失.md」は削除を確認したが記録前。`unrecorded` の理由は `deleted` で、終了0。
- 「保存中.md」は再保存中。「別件/1.png」は原本が未取得。どちらも `unverifiable` で終了1になり、削除を確認したとは言えない。

### 同期が止まったとき

```powershell
rtk proxy .\target\debug\kakikake.exe --demo=unverified status
rtk proxy .\target\debug\kakikake.exe --demo=recorded status --json
rtk proxy .\target\debug\kakikake.exe --demo=quota status --json
```

| 例 | 最後の同期成功 | クラウドの最終照合 | 確認できた停止 |
| --- | --- | --- | --- |
| `unverified` | 08:30 | 08:31 | 08:45に認証切れ。再認証してから照合する |
| `recorded` | 08:31 | 09:12 | 停止の情報なし。ただし送信待ちの画像はある |
| `quota` | 08:31 | 09:12 | 09:13にクラウド容量不足。空き容量を確保してから再試行する |

JSONでは順に `last_sync_success`、`coverage.last_cloud_check`、`sync_stop` を見る。`recorded` と `quota` は同じ記録を使う。どちらも `r4` の送信は確認でき、`a2` は送信待ち。停止時刻が新しくても過去の送信確認は消えない。案内にある再認証や再送をデモが実行することはない。

### 続きのページと範囲の変更

```powershell
$page = rtk proxy .\target\debug\kakikake.exe --demo=recorded log today --limit 1 --json | ConvertFrom-Json
rtk proxy .\target\debug\kakikake.exe --demo=recorded log today --limit 1 --cursor $page.next_cursor
rtk proxy .\target\debug\kakikake.exe --demo=recorded log today --limit 1 --before r4
```

2番目と3番目には同じ画像 `a2` が出る。2番目は最初の一覧の続きで、当日分にある「判定待ち」の注意も残る。3番目は `r4` より前だけを対象にした新しい一覧で、判定待ちの記録は調べる範囲に入っていない。

[次の準備に必要な実機試験](./verification.md#実装の完了条件)と[開発中の検証結果](./current-iteration.md#進行記録)を分けて記録している。
