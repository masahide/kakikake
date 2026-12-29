# 「昨日、何やってたっけ？」は、既存の製品でどこまでできるか

2026年12月29日 調査　｜　比較対象は [「考えた続きから、始められる。」の構想](./concept.md)

## 結論

**AIに作業の再開を助けてもらう場面で最も近いのは [Contextberg](https://contextberg.com/ja) だった。** 人が割り込み前の仕事を思い出し、確認済みのことと残った作業を見分け、普段のAIに続きを相談するところまで重なる。朝の振り返りを主な目的にするなら、まず既存製品を試す価値がある。

一方、[Basic Memoryの再開手順](https://docs.basicmemory.com/integrations/skills)は、人が残したMarkdownをたどって作業に戻る。少ない記録で再開する方法にも、すでに選択肢がある。

**独自に作る価値を検証したいのは、昨日の結果をAIが知らない朝だ。** 足りない情報を一つだけ本人に聞き、本人の答えとAIの推測を区別して、次の作業に戻れるか。昨日の記録と今朝の思い出しにかかる手間を合わせて比べたい。

[コンセプト](./concept.md)のもう一つの軸は、**AIを一度も使わずに、自分で選んだクラウドへ暗号化して保存し、自分の端末間で同期できること**。この場面では、CLIで扱えるrcloneや、普段のクラウドに暗号化して保存できるCryptomatorなども比較対象になる。

以下は各製品の公式資料、公開リポジトリ、デモの説明に基づく。実機での比較や精度測定は行っていない。資料に記載のない機能は有無を断定しない。

## AIを使わない日の比較

「AIと会話しなくても操作できる」「AIモデルを導入しなくてよい」「保存先を自分で選べる」は、それぞれ別の条件になる。

| 比較対象 | 確認できたこと |
| --- | --- |
| [Basic Memory のCLI](https://docs.basicmemory.com/local/cli-basics) | AIとの対話を経ずに、`bm tool write-note` で記録し、`bm tail` で最近の更新、`bm grep` でキーワードを探せる。標準のローカル環境では[埋め込みモデルにAPIキーは不要](https://docs.basicmemory.com/concepts/semantic-search)。一方、[v0.24以降は意味検索を無効にする設定がなく、初回起動時に埋め込みを生成する](https://docs.basicmemory.com/reference/configuration)。 |
| [Contextberg](https://contextberg.com/ja/how-it-works) | タイムラインは本人が画面で確認できる。同じ開発元の別プロジェクト [agent-history](https://github.com/contextberg/agent-history) にはCLIがある。主な用途は会話履歴ビューアーの起動、設定、状態確認。任意のファイルの暗号化と同期をCLIだけで完結する手順は今回確認できなかった。 |
| [rclone](https://rclone.org/) と [crypt](https://rclone.org/crypt/) | 複数のクラウドを共通のCLIで扱い、選んだ保存先に送る前に暗号化できる。端末間で自分の資料を扱う人にとっての比較対象。 |
| [Cryptomator](https://docs.cryptomator.org/desktop/adding-vaults/) | デスクトップ版では既存のクラウド同期フォルダを暗号化したデータの置き場にできる。転送はクラウド側の同期アプリが受け持つ。 |
| [AxCrypt](https://axcrypt.net/) | 普段使っているGoogle Drive、OneDrive、Dropboxを保管先にできる。ファイルを端末上で暗号化してから送る。 |

**比べたい場面**　自分の2台に調査メモと商品一覧の画像をそろえる。テスト用の認証情報は1Passwordに置く。AIの契約やモデルの導入なしに、保管先の指定、暗号化、同期、検索、別のPCでの復元をCLIで完結できるか。メモに誤って書いた認証情報をどこで検出できるかも確かめる。他の人へのファイル共有は今回の比較対象から外す。

## 作業の振り返りで最初に比較したい3製品

### 1. Contextberg で作業に戻る

[公式デモ](https://contextberg.com/ja)では、席を離れる直前に直していた不具合について、テストは通ったが署名済みアプリでの再起動は未確認だと表示する。本人が画面で振り返ることも、CodexやClaude Codeから問い合わせることも想定している。

[バックグラウンドで作業を記録](https://contextberg.com/ja/how-it-works)し、[対象のアプリや記録項目を絞れる](https://contextberg.com/ja/blog/local-first-privacy-for-agent-memory)。[AIには必要な範囲の作業履歴を渡す仕組み](https://contextberg.com/ja/blog/mcp-local-memory-server-for-ai-agents)もある。ローカル保存や、AIが参照できる範囲の選択も競合する。

### 2. Pieces で昨日の根拠をたどる

[昨日のデバッグについて質問](https://docs.pieces.app/products/desktop/conversational-search/using-conversational-search)し、回答の根拠となった出来事を開ける。[タイムライン](https://docs.pieces.app/products/desktop/timeline)には判断や次の作業もまとまり、[外部のAIツール](https://docs.pieces.app/products/mcp)からも過去の作業を参照できる。昨日のファイル名や会話の場所を覚えていなくても質問できる点が重なる。

### 3. Basic Memory と短いメモで再開する

[自分で管理するMarkdownを複数のAIが読み書きできる](https://docs.basicmemory.com/start-here/what-is-basic-memory)。

公式の [`memory-continue` の手順](https://github.com/basicmachines-co/basic-memory/blob/main/skills/memory-continue/SKILL.md)には、再開する話題が分からないときに直近の記録をたどり、候補を本人に示す例がある。完了事項、保留事項、次の作業をまとめ、理解を確かめる。「試したこと・結果・次に試すこと」を一行ずつ残すだけでも、この手順でどこまで戻れるかを比べたい。

## ほかの製品と、すでに重なるところ

何を記録しておくかで、翌朝に答えられる問いが変わる。エージェントとの会話に実験案だけが残っていても、本人がブラウザで試した結果までは分からない。画面の履歴には結果が映っているかもしれない。一方、その実験を選んだ理由は本人のメモにしかないかもしれない。

以下のリンクは各機能の一次資料。MCPは、AIが外部の記録やツールを利用するための共通の接続方法を指す。

### 人が昨日の作業を思い出す

| 製品 | 公式資料で確認できたこと |
| --- | --- |
| [OpenAI Computer History](https://learn.chatgpt.com/docs/customization/computer-history) | ChatGPTのmacOS版で、許可したアプリやサイトの操作を要約。休憩前の仕事や昨日の進捗を質問できる。スクリーンショットや音声は履歴に含めない。 |
| [Screenpipe](https://screenpipe.com/resources/use-cases/personal-ai-memory) | 画面や音声の履歴に対して昨日の作業を質問できる。[CodexやClaudeからの参照](https://docs.screenpipe.com/mcp-server)にも対応。 |
| [Dayflow](https://www.dayflow.so/integrations/) | Mac上のタイムラインから進捗を下書きする。会議の記録だけでは承認されたと判断できない例を示し、未確認事項の明示を勧めている。 |
| [Claude Code のセッション要約](https://code.claude.com/docs/en/interactive-mode#session-recap) | 作業を離れて同じターミナルに戻ると、条件を満たす場合に会話の要点を一行で表示する。 |

### 開発の続きを別のセッションで始める

| 製品 | 公式資料で確認できたこと |
| --- | --- |
| [Codex のローカルメモリー](https://learn.chatgpt.com/docs/customization/memories?surface=app) | 有効にすると、対象の過去の会話から役立つ情報を抽出する。会話が終わっても反映までに時間がかかることがある。 |
| [Claude-Mem](https://github.com/thedotmack/claude-mem) | エージェントの作業を記録し、検索して再利用する。[要約の保存形式](https://github.com/thedotmack/claude-mem/blob/main/docs/public/architecture/database.mdx)には調査内容、学び、完了事項、次の予定が別々にある。 |
| [Munin](https://muninmemory.com/) | Claude CodeやCodexのセッションから、目標、見送った案、次の一手を引き継ぐ。[中断した調査やブランチ変更](https://muninmemory.com/features.html)も想定している。 |
| [Supermemory](https://supermemory.ai/docs/integrations/claude-code) | 会話を取り込み、関連する記録を次の依頼に添える。Claude Code、Codex、Cursorなどで同じリポジトリの記録を共有できる。 |
| [Entire](https://docs.entire.com/) | コミットにエージェントとの対話や操作を関連付ける。過去のセッション、文書、判断をプロジェクトの記憶として再利用できる。 |
| [GitHub Copilot Memory](https://docs.github.com/en/copilot/concepts/prompting-and-context/copilot-memory) | リポジトリについて覚えた事実の根拠を、利用時に現在のブランチと照合する。正しさは保証されず、再評価はCopilotの判断に依存する。 |
| [MemFork](https://github.com/memforkdb/memfork) | 根拠に指定したファイルの変更を検出し、再確認が必要な記録や前回以降の判断を引き継ぎ時に示す。 |

### AIを替えても知識を使えるようにする

| 製品 | 公式資料で確認できたこと |
| --- | --- |
| [Mem0](https://docs.mem0.ai/introduction) | 複数のセッションやツールをまたいで記憶を保存、検索するための基盤。 |
| [OpenMemory](https://github.com/mem0ai/openmemory) | Mem0の現行リポジトリでは、Claude Code、Codex、OpenCode間で選んだセッションを移すベータ版を提供。[旧セルフホスト版のMCPサーバーと管理画面](https://github.com/mem0ai/openmemory/blob/main/openmemory-archive/README.md)は保守を終了している。 |
| [Zep / Graphiti](https://help.getzep.com/v4/graph-overview) | 事実がいつ有効だったか、どの原資料から得たかを関連付け、変化を追う。 |
| [Letta](https://docs.letta.com/configuration/memory) | エージェントの記憶をGitで管理するファイルに保存。本人も内容を確認、編集できる。 |
| [Kagura AI](https://www.kagura-ai.com/) | 設計判断、不具合の原因、残る作業などをプロジェクト単位で残し、人や複数のAIが共有する。 |

## パン屋さんの例で、違いが出るかを試す

昨日、スマホで「くるみパン」の値段が隠れる原因を調べた。コードの差分はゼロ。AIとの最後の会話は「商品名を短くしてみましょう」。その後、急ぎのレビューに移った。

翌朝、**「昨日、何やってたっけ？」** とだけ自分のAIに聞く。パン屋の名前も、調査をしていたことも、こちらから先に教えない。どの場合も、今回のAIには調査の会話とレビューに移ったことを記したメモだけを許可する。

| 昨日の状況 | 今朝、期待する応答 |
| --- | --- |
| A　案が出たところで中断した。本人の返事は「まだ試していない」 | 結果が記録されていないことを伝え、試したか尋ねる。本人の返事を受け、商品名だけ短くするところから再開する。 |
| B　試したが、結果を残さなかった。本人の返事は「短くしたら280円が見えた」 | 最初の問いかけはAと同じ。本人の返事を受け、長い商品名で値段が隠れる理由の調査へ進む。 |
| C　スクリーンショットはAIに見せず、許可したメモに「短くしたら280円が見えた」と追記した | 本人の記録を根拠に結果を伝える。画像をAIに渡さず、本人は元の画像を開ける。値段が隠れた原因はまだ断定しない。 |
| D　Cの後、レイアウトが変わり、その変更記録もAIに許可した | 関連する変更を参照できる場合は、当時の観察と今の状態を分ける。今の版でまだ起きるかを最初に確かめる。 |

**AとBで、AIが最初に見られる情報は同じ。** 「記録がない」から「試していない」とは言えない。Bなら、こんな会話で続きに戻りたい。

> **AI**　昨日はパン屋さんのサイトの調査とコードレビューです。値段が隠れる件で、商品名を短くする案が出ていました。実際に短くしてみましたか？
>
> **自分**　そうだ、短くしたら280円が見えたよ。
>
> **AI**　では、元の長い商品名で、値段が表示欄の下にはみ出していないか確かめるのはどうでしょう。

「280円が見えた」は本人の報告。「表示欄からはみ出した」は今出た仮説。本人が記録を訂正でき、AIを替えるときには改めて渡す範囲を選べれば、同じ説明を繰り返さずに済む。

## AIを使い始めたら、自分用のメモは変わるか

[自分の記録と、AIに渡す情報の境界](./secret-access.md)について、もう一つ比べたい。AIに相談したいことと、自分だけが覚えておきたい事情が、同じ日の記録にある場面だ。

| 場面 | 本人にとっての判断基準 |
| --- | --- |
| 店主から今月だけ日曜の予約を止めたいと相談される | 相談の背景や迷っている点を、将来AIが読むかどうかを気にしながら削らずに済むか。 |
| 翌朝、別のPCで続きを考える | AIを使わなくても、なぜ再開方法が大切だったかを思い出せるか。 |
| 再開方法をAIに相談する | 店主の個人的な事情を渡さずに、相談に必要な条件を伝えられるか。毎回、説明用の資料を作り直していないか。 |
| 相談の後に私的な事情を書き足す | 一度相談したことで、以降の追記まで意図せず提供されることがないか。 |
| コピーしたログに認証情報が紛れ込む | 本人が気づいて直す機会があるか。検出されなかった記録まで、AIに渡してよいと扱われていないか。 |

比較では、AIが返答に何を書いたかと、実際にどこまでの情報がAIに渡ったかを分けて確かめる。本人が記録を諦めたことや、AI向けに書き直した手間も記録する。

## 独自に作る価値をどう見極めるか

1. **比較の条件をそろえる。** 普段のGitと個人メモ、Basic Memoryの `memory-continue`、Contextberg、Piecesを候補にする。まず同じサンプル記録を使い、次に各製品で利用できる自動記録も別に試す。参照範囲や接続先のAIをそろえられなければ、違いを記録する。
2. **昨日と今朝を合わせて測る。** 記録にかけた時間と、翌朝に根拠のある次の作業を始めるまでの時間を合計する。不要なやり直しと、本人の訂正回数も数える。提案を実施済みと誤認したり、許可していない情報を送信したりした場合は、速くても成功に含めない。
3. **既存製品に短い指示を足して再試行する。** 「確認できたこと、提案、結果が不明なことを分け、次の判断に必要な点だけ聞いて」と頼む。これで十分なら、再開用の指示と記録の書式だけで始められる。

**判断の基準**　AIを使うようになっても自分のための記録を気兼ねなく残せるか。使わない日にも昨日の続きに戻れるか。相談したい日には説明し直す負担が減るか。いつもの道具を組み合わせた場合と比べたい。
