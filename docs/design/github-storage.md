# GitHubリポジトリを同期先にする

[全体設計](./design.md) ／ [共通の同期ルール](./sync-protocol.md) ／ [Git の実装](../../src/live/storage/git.rs) ／ [テスト](../../tests/live/git.rs)

GitHubの非公開リポジトリに、端末で暗号化した原文とバージョン履歴を保存する。KakikakeがGitコマンドを実行する。いつものメモの場所に `.git` は作らない。利用者は手動で `git add` や `git commit` をせず、[日常の5コマンド](./cli-spec.md#日常の5コマンド)をそのまま使える。

## 選ぶ前に知っておくこと

| 項目 | GitHub（Git） | Google Cloud Storage |
| --- | --- | --- |
| 向いている用途 | 小さなメモを中心に、既存のGit認証を使って同期 | 添付を個別に取得し、保存先の保持設定も管理 |
| 送信の確定 | 指定ブランチに1コミットを反映 | 暗号化した一覧を世代指定で更新 |
| 新しいPCの初回取得 | 現在のコミットにある暗号文をまとめて取得 | 一覧と選んだ原文を個別に取得 |
| 完全削除 | 再配布は止められる。過去のコミットからの消去は確認できない | 旧世代・復元用の保持期間を含めて確認できた場合だけ完了 |
| 整理で空く容量 | Git履歴に残り得るため不明 | 保存先で確認できた分だけ |

GitHubでは以前のコミットを参照できる人が、当時の暗号化キーも持っていれば古い内容を読める。**保存先から消去できたことが必要なVaultには、GitHubを選ばない。** 同期先と別に、必要な記録を[バックアップ](./cli-spec.md#pcを失ったときに備える)する。

## 初期設定と参加

次は `vault init` の対話案。現在のCLIは[GitHubの設定手順](../guide/sync-ja.md#github-で同期する)のとおり、引数で保存先を指定する。利用者が専用リポジトリを非公開と確認して `--private` を付ける。

```text
> kakikake vault init "D:\メモ" --device "自宅"
同期先          GitHub（Git）
リポジトリ      git@github.com:OWNER/kakikake-private.git
ブランチ        kakikake-v1
公開範囲        Gitからは確認できません。GitHubで非公開か確認してください。
削除時の制約    過去のコミットに暗号文が残ります。
```

### リポジトリとブランチ

本人が管理する専用の非公開リポジトリを推奨する。新規リポジトリは空でよい。既存のリポジトリでは共同作業者、Actions、外部連携、ブランチのルールを本人が確認する。Kakikakeはリモートの作成、公開範囲の変更、保護設定の解除を行わない。

1リポジトリに1 Vaultとし、`refs/heads/kakikake-v1` を専用に使う。初期化でこのブランチを作るのは、まだ存在しない場合に限る。既存の `main` やタグには書き込まない。

### URLと認証

対応するURLは次の3種類に限る。トークン入りURL、任意のホスト、外部コマンドの指定は拒否する。GitHub Enterprise ServerとGit LFSは今回の対象外とする。

```text
https://github.com/OWNER/REPO.git
git@github.com:OWNER/REPO.git
ssh://git@github.com/OWNER/REPO.git
```

GitHubへの認証には[HTTPSとSSHの既存の仕組み](https://docs.github.com/en/get-started/git-basics/about-remote-repositories)を使う。WindowsのHTTPSでは [Git Credential Manager](https://docs.github.com/en/get-started/git-basics/caching-your-github-credentials-in-git)、SSHでは登録済みのホストと利用可能なキーを使う。バックグラウンド処理は認証入力を待たない。認証切れや権限不足では送信待ちを保ち、本人にGitの接続確認を案内する。

2台目は `vault join` で同じURL、Vault ID、保管していた同期キーを使う。Vault IDは復元情報に含める。キーは専用入力で受け取る。認証に成功しても一覧を復号できなければ参加を止める。読み取り失敗を空のリポジトリとみなさない。[2台目の参加手順](./user-spec.md#2台のpcで使い始める)はGCSと共通だ。

## 保存するもの

作業フォルダ外の本人専用領域に、Vault別のベアリポジトリを作る。作業ツリーを展開せず、Gitのインデックス、利用者のGit設定、手元のプロジェクトのブランチやリモートとは切り離す。

```text
専用ブランチの最新コミット
  head                                   暗号化した一覧
  7a/31f6b44b26ac4b459396fd5eff53d1      暗号化したパック
  d3/8b972cb9aa224f24a49e8358ad0edf      暗号化したパック
```

[パック](./sync-protocol.md#同期パック)ごとにランダムな名前を付け、2桁のディレクトリに分ける。元のフォルダ名、ファイル名、端末名、本文、抜粋、検索インデックスはGitに平文で渡さない。コミットの作成者、メールアドレス、メッセージは固定する。GitHubにはアカウント、更新時刻、暗号文のサイズ、件数、変更頻度が見える。

[一覧 `head`](./data-model.md#同期先のデータ構成)には形式、通番、直前のコミットID、参加PC、各バージョンの親、直接比較の可否、本文への参照、受信確認、配布停止の記録を入れる。[暗号化の共通ルール](./sync-protocol.md#暗号化と信頼の範囲)に従い、一覧を Vault に、本体を Vault、保存名、収録するバージョンに結び付ける。

最新のツリーだけで保持中の全バージョンを参照できるようにする。変更のない暗号文はGitオブジェクトを再利用する。過去の原文を開くために `git log` をたどる必要はない。検出、非表示、隔離中の内容は送らず、[非表示の親を含む履歴](./data-model.md#非表示の親を含む履歴)は直接比較できない区間を記録する。

## 取得から公開まで

| 順序 | Gitコマンド | Kakikakeの判断 |
| --- | --- | --- |
| 1 | `git ls-remote --refs` | 初期化時に専用ブランチの有無を確認。既存なら参加へ案内。接続失敗時は作らない |
| 2 | `git fetch --depth=1 --no-tags --no-recurse-submodules` | 専用ブランチの先頭だけを取得。読み取ったコミットIDを `C` とする |
| 3 | `git ls-tree`、`git cat-file` | 一覧を復号し、形式、通番、親、過去に確認した削除記録、パスとオブジェクトIDの対応を確認。通常ファイル以外や一覧にないファイルを拒否 |
| 4 | `git update-ref` | 検証済みのコミットIDだけをローカルの `refs/kakikake/verified` に記録。再起動後も参照する |
| 5 | `git hash-object` または `git fast-import`、`git mktree --batch` | 送信範囲を確認し、許可された原文を暗号化して新しいツリーを組み立てる。既知の削除に該当する原文は追加しない |
| 6 | `git commit-tree` | `C` を唯一の親として次のコミットを作る。初期化時だけ親なし。暗号文を読み戻し、予定した一覧と原文に一致することを確認 |
| 7 | `git push --porcelain` | 送信直前に対象を再確認し、先頭がまだ `C` なら専用ブランチだけを更新。送信済みと別PCの受信確認は別々に保持 |

1件の暗号文は `hash-object`、複数件は [fast-import](https://git-scm.com/docs/git-fast-import) の `blob` レコードで渡す。パック1個が1個の blob になる。Git から `cat-file` または [cat-file --batch](https://git-scm.com/docs/git-cat-file) で読み戻し、内容を照合してからツリーを構築する。Git が push 時に生成する転送用の packfile には一覧やツリーも入る。[比較試験](../development/sync-packs.md)ではこの転送も計測した。受信確認は検証済みのバージョンごとに同じ一覧に反映し、変更がなければ新しいコミットを作らない。

初期化と通常更新では、[明示的に期待値を指定するGitの機能](https://git-scm.com/docs/git-push)を使う。次は内部で組み立てる引数の例。利用者が実行する操作ではない。

```text
初期化    --force-with-lease=refs/heads/kakikake-v1:
通常更新  --force-with-lease=refs/heads/kakikake-v1:<C>
送る対象  <新コミットID>:refs/heads/kakikake-v1
```

通常更新では新しいコミットの親が `C` だけであることを必ず検証する。期待値の省略、無条件の強制更新、ブランチの自動再作成、履歴の書き換えは行わない。送信中に専用ブランチが消えても、古いPCから作り直せない。ブランチ保護や権限で拒否されたら変更を手元に残し、保護を勝手に解除しない。

前回から複数コミット進むと、[浅い取得](https://git-scm.com/docs/git-fetch)だけでは途中の親子関係をすべて検証できない。前回の通番とコミットIDを照合し、既知の原文への参照と削除記録が保たれているかを確認する。直前の状態が分かる場合は親も照合する。新規PCだけで保存先全体の巻き戻しを検知できるとは限らない。

### 2台が同じ時点から送信した場合

AとBが同じコミット `C` を取得し、同じ `r2` から独立して `a1` と `b1` を作った。Aが先に送信すると、Bが指定した先頭 `C` はすでに古い。図はBが最新の一覧を読み直し、両方の編集を残して送信する場合を示す。

```mermaid
sequenceDiagram
    participant A as 自宅のPC
    participant G as 専用ブランチ
    participant B as ノートPC
    G-->>A: C を取得
    G-->>B: C を取得
    A->>G: 先頭が C なら a1 を含む C1 を送信
    G-->>A: C1 で確定
    B->>G: 先頭が C なら b1 を送信
    G-->>B: 先頭が変わったため拒否
    B->>G: 最新の一覧を取得
    G-->>B: C1 と a1
    B->>B: 削除と競合を再確認
    B->>G: C1 を親に両方を含む C2 を送信
    G-->>B: C2 で確定
```

### Gitの履歴とメモの履歴

GitのコミットIDは一括送信した時点の状態を示す。KakikakeのバージョンIDは原文と出典を指す。`C2` が `C1` に続いても、`b1` を編集したときの親は `r2` のままになる。

```mermaid
flowchart TB
    subgraph commits["専用ブランチの先頭"]
        direction LR
        C["C"] --> C1["C1"] --> C2["C2"]
    end
    subgraph edits["C2 の一覧に残るメモの履歴"]
        direction LR
        r2["r2"] --> a1["a1　自宅"]
        r2 --> b1["b1　ノートPC"]
    end
```

1コミットに複数の保存を含めても、それぞれの時刻、PC、原文、親子関係を残す。[同じ結果なら代表を決め、異なる結果なら両方を保持する](./implementation.md#現在のバージョンを決める)。原文の決定にGitの自動マージは使わない。再取得した一覧に完全削除の登録があれば、送信をやめ、手元の未確認分を隔離する。

通信が途切れたら結果は未確認とする。再接続時はバージョンIDで一覧を照合して原文を検証する。確定済みなら追加コミットを作らず送信済みに戻す。サーバー側の拒否が続く場合は再試行の間隔を延ばし、理由と再開方法を `status` に示す。

## 削除と容量

完全削除を登録すると、最新の一覧に削除記録を残し、該当する暗号文を最新ツリーから外す。再接続時は古いPCでも登録を先に確認する。[未送信の編集を隔離する手順](./sync-protocol.md#完全削除と復帰したpc)は共通。削除登録直前にほかのPCが送信を確定した場合は、対象を確認し直す。

```text
配布            停止済み
完全削除        未完了
理由            Git履歴に暗号文が残ります。以前のコピーの消去も確認できません。
```

### 過去のコミットに残るデータ

通常削除では復元用に原文を保持する。[履歴整理の条件](./sync-protocol.md#過去のバージョンの整理)に合う場合だけ、残す原文を読み戻してから最新のツリーから整理対象の暗号文を除く。一覧には整理済みのIDと親の関係を残して再配布を防ぐ。Git上で解放できるバイト数は `null` とする。

古いクローン、ローカルのGitキャッシュ、過去のコミット、送信失敗時の残存データも考慮する。[GitHubで履歴を書き換えても古い情報が残る場合](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/removing-sensitive-data-from-a-repository)がある。通常削除、整理、完全削除のどの操作でも、すべてのPCが応答しただけで過去のコミットから消去できたとは報告しない。

### 送信サイズと頻度

[GitHubの制限](https://docs.github.com/en/repositories/creating-and-managing-repositories/repository-limits)を踏まえ、暗号化と符号化後のサイズで判断する。検証コードは単一オブジェクトが100,000,000バイト以上、または追加データと一覧が合計2,000,000,000バイト以上なら送信を止める。これらは事前チェックで、実際の転送サイズや受理を保証しない。

保存ごとの即時pushは避け、受信確認もまとめる。GitHubの推奨はリポジトリごとに毎分6回以内。2台なら平常時は各PCが30秒ごとに送信待ちをまとめ、変化がなければpushしない。拒否や通信失敗時は間隔を延ばす。頻繁な自動保存や[大きな添付](https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github)を長期に扱う場合はオブジェクトストレージを推奨する。

## 実装と検証の境界

[Git の接続処理](../../src/live/storage/git/repo.rs)はGitコマンドを引数配列で実行する。外部のフック、作業ツリーへの展開、任意のURLへの書き換えを使わない。エラーにはGitの生の診断を転記しない。実際のGitHubへの書き込み、非公開リポジトリの認証、端末をまたいだ転送、保持期間、長期間の容量と待ち時間は実機で確認する。

テスト用のリモートは一時フォルダのベアリポジトリ。GitHubへの書き込みや利用者のリポジトリの変更は行わない。[テストの実行方法](../development/build-ja.md)も参照。
