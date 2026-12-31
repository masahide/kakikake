# Windows PowerShell 5.1 のインストールとアンインストールの修正

[インストールと起動確認](../../README.md#初めての方へ) ／ [アンインストール](../../README.md#アンインストール) ／ [判断と試験記録](../../tasks/outer/030-windows-powershell-compat.md) ／ [以前の配布記録](./release-validation.md)

## 適用範囲

Windows のインストール・アンインストールスクリプトを [v0.1.0-preview.2](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.2) に更新した。以前に `OSArchitecture` のエラーで止まった場合は、[インストール手順](../../README.md#インストール)のコマンドでやり直せる。実行ポリシーやプロファイルを変更する必要はない。取得元を確認できない場合や、端末側の設定で処理が拒否された場合は中止する。

| 対象 | 今回の扱い |
| --- | --- |
| Windows 用の `install.ps1` と `uninstall.ps1` | `irm -UseBasicParsing` と `iex` の1行で使用。機種の判定を更新 |
| Windows の本体と同梱物 | [以前のバージョン](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.1)の M4 ZIP を取得する。実行ファイル、案内、第三者表示と SHA-256 に変更なし |
| すでにスクリプトでインストール済みの M4 | デフォルトのフォルダと印は `v0.1.0-preview.1` のまま。再実行時は同じインストールを確認し、修正後のスクリプトでそれを取り除ける。追加ファイル、変更・移動や使用中のファイルがあれば停止する |
| ほかのバージョン・手動展開・利用者のファイル | 自動アンインストールの対象外。メモの原本、記録、キー、設定は残す |
| Mac・Ubuntu | M3 とインストール・アンインストールスクリプトを維持。変更・再インストールなし |

[Windows 用の保存例](./trials/windows-watch.md)は PowerShell 7 とローカル NTFS の新しいフォルダを使い、同期先を指定せずに実施した。インストール・内蔵デモ・アンインストールは64ビットの Windows PowerShell 5.1 でも確認した。試用範囲の拡大や実行ファイルの再ビルドは行っていない。

## どこで止まったか

公開済みの [修正前のインストール](https://github.com/masahide/kakikake/blob/v0.1.0-preview.1/install.ps1#L8)と[修正前のアンインストール](https://github.com/masahide/kakikake/blob/v0.1.0-preview.1/uninstall.ps1#L8) は、対象のファイルを開く前に `[Runtime.InteropServices.RuntimeInformation]::OSArchitecture` を評価していた。参照した型のプロパティを読めないと、[厳格モード](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/set-strictmode?view=powershell-5.1)の下で `PropertyNotFoundStrict` が発生し得る。

- 本人から報告されたのは Windows PowerShell 5.1 でのインストール失敗。別の5.1では `X64` が返った。本人のセッションでどの型を参照したか、なぜ読めなかったかは未特定。本人がアンインストールや7でも失敗したという報告はない。
- [以前のバージョンの独立確認](../../tasks/inner/034-powershell-repro-qa.md)では、プロファイルを読み込まない新規の5.1・7では両方が機種判定を通過。各試験用プロセスで短い型名が同じ、当該プロパティのない型を先に定義すると、旧スクリプトを変更せずにインストール・アンインストールとも同じエラーを再現した。標準型の値は `X64` のままだった。
- 上記の型は条件を模擬するために用意したもの。以前の[通常条件での合格](../../tasks/inner/029-windows-release-recheck.md)と、今回のプロパティ欠落条件での差し戻しを両方残す。本人のプロファイルや個人の設定は調べていない。

## 機種判定とスクリプトの互換性

[インストール](../../install.ps1)と[アンインストール](../../uninstall.ps1)は Windows、64ビットのプロセス、PowerShell のバージョンを確認してから、Windows の [IsWow64Process2](https://learn.microsoft.com/en-us/windows/win32/api/wow64apiset/nf-wow64apiset-iswow64process2) を呼ぶ。呼び出しが成功し、プロセス側が非エミュレーションを示す0で、ホスト側が [AMD64 の 0x8664](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#machine-types) の場合だけ続行する。API が利用できない場合も停止する。Windows on Arm 上の x64 アプリからも x64 と見える場合がある [GetNativeSystemInfo](https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getnativesysteminfo) や、ポインタの幅だけでホストの機種を決めない。

[Microsoft が示すこの API の対応範囲](https://learn.microsoft.com/en-us/windows/win32/api/wow64apiset/nf-wow64apiset-iswow64process2#requirements)はクライアントでは Windows 10 バージョン 1709 以降。過去の Windows の全バージョンでの動作は検証していない。端末での型の追加や API の呼び出しが許されない場合は、保護設定を変えずに停止する。

両シェルで `irm` と `iex` はそれぞれ `Invoke-RestMethod` と `Invoke-Expression` の標準の別名。5.1 の [Invoke-RestMethod](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/invoke-restmethod?view=powershell-5.1) に対しては、応答を取得する際のページ解析を避けるために `-UseBasicParsing` を残した。これらの1行は取得したスクリプトを実行する。配布者の署名・公証はない。

## 公開前の固定候補 W3

| ファイル | バイト数 | SHA-256 |
| --- | ---: | --- |
| `install.ps1` | 24,070 | `aa683729f00ed8bfe8ae27f1a0260f6f5633e11b789fa66a20da28016e500f29` |
| `uninstall.ps1` | 17,374 | `153774f9a90db932b006fe549a4154093459c420eafcd814abd97c82029dbc52` |
| `SHA256SUMS` | 158 | `8e8bc1f89f24cdf1b9589946225b8233a4b846ad2c0dbb5554aa66fd2bfec6aa` |

一覧には上記スクリプト2本を載せる。実行ファイルは初回公開時の `kakikake-v0.1.0-preview.1-windows-x64.zip` を取得し、従来と同じ `c3714eab7c2e1705422d321dab496d3dbec0b1580e2d799f906ecb4a9c734ca7` と照合する。両スクリプトで本体のバージョンを指定する行から末尾まで、以前のバージョンとバイト単位で同一。

- [実装と回帰](../../tasks/inner/033-powershell-compat.md)では Windows PowerShell 5.1 の198件、PowerShell 7 の200件が通過した。実際の32ビットの 5.1では両操作を拒否した。Windows on Arm、エミュレーション、照会失敗などは戻り値を模擬した。Arm 実機では確認していない。
- 責任者は上記プロパティがない型を用意した5.1・7の新規プロセスに、固定候補の本文を直接渡した。公開済みの M4 ZIP の取得・インストール、修正前のアンインストールがエラーで止まった後の4点の保全、再インストール時の印の一致、デモの指定行、修正後のスクリプトでのアンインストールとその再実行を確認。試験前後の実行ポリシーと PATH は同一だった。5.1 の試験準備でポリシーの照会用モジュールを自動で読み込めず、その試験用プロセスでは標準モジュールを明示して再確認した。
- [公開前の独立QA](../../tasks/inner/035-powershell-candidate-qa.md)は、短縮した1行と手元の応答で5.1・7とも各83試行が期待どおりだった。通常時も、修正前のスクリプトが失敗した直後の同じプロセスでも、修正後のスクリプトはインストール・デモ・アンインストールに成功した。修正前のスクリプトでインストールした4点は修正後のスクリプトで再確認・アンインストールできた。使用中、破損した ZIP、追加・変更したファイル、複製やデータフォルダとの重複を正しく拒否した。7の予備試験で試験側が空のインストール先を指定した場合も停止した。案内はインストール先変数を未設定とする前提で両シェルの条件をそろえた。

以上から、固定した Windows 用3点を従来と同じ試用範囲で配布可能と技術判定した。公開先の実物による確認は別に記録する。

## 公開後の確認

2026-12-31 05:25 UTC に [7423af1](https://github.com/masahide/kakikake/commit/7423af12f5d478742e8b5a164557ed5a3c44391c) を対象とする [Windows 更新したスクリプト](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.2) を掲載した。公開後の確認を、このタグに続く記録に分けた。

- 公開前の下書きと公開後の両方で対象コミット、掲載文、3点のサイズと SHA-256 が一致した。ログインなしで取得した3点も固定候補とバイト単位で一致し、下記の専用の照合機能で終了0を確認。README、初回手順、この修正記録、インストール・アンインストール、梱包処理もタグの6ファイルに一致した。
- GitHub で表示された README、初回手順、リリースのコード欄に、同じインストールとアンインストールの短い1行がそれぞれ1回ずつあることを確認。初回公開分のタグ、掲載文、8点のサイズ・照合値は維持した。
- 責任者は通常の新規5.1・7で公開スクリプトを取得し、実行直前に上記の SHA-256 を確認してから評価した。各専用先へのインストール、再実行、デモの指定行、アンインストールとその再実行まで成功し、試験先を片付けた。

### 掲載した1行そのものの独立確認

[内036の独立QA](../../tasks/inner/036-powershell-public-qa.md)では、公開済みのスクリプト、説明とコマンドを実行前に照合した。新規の各試験先で、案内の短縮した2行とデモの1行をそのまま実行した。通信先・応答・コマンドを代替していない。

| 実際のシェル | 通常の Windows x64 | 修正前のプロパティ参照エラーを再現したプロセス |
| --- | --- | --- |
| 64ビットの Windows PowerShell 5.1 | 成功 | 成功 |
| 64ビットの PowerShell 7 | 成功 | 成功 |

4条件ともインストール、同じ場所での再実行、デモの日本語の指定行、アンインストールとその再実行まで確認した。再実行時はインストール済みのファイルを保持し、アンインストール時は対照ファイルを保持した。事前に複数条件をまとめて起動したときはシェルの起動前にアクセス拒否があり、専用先は未変更。権限や実行ポリシーを変えずに各シェルを個別に起動して確認した。本人の実際のセッション・普段のインストール先では試していない。

**最終判定は4条件とも合格。** 公開先の照合は前後一致し、試験用の原本、データフォルダ、別フォルダの対照12点は変更なし。試験用の専用先は全て片付けた。以前のプロパティ参照で止まった場合も新しい手順で試せる。以前のインストール済みのファイルを削除したり端末の設定を変更したりする必要はない。

## 梱包と再照合

[梱包処理](../../probes/release_assets.py)では Windows の更新分3点と初回8点を分けた。新しいスクリプトを初回の8点に混ぜたパッケージの作成は拒否する。初回8点の照合に使うコマンドは[当時の記録](./release-validation.md#取得した8点を実行せずに確かめる)にある。更新分3点だけを入れた専用フォルダを `download` とすると、次の2行目で取得物を実行せずに照合できる。生成は配布担当だけが行う。

```sh
python -I -B probes/release_assets.py --windows-scripts
python -I -B probes/release_assets.py --windows-scripts --verify-dir download --manifest-sha256 8e8bc1f89f24cdf1b9589946225b8233a4b846ad2c0dbb5554aa66fd2bfec6aa
```
