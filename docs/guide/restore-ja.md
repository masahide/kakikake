# バックアップと復元

[English](./restore.md) · 日本語

## 上書き前の内容を別のファイルに復元する

[履歴で見つけたバージョンID](./README-ja.md#以前の文章を探す)を指定すると、以前の内容を別のファイルに保存できます。出力先には未使用の名前を指定します。

```sh
kakikake restore バージョンID --to "$HOME/previous.txt"
```

## フォルダを暗号化して保存する

復元キーの保管方法を選びます。以下はファイルに保存する手順です。1Password に保管する場合は[復元キーをバックアップごとに保存する](./1password-ja.md#復元キーをバックアップごとに保存する)に進みます。

編集を終えたら `kakikake scan` で最新の変更を記録します。次のコマンドで、履歴を含めた保存内容と出力先を表示します。

```sh
kakikake backup create --to "$HOME/backup" --key-file "$HOME/backup.key" --history --preview
```

不足がなく、保存先が正しければ、末尾の `--preview` を `--confirm 確認ID` に置き換えて実行します。`確認ID` には直前に表示された値を入れます。

復元にはバックアップ（`backup`）と復元キー（`backup.key`）の両方が必要です。[別々に保管](./notes-ja.md#キーの保管)してください。

## バックアップから復元する

バックアップと対応する復元キーを指定します。キーを 1Password に保存した場合は[対応する Document の ID](./1password-ja.md#復元キーをバックアップごとに保存する)を使います。`restored` にファイルが復元され、今の作業フォルダは変わりません。

```sh
kakikake restore --from "$HOME/backup" --key-file "$HOME/backup.key" --to "$HOME/restored"
```

## 平文でエクスポートする

暗号化せずに現在のファイルをエクスポートする場合は、次のコマンドで対象を表示します。過去のバージョンも含めるには `--history` を付けます。

```sh
kakikake vault export --to "$HOME/export" --preview
```

出力するには、バックアップと同じように `--preview` を `--confirm 確認ID` に置き換えます。

[出力先と中断時の注意](./notes-ja.md#バックアップと復元) ／ [ユーザーガイド](./README-ja.md)
