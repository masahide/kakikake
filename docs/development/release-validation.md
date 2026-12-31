# プレビュー v0.1.0-preview.1 の配布前後の確認

[インストール手順](../../README.md#インストール) ／ [インストール](../../tasks/outer/025-first-use-guide.md) ／ [アンインストール](../../tasks/outer/027-uninstaller.md) ／ [本体の公開](../../tasks/outer/026-public-release.md)

**Windows でこれから試す方へ**　このページは初回公開時の記録です。公開後に Windows PowerShell 5.1 でインストールが停止する報告がありました。現在の[インストール・アンインストールの手順](../../README.md#インストール)と[Windows スクリプトの修正記録](./windows-powershell-compat.md)を参照してください。

## 対象と判定の単位

Windows は [M4](./live-windows-watch-validation.md) で同期先を設定せずにメモを保存し、Ubuntu と Mac は [M3](./live-maintenance-validation.md) で新しく作った作業領域を使用した。Windows M3 の実行ファイルは配布対象から外した。Windows の初回例と GitHub の別端末間試験は異なる条件である。実データ・既存の履歴データベースへの適用や移行、業務利用、本人への効果は判定していない。

このリリースでは実行ファイルを再ビルドしていない。次の3つを別々に確認する。

1. 各OSでの機能と保存の保護は [M3の独立QA](../../tasks/inner/017-m3-qa.md) と [Windows M4の独立QA](../../tasks/inner/019-windows-watch-qa.md) を参照する。M4のシンボリックリンクは作成権限がなく保留。
2. 配布用の梱包、インストール、初回の操作とアンインストールは下記の固定候補で再確認する。既存の内容の保護、スクリプト単独での挙動、手元のアーカイブからの確認を含める。
3. 公開された実際のURLからの取得と実行は、[公開後の確認](#公開後の確認)を参照する。

## 元のアーカイブと配布用ファイル

[ビルドの入力を保存したM3](https://github.com/masahide/kakikake/commit/b76685f0ee7858c3bde6c70cb29923bd22f0cfdf) と [Windows M4](https://github.com/masahide/kakikake/commit/5666af698389a72f9c0d6c581c29be1470e4f9aa) を使う。元のアーカイブは実行ファイルと `README-ja.md` の2ファイル。配布用は同じ2ファイルに `THIRD-PARTY-NOTICES.txt` を加えた3ファイル。アーカイブ名を分け、変更していない実行ファイルと案内を展開してバイト列を比較した。表示本文中にある元のアーカイブのハッシュと、配布用のアーカイブのハッシュは異なる。

| 配布用ファイル | バイト数 | SHA-256 |
| --- | ---: | --- |
| `kakikake-v0.1.0-preview.1-windows-x64.zip` | 5,109,690 | `c3714eab7c2e1705422d321dab496d3dbec0b1580e2d799f906ecb4a9c734ca7` |
| `kakikake-v0.1.0-preview.1-ubuntu-x86_64.tar.gz` | 5,794,348 | `b493e17b6f7e42219d929445455bbac93f366b0dfe176f083fef8e10afc119e0` |
| `kakikake-v0.1.0-preview.1-macos-arm64.tar.gz` | 5,226,746 | `9d8aac56dbe48f80f16a74256316d3b848810d32dbcf2aef925e3cb031d1d9c4` |

| 内容 | SHA-256 |
| --- | --- |
| Windows の実行ファイル | `0c3674c154daae013e3d889bd27e95eb737bd6e478cb364628f1f7d540c1cced` |
| Ubuntu の実行ファイル | `234d7da3da26cb913d423b74b67bc59ade3d21142496ba6d52935e920f2667e4` |
| Mac の実行ファイル | `7831090f051d2ce5c110d1949fe3af61ec8d7e40555a7f4dd6c7ada6236198bc` |
| [Windows の案内](https://github.com/masahide/kakikake/blob/v0.1.0-preview.1/docs/live-watch-windows.md) | `3cbd8c2fa3a31d1f5993b628257fbb092d56d009d5583afd9fca6fadd7bf82cf` |
| [Unix の案内](https://github.com/masahide/kakikake/blob/v0.1.0-preview.1/docs/live-unix.md) | `691b03f4a98f7a70a6c4755293f29d255993bfe81e1b024c9bba0b0e032d770c` |
| 共通の第三者表示（3,430,285バイト） | `e340d09a864c433bd5b5765e33a951b761543cbb05d87934eab601bdbc8b8f89` |

配布に使うのは上記アーカイブ3個、インストール・アンインストールのスクリプト各2個と、それら7個の `SHA256SUMS`。実行ファイルにキー、同期設定、作業メモ、試験データ、ビルドキャッシュ、デバッグ情報の別ファイルを添えない。照合はファイルの同一性を確かめる。配布者の署名・公証は行っていない。

| インストール・アンインストール・照合 | 固定した SHA-256 |
| --- | --- |
| [当時の install.ps1](https://github.com/masahide/kakikake/blob/v0.1.0-preview.1/install.ps1) | `cb657eada869636a1e8146c41e29841f0f3fa079c7022bc12dffcbec20a9b32f` |
| [当時の uninstall.ps1](https://github.com/masahide/kakikake/blob/v0.1.0-preview.1/uninstall.ps1) | `2f75fb1c4c71394afe2fa0b6f14df11db52bbeba3a95a9dffb8f01bc4aa707d6` |
| [install.sh](../../install.sh) | `31dbcf78ee6f0dfcb147ecf1bf4e897b2a6aef47f70461111d86acc8b5550a4d` |
| [uninstall.sh](../../uninstall.sh) | `8e5c8cfe258f1083fb3c133a586b9f85443bf74de3791ff8151a83f56f1032eb` |
| `SHA256SUMS` | `e9d428776eaad952b5b726f63e25adab7372d55ae0d3a1ea0101ce3473ca96f2` |

## 依存資材の表示

[内021の点検](../../tasks/inner/021-third-party-notices.md)で、対象の通常依存100件、ビルド・手続きマクロ専用16件、Rust 1.101.0、SQLite や AWS-LC 等の表示を収集した。原本に対し2,524件の参照と500件の本文を照合した。第三者の表示には各配布元の権利者情報が含まれる。Kakikake 自体に新たなライセンスは付与していない。

- Windows は静的リンク。実行ファイルと識別情報が一致する PDB から MSVC 14.44.35207 の `libcmt` と `libvcruntime`、Windows SDK 10.0.26100.0 の `libucrt` を確認した。DLL・ライブラリ単体や開発ツールを同梱していない。[Microsoft の配置方法](https://learn.microsoft.com/en-us/cpp/windows/deployment-in-visual-cpp) と [Build Tools の利用条件](https://visualstudio.microsoft.com/license-terms/vs2022-ga-diagnosticbuildtools/) を参照した。個別契約への適合や再頒布の権利はビルド結果から認定していない。
- Mac の objc2 関連2件には独立した表示ファイルがない。配布元の宣言・既存の表示と宣言上の選択肢の一つである Apache-2.0 共通本文を区別して収録した。Unix の OS・SDK の起動用オブジェクトを含む全ての最終リンク入力の一覧はない。法的な適合性の判定は含まない。

## インストールとアンインストールの技術確認

Windows では [内020](../../tasks/inner/020-windows-install.md)・[内022](../../tasks/inner/022-windows-uninstall.md) の後に、[内023](../../tasks/inner/023-windows-release-files.md) で第三者表示を加えたパッケージを確認した。実装回帰は PowerShell 7 で131件、Windows PowerShell 5.1で129件が通過。[W1 の独立QA](../../tasks/inner/026-windows-install-qa.md) では未作成のデータフォルダの親を指定したときの拒否が不足し、差し戻し。W1 は配布しない。既存の原本とデータフォルダは保持された。サンドボックスでは一部の自動記録・停止確認が成立せず、通常ユーザーで同梱の保存例を再確認した。

初回の取得方法は `Invoke-RestMethod -UseBasicParsing` を使う形に短縮。Windows PowerShell 5.1 と PowerShell 7 の64ビットバージョンでローカルの応答を使い、テキスト・バイナリ扱い・転送先からの取得のいずれも両スクリプトの内容が一致した。デモ出力は両方の PowerShell で子プロセスのコードページ932・65001の条件とも UTF-8 で取得できた。ファイルを保存する同梱例はプロセスごとの引数リストと環境指定を使うため PowerShell 7 が必要。

[W2の実装回帰](../../tasks/inner/028-windows-management.md)では管理予定先の親も含めて保護し、短い1行からの起動を確認した。PowerShell 7 で176件、5.1で174件が通過。5.1ではフォルダの名前付きストリームを作成する2件を実施していない。

[W2の独立QA](../../tasks/inner/029-windows-release-recheck.md)は両シェルで合格。各17条件でデータフォルダをインストール前とインストール後に指定し、まだ存在しないデータフォルダを含む親へのインストール・アンインストールも拒否された。短い1行、デモ、再実行、再インストール、使用中・アンインストール中断時の保全を確認。7では保存例の追記前と追記後を読み分け、停止後にインストール済みのファイルだけをアンインストールできた。試験専用の14領域と試験プロセスの残りは0件。W1の失敗とサンドボックスでの条件差は当時の原報告に残した。

Ubuntu・Mac では、取得前の固定アーカイブを渡す方法で、インストール時の照合からアンインストールまでを確認した。最初の実装では未使用でも `lsof` が検査自身を使用中と判定した。検査用に各ファイルを開き、子プロセスで検査用の記述子を閉じ、検査自身だけが検出される場合に進むように変更した。検査できない場合はアンインストールを拒否する。

- [U1](../../tasks/inner/024-unix-install-qa.md) は第三者表示を含む各48件。指定先とデータフォルダの重複にも対応した [U2](../../tasks/inner/025-unix-release-qa.md) は各56件の責任者試験を通過したが、独立QAでUbuntuは98件合格・3件差し戻し・3件保留、Macは99件合格・6件差し戻し・3件保留。両OSで区切りや `.` の違いによるデータフォルダの見落とし、Mac では大小文字や濁点の表記差によるデータフォルダ・アンインストール中断の見落としがあった。U2 は配布しない。
- [U3](../../tasks/inner/027-unix-release-recheck.md) では既存のディレクトリの実体を比較し、まだ存在しないデータフォルダについてもインストール先と親子の関係にあれば拒否。データフォルダに `..` があれば停止する。アンインストール中の退避場所をファイルシステム上で同じ表記差を吸収できる名前にした。責任者の回帰は Ubuntu 86件、Mac 100件が通過。Mac では合成・分解表記と大小文字が同じ実体を指す条件も含めた。取得失敗・破損や競合はローカルで応答を代替して確認した。
- [U3の独立QA](../../tasks/inner/027-unix-release-recheck.md) は Ubuntu 113件、Mac 117件が全て合格。U2の差し戻し・保留を解消した。アンインストール途中の別表記では退避した4ファイルを保持し、再インストールも拒否した。別の兄弟フォルダは利用できた。責任者側では手元の固定スクリプトを返す形で案内の1行を実行し、取得が失敗し空の応答が返る場合もパイプ全体が失敗として終わることを確認した。
- 両OSで別途、自動記録中のアンインストール拒否と自動記録の継続、正常停止、同梱の最初の例を確認した。Ubuntu は bash、Mac は zsh で、上書き前の内容と追記後の2行を読み分けた。アンインストールしても原文、履歴データベース、ローカルキー、同期キーが残ることを確認し、試験用に作成したファイルと空のフォルダを片付けた。端末の設定変更、キーの転送、日常利用領域でのアンインストールは行っていない。
- 同一利用者が処理中のフォルダを故意に入れ替える状況や、電源断による途中状態の自動回復は保証しない。独立QAの結果は各票で区別する。

## 配布内容と案内の照合

[内031の独立QA](../../tasks/inner/031-release-contents-qa.md) は配布候補8点と掲載文案の対応に合格した。実装者の梱包処理を使わず、実行ファイルと同梱案内を元のテスト用ビルド、表示を収集時の原本、スクリプトと初回手順を U3・W2 の検証用ビルドと照合。掲載文案の参照11件・操作6行が一致し、照合方法の確認に使った反例12件を検出した。ここでの合格は配布候補を手元で調べた結果で、公開URLや実機での動作確認、権利や利用範囲の判断は含まない。

## 公開前の確認

- 最初の点検時の `main` は `5666af6`。履歴8コミット、80ツリー、225種類のパス、327種類のファイル内容（全て UTF-8 テキスト）とコミット本文を調べた。初期5コミットの作成者情報は本人が表記を含む既存履歴の公開を許可。履歴の書き換えは行わない。ソース、設計文書、試験用コード、作業票、失敗や保留を含む試験記録も公開対象になる。
- 本体の内容と配布物を対象に、キー・トークンの書式、接続先・個別の試験名、個人のホーム等の識別情報、追加のバイナリや管理ファイルを点検した。検出候補には架空の例、拒否試験用の文字列、SDK のバージョン、置き換えたビルドパス、本体への参照があった。実際の認証情報・個別の試験先・本人のメモに該当するものは見つからなかった。未知の形式や全ての文字列の意味の自動判定はできない。
- 本体の参照は `main` のみ。タグ、既存のリリース、Issue・PR、コメント、マイルストーン、デプロイ、Actions のワークフロー・実行・成果物・キャッシュ、パッケージ、環境、フック、フォークは点検時に0件。Wiki、Pages、Discussions は無効。Projects の関連付けは現在の読み取り範囲外、ルールセットの照会は契約上の制限があった。権限を追加せず、設定を変更しない。
- [GitHubの公開範囲変更の注意点](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/setting-repository-visibility)を確認。公開後に作成された外部の複製を一括で回収することはできない。[Projects の可視性](https://docs.github.com/en/issues/planning-and-tracking-with-projects/managing-your-project/managing-visibility-of-your-projects)は個別に管理される。公開操作は本体のみに限り、非公開の同期試験先には行わない。

## 公開後の確認

2026-12-31 04:42 UTC に [v0.1.0-preview.1](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.1) をプレビューとして掲載した。タグの対象は [7b97795](https://github.com/masahide/kakikake/commit/7b977955c4576255111e326c0ffaefbbacbe9212)。このバージョンの [README](https://github.com/masahide/kakikake/blob/v0.1.0-preview.1/README.md#初めての方へ) と[インストール・アンインストールの手順](https://github.com/masahide/kakikake/blob/v0.1.0-preview.1/docs/first-use.md)から始められる。タグの時点では公開前の記録までを収め、実際の取得結果はこの後続記録に分けた。

- PM の承認後に既存履歴を維持し、本体の `main` へ通常のプッシュで43ファイルを反映。公開直前の履歴は9コミット、86ツリー、370種類のファイル内容で、バイナリなし。送信先と公開対象を確認し、本体だけを公開にした。非公開の同期試験先への操作は行っていない。
- GitHub Releases の下書きと公開後の両方で、本体、対象コミット、プレビューの指定、掲載文、8点の名前・サイズ・内容を照合した。公開後にタグが同じコミットを指すことを確認した。
- GitHub のログインを使わずに本体、プレビュー、初回案内のページを開き、タグから取得した README、初回案内、配布確認、Windows・Unix の同梱案内、インストール・アンインストールの4スクリプト、照合用コードの計10ファイルがコミットと一致した。公開された配布8点（合計16,191,431バイト）も全て公開前とバイト単位で一致。別に[読み取り専用の照合](#取得した8点を実行せずに確かめる)でも終了0を確認した。

| 環境 | 実際の公開URLを使った結果 |
| --- | --- |
| Windows x64、Windows PowerShell 5.1 と PowerShell 7.7 | 両方で M4 のインストール・再実行、デモ、アンインストールとその再実行が成功。インストール先のファイル数が4で、実行ファイルの SHA-256 が元のアーカイブと一致することを確認 |
| WSL Ubuntu 24.04 x86_64、bash | Linux 側の新しい場所で M3 のインストール・再実行、ヘルプ、デモ、アンインストールとその再実行が成功 |
| Apple Silicon Mac、zsh | M3 のインストール・再実行、ヘルプ、デモ、アンインストールとその再実行が成功。指定された端末で実施し、エージェントの転送は使わず接続終了 |

インストール・アンインストールスクリプトは案内の URL から取得し、実行直前に公開前の SHA-256 と一致することを追加で確認した。Windows は `Invoke-RestMethod` で取得し、照合した文字列を `Invoke-Expression` に渡した。Ubuntu・Mac は `curl` の出力を試験用に保存して照合し、`sh` に渡した。Unix の再実行では照合した同じスクリプトを使った。インストール先は各試験で新たに用意した専用の `KAKIKAKE_INSTALL_DIR`。利用者が普段使うインストール先を変更していない。

すべての環境で `--demo show r2 --lines 2-2` の「スマホで値段が見えない。商品名を短くしてみよう」が読めた。指定したデータフォルダは作られず、2回目のアンインストールは対象なしで完了した。試験用の各インストール先・一時ファイルを片付けた。前節までの機能試験と、公開後の取得・デモを分け、実データでの試用や端末の設定変更は行っていない。

## 再確認のための資料

- [表示の抽出](../../probes/third_party_notices.py)と[その前提](../../tasks/inner/021-third-party-notices.md#再実行)を確認し、元のアーカイブ3個と表示を用意する。アーカイブは `target/kakikake-m3` と `target/kakikake-m4`、表示は `target/inner-notices` に置く。
- 初回公開時の8点を生成するには、[当時のソースとスクリプト](https://github.com/masahide/kakikake/tree/v0.1.0-preview.1)で `python -I -B probes/release_assets.py --complete` を実行する。異なる既存ファイルの上書きはしない。圧縮ライブラリが異なるとアーカイブのハッシュが変わる場合がある。ハッシュが一致しないものは別の候補として確認する。
- [Windows インストールの回帰試験](../../probes/windows_install.ps1) ／ [Unix インストールの回帰試験](../../probes/unix_install.py)。公開URLからの取得試験と区別する。

### 取得した8点を実行せずに確かめる

このバージョンの [照合用スクリプト](../../probes/release_assets.py) と Python 3 がある場合は、取得した8点だけを専用のフォルダに置き、下記の `download` をその場所に置き換える。末尾の値は公開前に確認した `SHA256SUMS` 自体の SHA-256。手元に取得した一覧からこの値を作り直さず、別途確認した値を使う。

```sh
python -I -B probes/release_assets.py --verify-dir download --manifest-sha256 e9d428776eaad952b5b726f63e25adab7372d55ae0d3a1ea0101ce3473ca96f2
```

ビルドした端末の資材は不要。専用フォルダと直下8点の種類、名前と内容、一覧、アーカイブに含まれる実行ファイル・案内・第三者表示などを読み取りだけで照合する。成功は終了0、不一致や読めない場合は終了1、引数の誤りは終了2。途中のフォルダの差し替えや祖先のリンクは検査範囲外。配布者の署名を検証する機能はない。[内030の実装と回帰](../../tasks/inner/030-recheck-release-files.md)と[照合処理の独立QA](../../tasks/inner/032-verify-release-qa.md)を参照。

独立QAは実際のコマンドの97試行が期待どおりで、実物のリンク3条件はWindowsの作成権限がなく保留。別に責任者は通常のWindowsユーザーでハードリンクを含む8件の回帰を確認した。WSL Ubuntu の所有者専用の複製では、正常・ディレクトリへのリンク・ファイルへのリンク・ハードリンク・通常に戻した場合の順で終了0、1、1、1、0を確認した。Windowsの独立QAの保留は維持する。これらは配布したファイルの照合に限り、製品のファイル監視を試すものではない。
