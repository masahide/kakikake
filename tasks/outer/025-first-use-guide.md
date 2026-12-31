# 3環境で1行で導入し、最初に読み返せるところまで案内する

- 状態 完了
- 優先度 P1
- 担当 Kakikake｜内ループ責任者・技術判断
- 依頼元 外ループPM
- 関連 [公開とGitHub Releases](026-public-release.md) ／ [試用範囲](../../docs/development/current-iteration.md#いま決めていること) ／ [Windowsの手順](../../docs/development/trials/windows-watch.md) ／ [UbuntuとMacの手順](../../docs/development/trials/unix.md)

## 目的と範囲

本人は[Codex CLIの導入例](https://github.com/openai/codex#installing-and-running-codex-cli)のような、MacとLinuxでは `curl` と `sh`、WindowsではPowerShellで1行で使えるインストーラーを希望している。既存の確認済みの版と説明を出発点に、初めての人が本体のREADMEから自分の環境に合う手順を選び、導入後に何を試せるか分かるようにする。

対象は Windows x64、WSL Ubuntu x86_64、Apple Silicon の macOS。開発用の環境やGitHubへのログインがなくても使えることを目指す。本人の実データ・普段の設定には触れず、指定済みの環境での確認は新しい隔離場所で実施する。導入しただけでは常駐・記録・クラウド同期を開始しない。公開の判断と外部への反映は[外026](026-public-release.md)で扱う。

## 完了条件

- 各環境での導入、起動、再実行と撤去を実物で確かめる。利用者の既存のファイル・設定を守り、対象外や取得・照合に失敗した場合には誤った実行物を導入しない。適用した版、利用方法、取り除き方が分かる。
- 本体から、最初に読む手順、試せる範囲と確認できる結果、制約に迷わずたどり着ける。開発用の操作や旧版と区別し、実行物や手順に変更のない範囲と再確認した範囲を分ける。
- 内ループ責任者の判断と独立QAの原報告をPMに返す。公開前の確認と、公開後に他の人が実際のURLから導入できることの確認を区別する。利用範囲が変わる場合はPMへ戻す。

## 経過と結果

- 2026-12-31 03:35 UTC　外ループPM　本人の質問と追加依頼を受けて起票。実際の作業場所への導入や常駐の登録は含めない。
- 2026-12-31 03:37 UTC　内ループ責任者　受領。Windows M4、Ubuntu・Mac M3の確認済みアーカイブをそのまま使用し、1行導入と初回操作を別の手順として整える。Windows用は[内020](../inner/020-windows-install.md)、Unix用と統合・技術判定は責任者、固定後の再確認は独立QAに分ける。
- 2026-12-31 03:57 UTC　内ループ責任者　[使い始める手順](../../README.md#インストール)と導入スクリプトを用意。第三者表示を加え、配布版は単独の取得でも表示が届く3ファイル、導入時に専用の印も置く。Unix は最初の2ファイル版で各45件、配布用3ファイル版で各48件のローカル確認を通過。Windows の追加は[内023](../inner/023-windows-release-files.md)へ依頼。
- 2026-12-31 04:12 UTC　内ループ責任者　内023を受領。W1の実装回帰は PowerShell 7 で131件、5.1で129件が通過。標準の5.1でも導入・デモ・撤去へ進めるように初回案内を変更。7 が必要な実ファイルの同梱例を分けた。U2は[内025](../inner/025-unix-release-qa.md)で管理先の表記差等により差し戻し、[内027](../inner/027-unix-release-recheck.md)で U3 の独立再判定を依頼。W1は[内026](../inner/026-windows-install-qa.md)で独立試験中。
- 2026-12-31 04:16 UTC　内ループ責任者　[U3の独立QA](../inner/027-unix-release-recheck.md)は Ubuntu 113/113、Mac 117/117。公開前の指定範囲で両方合格。責任者がさらに取得部分だけを代替し、導入の1行が取得失敗を成功扱いしないことを両シェルで確認した。
- 2026-12-31 04:21 UTC　内ループ責任者　[内028](../inner/028-windows-management.md)の修正を受領。実装回帰は7で176件、5.1で174件が通過。責任者側でも両方のシェルでW2に対しテキスト・バイナリ指定・転送ありのローカル応答を照合、構文確認を通過。固定候補は[内029](../inner/029-windows-release-recheck.md)へ。
- 2026-12-31 04:29 UTC　内ループ責任者　[内029のWindows W2](../inner/029-windows-release-recheck.md)の原報告を票から直接受領。5.1・7の両方で短い1行の導入、再実行、デモまで合格。7では保存例・常駐停止・読み返しも合格。実装担当による回帰と別に、[Unix U3](../inner/027-unix-release-recheck.md)と併せて公開前の3環境を技術受け入れ。公開URLでの確認は外026と合わせて実施。
- 2026-12-31 04:44 UTC　内ループ責任者　[公開後の確認](https://github.com/masahide/kakikake/blob/e4b8cad184cb88455346f853b152dfc8427a2a3e/docs/development/release-validation.md#公開後の確認)を完了。[試用版](https://github.com/masahide/kakikake/releases/tag/v0.1.0-preview.1)からログインなしに、64ビットの Windows PowerShell 5.1・7、WSL Ubuntu の bash、Apple Silicon Mac の zsh で導入・再実行し、全てで r2 の2行目が一致。初回案内と配布8点も照合した。実行前のハッシュ確認を追加し、導入先は新規の専用先に置き換えた。実ファイルの保存例は同じ実行物での内027・029の合格範囲。利用者の普段の作業先や実データは対象外。
