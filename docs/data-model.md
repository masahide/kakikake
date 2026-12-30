# クラスとデータ構成

[全体設計](./design.md) ／ [ローカルの処理](./implementation.md) ／ [同期と完全削除](./sync-protocol.md)

`パン屋/調査メモ.md` に火曜の結果を追記しても、月曜の案は `show r2` で開ける。これを可能にするため、ファイル、バージョン、書き込みの依頼に別々のIDを付ける。

| 値 | 何を指すか | 火曜に追記したとき |
| --- | --- | --- |
| ファイルID `fid` | 名前が変わっても続く一つのファイル | `f1` のまま |
| バージョンID `ref` | 記録した時点の原文と出典 | `r2` を残し、`r2` を親とする `r4` を追加 |
| リクエストID `request` | 同じPC、同じVaultでの一つの依頼 | `trip-01` の応答を失っても同じ入力には `r4` を返す |
| `versions.seq` | そのPCのSQLiteへの登録順 | 親を子より先に登録する。PC間で値が違ってもよい |
| `head.seq` | 同期先の一覧の通番 | 受信確認だけの更新でも増える |
| `View.generation` | 読み取った一覧を更新できるか判定する値 | GCSでは一覧の世代、Gitではブランチの先頭コミットID |

例の短いIDは説明用。製品が発行するIDは種類ごとに独立した128ビット以上のランダム値とする。IDが同じでも送信元、ファイル、操作、時刻、原文、公開済みの親子関係のいずれかが違えば、再送として受け付けずに止める。

## 履歴と読み取りのクラス図

図の名前は[検証コード](../probes/)に合わせた。主な属性とメソッドだけを載せ、引数の一部と既定値は省略した。製品でもこの分担を使う。実装言語は検証で使ったPythonに限定しない。

```mermaid
classDiagram
    direction TB
    class Store {
        +capture(fid, ref, name)
        +graph() Graph
        +status(fid)
        +write(request, base, payload)
        +isolate(fid)
    }
    class Reader {
        +page(start, end, size, cursor)
        +search(words)
        +show(ref, compare)
    }
    class Graph {
        +heads(fid)
        +current(fid)
        +base(ref)
        +publish(ref, shareable)
    }
    class Version {
        +ref
        +fid
        +parents
        +body
        +policy
        +gap
    }
    class Box {
        +seal(context, value)
        +open(context, data)
    }
    Store ..> Graph : 組み立てる
    Reader --> Graph : 参照する
    Store --> Box : 暗号化と復号
    Graph "1" o-- "0..*" Version : 保持する
```

[`Store`](../probes/local_store.py) は作業ファイルとSQLiteを照合し、記録を更新する。`graph()` は暗号化した記録を読み、親から子の順に [`Graph`](../probes/model.py) を組み立てる。`Box` はデータの用途と対象を確かめて復号する。

たとえば `add --to r2` を受けたとき、`Graph.base` は `r2` に続く変更や競合がないかを調べ、追記後のバージョンが引き継ぐ親を返す。ディスク上の内容も一致するかは `Store` が調べる。`Reader` は同じ履歴を使って検索や原文の表示を行う。読み取りだけで同期や書き込みを始めない。

## 同期のクラス図

[`CatalogPeer`](../probes/sync.py) は受信、受信確認、完全削除の登録を共通に扱う。三角の矢印は共通の親クラスを指す。`Peer` と [`GitPeer`](../probes/git_storage.py) が保存先ごとに一覧の読み方と更新方法を実装する。

```mermaid
classDiagram
    direction TB
    class CatalogPeer {
        +receive(fid) Graph
        +acknowledge(local)
        +purge(fid, confirmed)
        +confirm_erased(fid)
    }
    class Peer {
        +read() View
        +reserve(v) Ticket
        +upload(t)
        +commit(t, generation)
        +send_durable(local, ref)
        +complete(fid)
    }
    class GitPeer {
        +read() View
        +publish_batch(view, versions)
        +send_durable(local, ref)
        +complete(fid)
    }
    class Objects {
        +read(name)
        +put(name, data, expected)
        +delete(name, expected)
        +list(prefix)
    }
    class GitBranch {
        +fetch()
        +snapshot(commit)
        +commit(head, blobs, parent)
        +publish(value, expected)
    }
    CatalogPeer <|-- Peer
    CatalogPeer <|-- GitPeer
    Peer --> Objects : 世代を指定
    GitPeer --> GitBranch : Gitコマンド
```

