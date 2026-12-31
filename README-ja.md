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

## アップグレード

標準のインストール先で v0.2.0、v0.3.1、v0.4.0 を使っている場合は、上のインストールコマンドをもう一度実行します。Mac・Linux では `lsof` が必要です。`KAKIKAKE_HOME` を指定して運用している場合は、同じ設定の端末で実行してください。

インストーラーは配布物を検証してから、更新対象のコマンドで稼働中の自動記録だけを一時停止します。切り替え後は同じフォルダでバックグラウンド記録を再開し、旧版のフォルダは残します。切り替えに失敗した場合も旧版で再開を試みます。監視間隔と同期間隔は起動ログから復元し、ログが残っていない場合は既定値を使います。再開に失敗した場合は対象のフォルダで `kakikake watch status` を確認し、`kakikake watch start` で再開してください。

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

標準のインストール先では、現在使っている版を削除します。更新後に残した旧版だけを削除するには、新しいターミナルで環境変数 `KAKIKAKE_UNINSTALL_VERSION` に対象の版（例 `v0.4.0`）を指定してから、以下を実行してください。現在使っている別の版の PATH は維持されます。対応する旧版は v0.2.0、v0.3.1、v0.4.0 です。指定した環境変数は作業後に解除してください。カスタムのインストール先とプレリリースには[その版のアンインストーラー](https://github.com/masahide/kakikake/releases)を使います。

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
