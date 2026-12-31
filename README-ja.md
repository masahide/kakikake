# Kakikake（書きかけ）

[English](./README.md) · 日本語

普段のエディタで保存したメモの履歴を残し、上書き前の文章を探せるコマンドラインツールです。Windows、Mac、Linux の間で暗号化して同期できます。

## インストール

以下のコマンドで最新の正式版をインストールします。正式版の公開前は、[リリース一覧](https://github.com/masahide/kakikake/releases)からプレリリースを選んでください。

**Windows x64** · PowerShell

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/latest/download/install.ps1 | iex
```

**Apple Silicon Mac・Linux x86_64** · bash / zsh

```sh
curl -fsSL https://github.com/masahide/kakikake/releases/latest/download/install.sh | sh
```

Mac・Linux ではターミナルを開き直すか、`. "$HOME/.kakikake-preview/env"` を実行します。

## 表示言語

[開発ビルド](./docs/development/build-ja.md)では `kakikake --lang ja --help` で日本語、`kakikake --lang en --help` で英語の使い方を表示します。普段使う言語は[環境変数 `KAKIKAKE_LANG`](./docs/guide/README-ja.md#表示言語を選ぶ) で指定できます。

## 初めての方へ

ターミナルで次のコマンドを実行し、矢印キーと Enter で作業フォルダと同期方法を選びます。

```sh
kakikake setup
```

[セットアップと AI エージェント向けのコマンド](./docs/guide/setup-ja.md)では、GitHub と 1Password の設定、中断からの再開も説明しています。

- [この端末だけで記録する](./docs/guide/first-use-ja.md)
- [GitHub で複数の端末を同期する](./docs/guide/sync-ja.md)

[履歴の検索と表示](./docs/guide/README-ja.md#以前の文章を探す) ／ [バックアップと復元](./docs/guide/restore-ja.md) ／ [対応環境と注意事項](./docs/guide/notes-ja.md)

## アンインストール

自動記録を使っている場合は `kakikake watch stop` で停止します。メモ、履歴、キーファイルは残ります。

以下は最新の正式版用です。旧版やプレリリースを削除する場合は、[インストールした版のリリース](https://github.com/masahide/kakikake/releases)にある `uninstall.ps1` または `uninstall.sh` を使ってください。

**Windows**

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/latest/download/uninstall.ps1 | iex
```

**Mac・Linux** · bash / zsh

```sh
curl -fsSL https://github.com/masahide/kakikake/releases/latest/download/uninstall.sh | sh
```

---

[ユーザーガイド](./docs/guide/README-ja.md) ／ [設計](./docs/design/README-ja.md) ／ [開発記録](./docs/development/README-ja.md) ／ [ソースからビルドする](./docs/development/build-ja.md)