`read()` は一覧の内容とその時点の世代またはコミットIDを `View` として返す。更新の直前に別のPCが先に書き込んでいたら、一覧を読み直してから削除や競合を判定し直す。

| 操作 | GCS向けの `Peer` | `GitPeer` |
| --- | --- | --- |
| 原文の保存 | 空の場所を先に確保。`Ticket` にバージョン、場所、空の世代、一覧を入れる | 暗号文をGitオブジェクトにし、読み戻して内容を確かめる |
| 一覧の確定 | 取得した世代を指定して `head` を更新 | 取得したコミットを親にし、同じ先頭を条件にpush |
| 消去の判定 | 対象PCと保持中の旧世代を含めて確認 | 過去のコミットが残るため常に未完了 |

検証では [`Objects`](../probes/objects.py) がメモリ上の保存先を、同じ操作を持つ `Loopback` がHTTPエミュレーターへの接続を担当した。実際のGCSへの接続は未検証。`GitBranch` はテスト用のベアリポジトリに対してGitを実行した。

## ローカルの保存先

作業フォルダは本人が選んだものをそのまま使う。KakikakeのDBと、更新を記録するWALファイル、Gitのキャッシュは作業フォルダの外の本人専用領域に置く。バックアップもフォルダ同期の対象から外す。DBはPCとVaultの組ごとに一つ作る。別PCへDBをコピーしてPC IDを引き継がない。

次の二つのER図は [`ledger.sql`](../probes/ledger.sql) の9テーブルを示す。`PK` は主キー、`FK` は外部キー、`UK` は一意な値を表す。図にある `files` はどちらも同じテーブルを指す。

### ファイルとバージョンの関係

```mermaid
erDiagram
    files ||--o{ versions : "履歴"
    versions ||--o{ links : "子として参照"
    versions ||--o{ links : "親として参照"
    versions ||--o| outbox : "送信の予約"
    files {
        TEXT fid PK
        BLOB binding
        INTEGER included
        TEXT state
    }
    versions {
        INTEGER seq PK
        TEXT ref UK
        TEXT fid FK
        BLOB packet
        TEXT policy
        TEXT cloud
    }
    links {
        TEXT fid FK
        TEXT child PK,FK
        TEXT parent PK,FK
        INTEGER direct
    }
    outbox {
        TEXT ref PK,FK
        BLOB reservation
    }
```

`files.binding` はパス、OS上の実体を識別する情報、最後に反映したバージョンIDを暗号化して持つ。`versions.packet` は当時のパス、本文、操作、記録したPCと時刻などを含む暗号文だ。検証用DBではID、親子関係、状態は個別の列から読める。SQLiteファイル全体の暗号化は前提にしない。

たとえば `r4` が `r2` を引き継ぐと、`links` に次の1行を加える。複数の親を持つ場合は親ごとに1行作る。

| fid | child | parent | direct |
| --- | --- | --- | ---: |
| f1 | r4 | r2 | 1 |

初めて記録したバージョンには親がなく、`links` の行もない。`(fid, child)` と `(fid, parent)` はどちらも `versions(fid, ref)` を参照する。外部キーで別ファイルとの混同を防ぎ、トリガーで親の `seq` が子より小さいことを確認する。これで親をたどって同じバージョンに戻る循環も防げる。

`outbox` に行があるのはGCSの送信先を予約した段階だ。送信待ちのバージョンすべてに予約があるとは限らない。送信の確定後に `cloud` の更新と予約の解除をまとめて行う。

### 書き込みと保留中のデータ

```mermaid
erDiagram
    writes }o--|| files : "操作"
    announced }o--|| files : "更新の通知"
    files ||--o{ candidates : "置き換え候補"
    files ||--o| quarantines : "隔離"
    files {
        TEXT fid PK
    }
    writes {
        TEXT request PK
        TEXT fid FK
        TEXT planned UK
        TEXT stage
        BLOB plan
    }
    announced {
        TEXT ref PK
        TEXT fid FK
    }
    candidates {
        INTEGER id PK
        TEXT fid FK
        BLOB packet
    }
    quarantines {
        TEXT fid PK,FK
        BLOB packet
    }
    settings {
        INTEGER id PK
        INTEGER scope_epoch
    }
```

