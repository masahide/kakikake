# 配布ファイルを確認する

[English](./release-validation.md) · 日本語

[GitHub Actions のビルド](./build-ja.md#github-actions-で配布ファイルを作る)が終わったら、実行したコミットとバージョンを確認します。Artifacts から `kakikake-<バージョン>` をダウンロードし、空のフォルダに展開します。公開後は [GitHub Releases](https://github.com/masahide/kakikake/releases) の同じタグから下記の8ファイルだけをダウンロードして照合することもできます。

## ダウンロードしたファイルの照合

該当コミットのリポジトリ直下で Python 3.13 を使います。`VERSION` をタグ名または手動実行で指定したバージョン、`DIR` を8ファイルのあるフォルダ、`HASH` を Actions の実行概要に表示された `SHA256SUMS` の SHA-256 に置き換えます。

```sh
python probes/release_assets.py --version VERSION --verify-dir DIR --manifest-sha256 HASH
```

[検証ツール](../../probes/release_assets.py)はアーカイブ3個、インストール・アンインストール用のスクリプト4本、`SHA256SUMS` の計8ファイルを照合します。アーカイブ内の実行ファイルの対象環境、日英のガイド（`README.md` と `README-ja.md`）、ライセンス表示、スクリプトが参照するファイル名とハッシュも確認します。配布物のコードは実行しません。

## インストールとアンインストール

上で照合した配布物を使い、各 OS の一時フォルダで再インストール、PATH の設定と取り消し、利用者が変更したファイルの保護を確認します。ダウンロードはローカルのアーカイブで再現します。

[Windows](../../probes/windows_install.ps1) では該当コミットのリポジトリ直下で新しい PowerShell を開き、次を実行します。

```powershell
.\probes\windows_install.ps1 -Version VERSION -ReleaseDir DIR -ManifestSha256 HASH
```

[macOS と Linux](../../probes/unix_install.py) では次を実行します。

```sh
python3 -I -B probes/unix_install.py --version VERSION --release-dir DIR --manifest-sha256 HASH
```
