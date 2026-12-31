# Kakikake の使い方

[インストール](../../README.md#インストール) ／ [この端末で始める](./first-use.md) ／ [複数端末で同期する](./sync.md) ／ [バックアップと復元](./restore.md) ／ [1Password でキーを管理する](./1password.md) ／ [注意事項](./notes.md)

## 以前の文章を探す

最近の変更を、日時・端末名・ファイル名とともに表示します。

```sh
kakikake log
```

覚えている言葉で過去の文章も検索できます。たとえば「北口」を含むメモを探すには次のように入力します。

```sh
kakikake search "北口" --history
```

ファイル名の左にある32桁の英数字が**バージョンID**です。下の `バージョンID` を読みたい履歴の ID に置き換えると、その時点の全文を表示できます。手元のファイルは変わりません。

```sh
kakikake show バージョンID
```

| やりたいこと | コマンド |
| --- | --- |
| 昨日の変更を見る | `kakikake log yesterday` |
| 一つのファイルの履歴をたどる | `kakikake log --file バージョンID` |
| 現在の内容と比べる | `kakikake show バージョンID --compare current` |
| 2〜5行目だけ読む | `kakikake show バージョンID --lines 2-5` |

## 自動記録を管理する

| やりたいこと | コマンド |
| --- | --- |
| 自動記録を始める | `kakikake watch start` |
| 動いているか見る | `kakikake watch status` |
| 自動記録を止める | `kakikake watch stop` |
| 保存した変更を今すぐ記録する | `kakikake scan` |

端末を再起動したら `kakikake watch start` で再開します。同期先を登録している場合は、自動記録中に[同期](./sync.md#自動で同期する)も行います。

### 自動記録と同期のログ

[開発ビルド](./notes.md#対応環境とバージョン)では、`kakikake watch logs` で直近50件のログを読めます。新しいログも続けて表示するには次のコマンドを使います。

```sh
kakikake watch logs -f
```

Ctrl+C で表示を終了しても自動記録は続きます。`-n 0 -f` なら新着だけが表示されます。

同期先との通信に成功しても、保留した変更は未送信です。`identity_unknown` が出たら、編集した端末で `kakikake status` を実行し、[同名ファイルの置き換え](./sync.md#同名ファイルの置き換えと競合)を確認してください。ログには監視の空白や、元のファイル番号を別名で検出したことなど、保留の理由が表示されます。ファイル名や本文は残しません。

## フォルダを選ぶ

登録が複数あるときは、`kakikake` の直後に `--vault` とフォルダの場所を入れます。

```sh
kakikake --vault "$HOME/notes" log
```

[保存した変更が見つからないとき](./sync.md#変更が届かないとき) ／ [アンインストール](../../README.md#アンインストール)
