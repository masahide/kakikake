# 複数の端末で同期する

[English](./sync.md) · 日本語

最初の端末で `vault init` を実行し、ほかの端末は `vault join` で参加します。ここでは Windows の `notes` を Mac や WSL でも使う例を示します。

## GitHub で同期する

同期専用の**非公開リポジトリ**を推奨します。[セットアップ](./setup-ja.md)を使うと、同期先を選んだときに新規作成や参加を案内します。以下の手順ではリポジトリを先に用意し、各端末から Git で接続できることを確認します。`OWNER/REPO` を自分の所有者名とリポジトリ名に置き換えます。

以下は同期キーをファイルで渡す手順です。[1Password で登録・参加](./1password-ja.md)するか、[手元の同期キーを 1Password に保存](./1password-ja.md#手元の同期キーを保存する)することもできます。

### 1台目で登録する

登録と同時に暗号化した履歴の送信が始まり、ホームフォルダに同期キー `notes.recovery` が作られます。すでに `notes` にあるファイルも送る場合は、末尾に `--include-existing` を付けます。

```powershell
kakikake vault init "$HOME/notes" --device Windows --git https://github.com/OWNER/REPO.git --private --key-file "$HOME/notes.recovery"
```

### ほかの端末で参加する

1台目で作った `notes.recovery` を、本人だけが読めるように[別の端末のホームフォルダへコピー](./notes-ja.md#キーの保管)します。同期キーは GitHub に置かないでください。

Mac では次のコマンドでファイルと履歴を受け取ります。WSL では `Mac` を `WSL` に置き換えます。保存先には新しいフォルダを指定します。

```sh
kakikake vault join "$HOME/notes" --device Mac --git git@github.com:OWNER/REPO.git --private --key-file "$HOME/notes.recovery"
```

#### 登録済みの端末から参加コマンドを出力する

[開発ビルド](../development/build-ja.md)では、登録済みの端末で次を実行すると、その登録の同期先を使い、Windows（PowerShell 7）用と Mac・Linux（bash・zsh）用の参加コマンドを各1行ずつ出します。

```sh
kakikake vault join-command notes --device Laptop --key-file notes.recovery
```

参加する端末のホームフォルダにキーファイルをコピーし、そこで該当する一行を貼り付けます。`notes` と `notes.recovery` は参加する端末でのパスです。`--shell sh` または `--shell powershell` を付けると1種類だけ出力します。登録が複数ある場合は `--vault` で元のフォルダを選びます。

[1Password](./1password-ja.md) を使う場合は、`--key-file` の代わりに `--op-account`、`--op-vault`、`--op-document` を指定します。`--op-exe` が必要な場合は、参加する端末での絶対パスを指定します。`--json` では両方のコマンドが `join_commands` に入り、シェルを指定した場合は `join_command` に入ります。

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
| 初回の通信が中断した | [接続設定](./notes-ja.md#同期先)を確認し、登録済みなら `kakikake vault retry` で再開。1Password への保存が未確認なら先に[保存結果を確認](./1password-ja.md#保存できたか分からないとき) |

### 同名ファイルの置き換えと競合

Vim などが保存時にファイルを置き換えても、デフォルトで同じ文書の変更として記録します。エディタの設定はそのままで使えます。対象はテキスト、画像、PDF です。作業フォルダ全体を照合し、同じ親フォルダの同じ相対パスで、元のバージョンと保存後のファイルをそれぞれ一つに特定できた場合に限ります。内容が同じならバージョンは増えません。

例えば、毎月 `報告書.pdf` を新しいファイルに差し替えると、先月分と今月分が同じ履歴に並び、同期先にも今月分が届きます。これでよければ設定は不要です。月ごとに履歴を分けたい場合や、送信前に内容を確認したい場合だけ、差し替える前に次の設定を使います。

#### 文書が入れ替わる場所だけ置換保存を保留する

`note.md` が置き換わるたびに確認する例です。`--preview` で対象を確認し、表示された確認IDを次のコマンドに入れます。

```sh
kakikake replacement hold --path note.md --preview
kakikake replacement hold --path note.md --confirm 確認ID
kakikake replacement list
```

`--path note.md` の代わりに `--folder notes` を指定すると、`notes` 直下のファイルが対象です。サブフォルダには及びません。設定はこの端末のこの Vault だけに残ります。通常の上書き保存は引き続き記録します。

デフォルトに戻すには、同じ対象に `auto` を使い、新しい確認IDで確定します。解除する直前に現在の設定でスキャンするため、まだ記録していない置換も含め、解除前の保留はそのまま残ります。

```sh
kakikake replacement auto --path note.md --preview
kakikake replacement auto --path note.md --confirm 確認ID
```

#### 保留や競合を確認する

自動記録の開始時にすでに置き換わっていた場合や、監視の空白、読み取り失敗、元のファイルが別名で残っているなどの理由で判断できない場合は、デフォルトでも保留します。

1. 編集した端末で `kakikake status --path note.md` を実行し、理由と次の操作を確認します。
2. `identity_unknown` で解決手順が表示されたら、以前の続きなら `--same`、別の文書として始めるなら `--separate` の行を選び、`--preview` 付きで実行します。
3. 対象と件数を確認し、同じコマンドの `--preview` を `--confirm 確認ID` に置き換えて確定します。この判断は今回の候補だけに適用されます。

両端末で別々に編集した場合は、`kakikake show バージョンID` で両方の内容を読んでから、`status` の案内に沿って残すバージョンを選びます。

[自動記録と同期のログ](./README-ja.md#自動記録と同期のログ) ／ [フォルダを選ぶ](./README-ja.md#フォルダを選ぶ) ／ [同期範囲と保存先](./notes-ja.md#同期先)
