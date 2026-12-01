---
status: superseded
superseded_by: 2026-12-01-chat-side-panel-in-document-window
domain: cross
summary: アプリの中にエージェントへのチャットを持ち（concept.md の W-10 を変える。人間の決定）、送るのはメッセージだけで、送った時点の開いている文書の一覧と人が選んでいる文書の ID を手がかりに付け、履歴はアプリのメモリだけに持つ（エージェントが触れるのは開いている文書だけという決定は変えない）
related: [docs/spec/chat.md, docs/spec/mcp.md, docs/design/concept.md, crates/with-editor-core/src/chat.rs, crates/with-editor-core/src/mcp.rs, src-tauri/src/commands/chat.rs]
---

# アプリの中にエージェントへのチャットを持ち、メッセージに手がかりだけを付ける

## 背景
- 企画の決定 W-10（`docs/design/concept.md` の 3 章の範囲外と 9 章の 10）は「アプリの中からエージェントに頼む機能は MVP に入れない。Claude Code のチャットから頼む」だった。W-10 には ADR がなかった
- 使ってみると、人間は文書を書いている場所（アプリ）からエージェントに反応してほしいときに頼みたい。2026-11-29 に人間が W-10 を変えると決めた（PMO 経由、Issue #70）
- エージェントはこのアプリの外にいる（Claude Code など）。アプリは MCP サーバで、エージェントを持たない
- 承認済みの [1 人の人間と同じマシンのエージェント](2026-11-28-single-human-local-agents.md)（エージェントが触れるのは開いている文書だけ）は保ちたい

## 決定
- アプリの中に、人間がエージェントへメッセージを送るチャットを持つ。W-10 はこの ADR で置き換わる
- 送るのはメッセージの文だけ。文書・選択範囲・ファイルは添付しない。本体が手がかりとして、送った時刻・その時点の開いている文書の一覧（`list_documents` の要素に文書の ID を足したもの）・人が選んでいる文書の ID を付ける。エージェントはそれを見てどの文書を読むかを自分で決め、今のツール（`list_documents`・`read_document`・編集）で読み書きする
- エージェントは MCP のツール `read_chat_messages` で読み、`post_chat_message` で返事を書く（知らせの流れは [SSE の ADR](2026-11-29-agent-events-over-sse.md)）
- 受け取りは 1 回だけで、どのエージェントが受け取ったかを区別しない（PMO 1 つで使う今の形に合わせる）
- 履歴はアプリのメモリだけに持ち（最新の 1000 件）、ディスクに書かない。アプリを終了したら消える
- [1 人の人間と同じマシンのエージェント](2026-11-28-single-human-local-agents.md)の決定は変えない。チャットは開いていない文書を開く手段にならない
- ACP（Agent Client Protocol）は後で「エージェントを選ぶ」の選択肢の 1 つとして足せる。そのときこのチャットの欄とメッセージの形を共有する（2026-11-29 に人間が、自前の欄と ACP のクライアントとして Claude Code の ACP アダプターを抱える形を比べ、まず自前の欄で進めると決めた）

## 却下した案
- 今のまま Claude Code 側だけで頼む: 人間が書いている場所から頼めず、どの文書のどこを見ているかを人間が毎回言葉で伝える必要がある
- 文書や選択範囲を添付する: 添付した写しは送ったあとの人間・エージェントの編集ですぐ古くなる。エージェントが今の本文を自分で読む方が正しく、送る量も小さい
- アプリの中で LLM を呼ぶ: このアプリはエージェントを持たず、MCP でつながるエージェントに任せる方針（[内蔵の MCP サーバ](2026-11-28-mcp-builtin-streamable-http.md)）。API キー・費用・モデルの選び方をアプリが抱えることになる
- 履歴をディスクに残す: エージェントの編集の記録と同じく、アプリを閉じたら残さない（concept.md の 9 章の 9）。残すと保存先と消し方を決める必要がある

## 影響
- `docs/spec/chat.md`（`CHAT-001`〜`CHAT-008`）、`docs/spec/mcp.md` の「ツール」（`MCP-059`）
- `crates/with-editor-core/src/chat.rs`（履歴・受け取り）、`crates/with-editor-core/src/mcp.rs`（ツール）、`src-tauri/src/commands/chat.rs`（画面から送る入口）
- チャットのウィンドウ（送る欄と履歴）は続く Issue（#72）で作る
