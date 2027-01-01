# Kakikake（書きかけ）

[English](./README.md) · 日本語

普段のエディタで保存したメモの履歴を残し、上書き前の文章を探せるコマンドラインツールです。Windows、Mac、Linux の間で暗号化して同期できます。

## インストール

### 使う端末ごとに準備するもの

| 使い方 | 必要なもの | 確認コマンド |
| --- | --- | --- |
| この端末だけで記録 | Kakikake 本体のみ | `kakikake --version` |
| GitHub で同期を始める・既存の同期に参加する | [Git](https://git-scm.com/install/) と [GitHub CLI](https://cli.github.com/) | `git --version`、`gh --version`、`gh auth status --hostname github.com` |
| 同期キーを 1Password で保存・読み込み | 上記に加え、[1Password CLI とデスクトップアプリの連携](./docs/guide/1password-ja.md) | `op --version`、`op account list` |

**別の端末から参加するときも、その端末でログインが必要です。** GitHub CLI が未ログインなら `gh auth login --hostname github.com` を実行します。社内サーバーの場合は `github.com` を実際のホスト名に置き換えます。[セットアップの確認手順](./docs/guide/setup-ja.md#github-のサーバーを選ぶ)

### 本体をインストールする

**初回もアップグレードも同じ1行です。** [最新の正式版](https://github.com/masahide/kakikake/releases/latest)をユーザーごとにインストールします。

**Windows x64** · 64 ビット版の Windows PowerShell 5.1 または PowerShell 7

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/latest/download/install.ps1 | iex
```

**Apple Silicon Mac・Linux x86_64** · bash または zsh

`curl` と `tar` を使います。Mac は `shasum`、Linux は `sha256sum` と glibc 2.39 以上が必要です。[対応環境](./docs/guide/notes-ja.md#対応環境とバージョン)

```sh
curl -fsSL https://github.com/masahide/kakikake/releases/latest/download/install.sh | sh
```

保存するのは Windows では `%USERPROFILE%\.local\bin\kakikake.exe`、Mac・Linux では `$HOME/.local/bin/kakikake` の1ファイルです。PATH やシェルの設定は変更しません。初回にコマンドが見つからない場合は、インストール時に表示される絶対パスで起動するか、表示されたフォルダを PATH に追加します。

## アップグレード

上の1行をもう一度実行します。`kakikake --version` で版を確認できます。既に同じ本体なら何も変更しません。

更新が必要なときは、ダウンロードと照合を終えてから、この本体で稼働中の自動記録だけを一時停止します。本体を入れ替えた後、同じフォルダと間隔で再開します。手動の `watch run` は事前に停止してください。`KAKIKAKE_HOME` を使っている場合は更新・削除も同じ設定で行います。

## 表示言語

[開発ビルド](./docs/development/build-ja.md)では `kakikake --lang ja --help` で日本語、`kakikake --lang en --help` で英語の使い方を表示します。普段使う言語は[環境変数 `KAKIKAKE_LANG`](./docs/guide/README-ja.md#表示言語を選ぶ) で指定できます。

## 初めての方へ

記録したいファイルを保存するフォルダで、次のコマンドを実行します。フォルダの入力欄で Enter を押すとその場所を使います。別の場所にする場合は Ctrl+U で初期値を消してパスを入力します。

```sh
kakikake setup
```

[セットアップと AI エージェント向けのコマンド](./docs/guide/setup-ja.md)では、GitHub と 1Password の設定、中断からの再開も説明しています。

- [この端末だけで記録する](./docs/guide/first-use-ja.md)
- [GitHub で複数の端末を同期する](./docs/guide/sync-ja.md)

[履歴の検索と表示](./docs/guide/README-ja.md#以前の文章を探す) ／ [バックアップと復元](./docs/guide/restore-ja.md) ／ [対応環境と注意事項](./docs/guide/notes-ja.md)

## アンインストール

```sh
kakikake uninstall
```

削除する本体の場所と、停止する自動記録の件数を確認します。`y` で続行し、Enter だけなら中止します。オフラインで実行できます。

削除するのは本体だけです。メモ、履歴、設定、鍵を残し、確認できた場所を絶対パスで表示します。Windows では終了後に片付ける一時ファイルの場所も表示します。

確認を省く場合は `kakikake uninstall --force`、自動処理では `kakikake uninstall --force --json` を使います。`--force` でもデータの削除やプロセスの強制終了は行いません。

---

[ユーザーガイド](./docs/guide/README-ja.md) ／ [設計](./docs/design/README-ja.md) ／ [開発記録](./docs/development/README-ja.md) ／ [ソースからビルドする](./docs/development/build-ja.md)