| テーブル | いつ使うか |
| --- | --- |
| `writes` | ファイルを変更する前に予定IDと変更内容を記録する。同じファイルに `prepared`、`writing`、`blocked` のいずれかに当たる操作は合計1件まで。再起動後は[操作の状態](./implementation.md#書き込みの状態遷移)から処理を決める |
| `announced` | 後続のIDだけが先に届いたときに古いバージョンへの追記を止める。本文がまだないので `ref` は `versions` への外部キーにしない |
| `candidates` | 置き換え保存か同名の別ファイルかを判断できるまで、読み取れた候補を順に暗号化して残す。公開用のIDはまだ付けない |
| `quarantines` | 完全削除の登録後に見つけた未確認の編集や操作を、通常の読み取りから切り離して保護する |
| `settings` | 1行だけ持つ。同期範囲を変更するたびに `scope_epoch` を増やし、変更前のプレビューを確定させない |

`writes.planned` はバージョンを作る前から必要になる。成功後は再試行を照合するための情報だけを残す。取り消した依頼は `plan` を空にしてもリクエストIDを再利用させない。

## 同期先のデータ構成

各PCは暗号化した一覧 `head` を起点に原文を探す。図は復号後の一覧にある参照を示す。下段は同期先に応じて片方だけを使う。

```mermaid
flowchart TB
    root["head　Vaultの一覧"]
    root --> meta["形式・通番・参加PC"]
    root --> files["files　配布する履歴"]
    root --> deleted["purges　完全削除の記録"]
    files --> item["f1 のバージョン r4"]
    deleted --> wait["削除ID・確認待ちのPC"]
    item --> relation["親 r2・比較の可否"]
    item --> ack["受信を確認したPC"]
    item --> loc["原文の参照"]
    loc --> gcs["GCS　場所と世代"]
    loc --> git["Git　パスと oid"]
```

GCSでは `<Vault ID>/head` と `<Vault ID>/data/<ファイルID>/<ランダム値>` を別々に保存する。Gitでは[専用ブランチのツリー](./github-storage.md#保存するもの)に `head` と暗号化した原文を含める。Gitの一覧には直前のコミットIDも記録する。

`files[f1][r4]` に記録するのは、原文の場所 `slot`、親の配列 `parents`、比較できない区間の有無 `gap`、受信したPCの一覧 `received` だ。GCSでは `generation`、Gitでは `oid` で読み出す原文を特定する。各バージョンに原文全体を保存し、前のバージョンがなくても復元できるようにする。

## 非表示の親を含む履歴

自宅で `a` の次に `s1` を記録し、認証情報を検出した。値を取り除いて保存した `s2` は再スキャンを通った。ノートPCには `a` がある。実線は直接の変更、点線は途中の変更を直接比較できない関係を示す。

```mermaid
flowchart LR
    a["a　元のメモ"] -->|自宅| s1["s1　検出・保留"]
    s1 -->|修正して保存| s2["s2　許可"]
    a -.->|ノートPC　gap = true| s2
```

`Graph.publish` は公開できる最も近い祖先までたどる。`s2` の公開用の親は `a` になる。`s1` のID、本文、値を含む削除行は送らない。公開できる祖先がなければ、親を空にして途中の関係が不明なことを残す。後から同期範囲を広げても公開済みの親は書き換えない。

ノートPCのファイルが `a` のままなら `s2` を反映できる。別の編集があれば両方残す。`show s2` で原文は読めるが、`a` から直接変わった行として抜粋したり、検索結果を連続する変更にまとめたりしない。[非表示の原文を参照する操作](./cli-spec.md#認証情報を検出したとき)にも同じ制限を適用する。

## 製品で追加する記録

検証用のテーブルは障害を再現するのに必要な範囲に絞った。製品で[CLIの結果](./cli-spec.md#jsonと終了コード)を返すには、次の項目も永続化する。

| 対象 | 追加する情報と使い道 |
| --- | --- |
| VaultとPC | Vault ID、PC ID、暗号化キーの参照、最後に検証した一覧と表示方針の世代。再起動後も古い一覧を拒否する |
| ファイルとバージョン | 同じ結果として反映した全ID、取得状態、受信時刻、スキャナーのバージョンと対象。検証コードでは `binding` に代表1件、`gap` にバージョン単位の制限を持つ。製品は親ごとに比較可否を記録する |
| 送受信 | 送信の確定時刻、予約先の本文の世代、PC別の同期範囲と確認時刻、受信確認とその時刻。範囲を変更しても過去の受信とは区別する |
| 消去と隔離 | 登録時の対象PC、消去の確認、隔離ID、救出の進捗。完了後に旧IDの再配布を拒む記録にはパスも本文も残さない |

検索インデックス、抜粋、候補の順位、仕事のまとまりは原文から作り直せる。対象を非表示にしたら再生成を待たず、古い一覧やカーソルからも返さない。
