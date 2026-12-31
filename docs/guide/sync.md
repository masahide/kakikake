# 複数の端末で同期する

最初の端末で `vault init` を実行し、ほかの端末は `vault join` で参加します。ここでは Windows の `notes` を Mac や WSL でも使う例を示します。

開発版では、新しい履歴データベースと同期先を使います。以前の形式の読み込みや変換はできません。

## GitHub で同期する

GitHub で同期専用の**空の非公開リポジトリ**を作り、各端末から Git で接続できるようにします。以下の `OWNER/REPO` を自分の所有者名とリポジトリ名に置き換えます。

### 1台目で登録する

登録と同時に暗号化した履歴の送信が始まり、ホームフォルダに同期キー `notes.recovery` が作られます。すでに `notes` にあるファイルも送る場合は、末尾に `--include-existing` を付けます。

```powershell
kakikake vault init "$HOME/notes" --device Windows --git https://github.com/OWNER/REPO.git --private --key-file "$HOME/notes.recovery"
```

### ほかの端末で参加する

1台目で作った `notes.recovery` を、本人だけが読めるように[別の端末のホームフォルダへコピー](./notes.md#キーの保管)します。同期キーは GitHub に置かないでください。

Mac では次のコマンドでファイルと履歴を受け取ります。WSL では `Mac` を `WSL` に置き換えます。保存先には新しいフォルダを指定します。

```sh
kakikake vault join "$HOME/notes" --device Mac --git git@github.com:OWNER/REPO.git --private --key-file "$HOME/notes.recovery"
```

## 自動で同期する

登録した端末それぞれで実行します。

```sh
kakikake watch start
```

いつものエディタで保存すると、自動で記録し、デフォルトでは約30秒ごとに送受信します。すぐに反映したいときは送信側、受信側の順に `kakikake sync` を実行します。

複数の小さな変更は、手動でも自動でもまとめて圧縮・暗号化して送ります。送受信件数や履歴の表示、復元はバージョン単位です。同期範囲に含まれる変更が1件だけでも、まとめたデータ全体を読み取ります。範囲外の本文は履歴データベースや作業フォルダに保存しません。[同期パックの仕様](../design/sync-protocol.md#同期パック)

## 変更が届かないとき

まず編集した端末で、保留や通信エラーの理由を読みます。

```sh
kakikake status
```

| 状況 | 次にすること |
| --- | --- |
| 自動記録が止まっている | `kakikake watch start` で再開 |
| 保存した内容が履歴に出ない | `kakikake scan` で記録。`kakikake status --path test.txt` でファイルと履歴を比較 |
| 送信済みだが相手に届かない | 受信側で `kakikake sync` を実行し、`kakikake status` で競合や保留を見る |
| 同期を一時停止している | `kakikake sync resume` で再開 |
| 初回の通信が中断した | [接続設定](./notes.md#同期先)を確認し、登録済みなら `kakikake vault retry` で再開 |

### 同名ファイルの置き換えと競合

Vim などで保存したときに `identity_unknown` と出たら、同じ名前のファイルを以前の続きとして扱うか、判断を待っています。

1. `kakikake status` に表示される候補から、以前の続きなら `--same`、別の文書なら `--separate` の行を選び、`--preview` 付きで実行します。
2. 対象と件数を確認します。確定するには同じコマンドの `--preview` を `--confirm 確認ID` に置き換え、表示された確認IDを使います。

両端末で別々に編集した場合は、`kakikake show バージョンID` で両方の内容を読んでから、`status` の案内に沿って残すバージョンを選びます。

[自動記録と同期のログ](./README.md#自動記録と同期のログ) ／ [フォルダを選ぶ](./README.md#フォルダを選ぶ) ／ [同期範囲と保存先](./notes.md#同期先)
