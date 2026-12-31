# この端末だけで記録する

[English](./first-use.md) · 日本語

[インストール](../../README-ja.md#インストール)したら、記録したいフォルダを一つ選びます。[複数の端末で同期する](./sync-ja.md)場合は、最初の登録方法が変わります。

## フォルダを登録する

次のどちらかを一度だけ実行します。`$HOME` は自分のホームフォルダ、`PC` は履歴に表示する端末名です。

**新しいフォルダで始める**ときは、次のコマンドで `notes` を作成して登録します。

```sh
kakikake vault init "$HOME/notes" --device PC
```

**すでにファイルが入っている場合**は、`notes-copy` を手元のフォルダ名に置き換えます。`--include-existing` で今ある[対象ファイル](./notes-ja.md#記録するファイル)を最初の履歴に取り込みます。

```sh
kakikake vault init "$HOME/notes-copy" --device PC --include-existing
```

## 自動記録を始める

```sh
kakikake watch start
```

あとは登録したフォルダに、普段のエディタでメモを保存します。次に `kakikake log` を開くと、保存したファイルと変更内容が一覧に出ます。

[履歴を読む](./README-ja.md#以前の文章を探す) ／ [自動記録を止める](./README-ja.md#自動記録を管理する) ／ [複数のフォルダを使う](./README-ja.md#フォルダを選ぶ)
