# バックアップと復元

## 上書き前のファイルを取り出す

[履歴で見つけた版ID](./README.md#以前の文章を探す)を指定すると、以前の内容を別のファイルに保存できます。出力先には未使用の名前を指定します。

```sh
kakikake restore 版ID --to "$HOME/previous.txt"
```

## フォルダを暗号化して保存する

編集を終えたら `kakikake scan` で最新の変更を記録します。次のコマンドで、履歴を含めた保存内容と出力先を表示します。

```sh
kakikake backup create --to "$HOME/backup" --key-file "$HOME/backup.key" --history --preview
```

不足がなく、保存先が正しければ、末尾の `--preview` を `--confirm 確認ID` に置き換えて実行します。`確認ID` には直前に表示された値を入れます。

作成された `backup` と `backup.key` が復元に必要です。[鍵を別に保管](./notes.md#鍵の保管)してください。

## バックアップから復元する

保存したフォルダとそのときの鍵を指定します。`restored` にファイルが復元され、今の作業フォルダは変わりません。

```sh
kakikake restore --from "$HOME/backup" --key-file "$HOME/backup.key" --to "$HOME/restored"
```

## まとめて平文で取り出す

暗号化せずに現在のファイルを取り出す場合は、次のコマンドで対象を表示します。過去の版も含めるには `--history` を付けます。

```sh
kakikake vault export --to "$HOME/export" --preview
```

出力するには、バックアップと同じように `--preview` を `--confirm 確認ID` に置き換えます。

[出力先と中断時の注意](./notes.md#バックアップと復元) ／ [ユーザーガイド](./README.md)
