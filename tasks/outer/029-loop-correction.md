# PMの中継を解消し、独立監視で運用を確かめる

- 状態 完了
- 優先度 体制
- 担当 外ループPM
- 依頼元 本人の依頼
- 関連 [内ループの直接管理](028-direct-management.md) ／ [担当と再開](https://github.com/masahide/kakikake/blob/5476e07477a3e542652947ab62a2d27af9d44f68/AGENTS.md) ／ [監視手順](https://github.com/masahide/kakikake/blob/5476e07477a3e542652947ab62a2d27af9d44f68/docs/outer-observer.md#pmが内ループの通信を中継していないか) ／ [判断記録](https://github.com/masahide/kakikake/blob/5476e07477a3e542652947ab62a2d27af9d44f68/docs/current-iteration.md#監視役への引き継ぎ)

## 目的と範囲

技術担当間の連絡にPMの稼働を要する構造を改める。PMは目的・価値・優先順位・体制・継続と公開判断に集中する。本人への操作案内は内ループが確認した手順を示す。個別の技術調査を引き取らない。

## 完了条件

役割、起動・更新の責任、停止と例外の解消条件を運用文書に反映する。監視役の手順再読・初回判定と、実際の直接依頼・返却を踏まえた再点検を受ける。観測できない範囲を適合と扱わず、本人へ変更と限界を伝える。

## 経過と結果

- 2026-12-31 04:26〜04:27 UTC　外ループPM　PM経由の定常転送を停止。個別のランタイム調査や手順を組み直して説明した点も見直す。監視役へ変更済みの手順の再読と適用を依頼。内ループ責任者から、進行中の判定を票で直接受け取り、後続は自分の配下で扱う旨を受領した。
- 2026-12-31 04:27 UTC　外ループ監視役の初回判定をPMが記録。変更された中継防止手順と定点欄を再読・受領。内026と内029でPMの中継を反復しており要是正。旧担当の結果の受領と、責任者から直属の担当への依頼・結果返却を分けて確認する。
- 2026-12-31 04:30 UTC　外ループPM　担当配置・依頼・差し戻し・停止と復旧条件を[開発ループ](https://github.com/masahide/kakikake/blob/5476e07477a3e542652947ab62a2d27af9d44f68/docs/development-loop.md)、[役割別の再開手順](https://github.com/masahide/kakikake/blob/5476e07477a3e542652947ab62a2d27af9d44f68/AGENTS.md)、[受け渡し](https://github.com/masahide/kakikake/blob/5476e07477a3e542652947ab62a2d27af9d44f68/tasks/README.md#依頼と返却の経路)、[内ループの引き継ぎ](https://github.com/masahide/kakikake/blob/5476e07477a3e542652947ab62a2d27af9d44f68/tasks/inner/README.md)と[今回の担当](https://github.com/masahide/kakikake/blob/5476e07477a3e542652947ab62a2d27af9d44f68/docs/current-iteration.md#担当セッション)に反映。[監視役の手順](https://github.com/masahide/kakikake/blob/5476e07477a3e542652947ab62a2d27af9d44f68/docs/outer-observer.md)に追加された中継防止と定点の記録欄を保持した。旧担当は内029に返却し、責任者が上位票で直接受領。直属の2担当への新しい依頼を別に点検するよう監視役へ依頼。
- 2026-12-31 04:37 UTC　専用の監視役が、PMによる通常中継への依存を是正済みと再判定。根拠は04:27以降の[責任者による受領記録](028-direct-management.md)、[実装](../inner/030-recheck-release-files.md)と[独立QA](../inner/031-release-contents-qa.md)の担当票、PMの可視行動。依頼、受領、進捗確認、結果返却、責任者の最終受領がPMを介さず成立した。過去に見えなかった指示の原文についての判定は変更しない。
- 2026-12-31 04:39 UTC　外ループPM　責任者による同じ独立QAの再開と[追加判定の受領](../inner/032-verify-release-qa.md)も確認。別セッションの配下は自動で移らない。移行時は旧票を読み、後続だけを直属で開始する。新体制で実際に不合格になった場合の差し戻しは未観測。発生時には独立した判定を維持し、再依頼経路も監視対象とする。公開可否と本人への効果は別判断。
