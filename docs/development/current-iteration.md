# 試用範囲と検証結果

**今回の問い**　引き継ぎを書かずに離れた仕事へ、翌朝、根拠を持って戻れるか。今の道具で再開できる場面では、手順を増やさない。原文に残った案を実施済みの結果と誤認したり、本人の保存を妨げたりすれば、機能が動いても見直す。

## いま決めていること

[作業フォルダを登録](../guide/first-use-ja.md)し、[以前の文章を検索](../guide/README-ja.md#以前の文章を探す)できる。作業ファイルは平文で残る。GitHub 同期を指定すると初回から送信し、過去のコミットに暗号文が残る。

開発ビルドでは、Vim などの[同名ファイルの置換保存](../guide/sync-ja.md#同名ファイルの置き換えと競合)は既定で同じファイルへの編集として記録する。確認が必要な場合は、ファイルまたはフォルダごとに `replacement hold` で指定する。[Issue #2](https://github.com/masahide/kakikake/issues/2) に設計と確認条件を記録した。

### バージョンごとの検証条件

| 対象 | 確認できたこと・制約 | 未確認点と参照先 |
| --- | --- | --- |
| 仕事の再開 | 本人が仕事に戻りやすくなったかは**未判定**。試験課題で原文に戻れた事例はある | いつもの道具で詰まった後、当時の原文を読んで次の行動が変わった実例。断念や誤認も含める |
| M3 | [M3 の実機試験](./live-maintenance-validation.md)では、Windows・WSL Ubuntu・Mac で作業場所と履歴データベースを分け、テストファイルを同期した | Windows M3 の自動記録中に保存が競合した。[日常利用](../design/user-spec.md#試作と日常利用の境界)に向けた長期運用は未確認 |
| Windows M4 | [Windows M4 の手順](./trials/windows-watch.md)ではローカル NTFS 上で同期先を登録せず、自動記録中にメモを保存・追記した。別ファイルへの置換は元のバージョンに自動で結び付けない | [保存への影響](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/023-save-interference.md)が出たら自動記録を止める。すべてのエディタや保存方法での挙動は未確認 |
| Windows の保存 | [M3](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/017-m3-qa.md)で拒否されたWindowsの保存を[M4](./live-windows-watch-validation.md)で再確認。[独立QA](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/019-windows-watch-qa.md)は65合格・失敗0・保留1。自動記録なしを含む13,096回の保存で再試行なし | 保存中の検索は一部結果になり得る。保存後は手動の再操作なしで最後のバージョンを確認。Windowsのシンボリックリンクは作成権限がなく未確認 |

[WindowsとMacの2台](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/006-two-pcs.md)と、Windows上の[WSL Ubuntu](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/022-wsl-github.md)で、非公開GitHub試験先を介したメモを照合した。Macの同期停止中は未確認と表示され、再開後に3環境の作業ファイルと全1,032件のバージョンIDが一致した。3日間の作業順を短時間で再現した結果で、日常利用の継続性や本人への効果は未判定。WSLでは普段の対話シェルから既存のSSHエージェントを使えた。テスト用の同期キーは削除済みで、この試験ブランチの履歴は残るが続きからは復号できない。[配布停止後の完全消去](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/012-erasure.md)は保証できず、[実GCS](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/010-gcs.md)は未確認。

## 配布

[インストールとアンインストール](../../README-ja.md#インストール) ／ [ビルドとテスト](./build-ja.md) ／ [配布ファイルの確認](./release-validation-ja.md)

<a id="今回の委任と優先順位"></a>

## 過去の検証項目

| 当時の優先度 | 項目 |
| --- | --- |
| 区切りで保存 | [追加開発のコミットとプッシュ](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/024-save-milestone.md)。Windowsの保存対策と独立QAの判断がそろった時点で本体へ反映し、後で確定する検証記録も区別して扱う |
| P1 インストール後の起動 | [ユーザー単位の PATH 設定と取り消し](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/032-command-path.md)。Windows・Mac・Linux でのインストールとアンインストールと、その場で使える短い案内を優先する |
| P1 インストール | [3環境での1行インストールと最初の案内](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/025-first-use-guide.md)、[インストールしたものだけを取り除く手順](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/027-uninstaller.md)、[本体の公開とGitHub Releases](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/026-public-release.md)。手元での確認と公開したURLからの結果を分ける |
| P1 | [Windowsで保存を妨げないこと](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/023-save-interference.md)、[長いパスでの参加](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/004-git-path.md)、[リンクの独立QA](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/005-link-qa.md)、[物理PC間の往復](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/006-two-pcs.md)、[復元と取り出し](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/007-recovery-export.md)、[障害時の回復](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/008-interruption.md)、[隔離した編集の扱い](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/009-quarantine.md) |
| P1 追加 | [WSLのUbuntu 用ビルド](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/020-wsl-ubuntu.md)、[macOS 用ビルド](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/021-macos.md)。[WindowsとMacは物理2台での往復](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/006-two-pcs.md)を確認する。[WSLから既存の非公開GitHub試験先への送受信](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/022-wsl-github.md)は、同じPC上の追加クライアントとして確認する |
| P2 | [実GCS](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/010-gcs.md)、[容量と保持期間](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/011-retention.md)、[完全削除の範囲](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/012-erasure.md)、[長時間の自動記録と再起動](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/013-endurance.md) |
| 余力時 | [振る舞いを保つリファクタリング](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/014-refactor.md) |
| 利用時の観察 | [中断の観察](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/015-interruptions.md)、[本人への効果](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/016-resume-impact.md)、[いつもの道具との比較](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/017-alternatives.md)、[日常利用の判断](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/018-adoption.md)、[優先順位の見直し](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/019-priorities.md) |

## 次に何を見て判断するか

**仮説**　現在のメモでは不足する朝に、上書き前の一行があれば、本人が妥当な次の一手を選べる。まず[普段の中断](./memory-product-comparison.md#普段の中断を観察する)を手がかりにする。本人がすでに知っている例からでもよい。約10回は傾向を見る目安で、開発を依頼するための条件にはしない。

中断時には作業を増やさない。再開後に分かる範囲で、最初に詰まった場所、[原文を読む前後の行動](./resumption-experiments.md#当時の原文を読んだ前後の比較)、準備と再開の負担を比べる。原文や画面は集めない。

| 観察が示すこと | 検討すること |
| --- | --- |
| いつもの道具で進める、または現在のバージョンで足りる | 追加投資を止める。見つけ方だけが障害ならそこに絞る |
| 上書き前の一行で誤った作業を避けられる、または着手できる | その一行を本人が発見できるかに絞って、今の一覧と別の案を比べる |
| 元のPCではすぐ進めるが、もう一方で詰まる | 未着と見落としを切り分ける。効果に関係する方を優先する |
| 原文に判断理由が残らない、準備や保存の負担が増える | 仮説を見直して対象を狭める。記録の義務化や常時収集で埋めない |
| 本人の観察がない、原因が特定できない | 未判定を維持する。技術試験の件数を採用理由にしない |

## 進行記録

| 記録 | 判断と参照先 |
| --- | --- |
| 読み取り試作 R1〜R4 | [当時の進行記録](./r1-r4.md#進行記録)と[初見での探索](./r1-r4.md#正解を伏せた探索試験)を保存。本人の再開の成否は未測定 |
| 実ファイルの試作 | [検証記録](./live-validation.md#試用zipの検証)。rc3p2 の試験には独立した作業領域のテストファイルを使用。GitHub実通信と強制終了試験は別ビルドの結果 |
