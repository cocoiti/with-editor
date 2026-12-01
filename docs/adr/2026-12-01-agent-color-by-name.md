---
status: accepted
domain: cross
summary: エージェントの色は、本体（Sessions）が名前のもと（clientInfo.name の前後の空白を除いたもの、` #2` を付ける前）ごとにアプリの起動の間 1 つの割り当てで決め、接続中のセッションと記録に載せて画面に送る（画面は割り当てない）。同じ名前のもとが同時に 2 つあれば同じ色で ` #2` の名前で見分ける。画面と本体を文書の ID で指すなど、tabs-address-documents-by-id のほかの決定は引き継ぐ
related: [docs/spec/agent-edits.md, docs/spec/mcp.md, docs/spec/app.md, docs/spec/files.md, docs/spec/sync.md, docs/spec/editor.md, crates/with-editor-core/src/session.rs, crates/with-editor-core/src/agent_edits.rs, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/tabs.rs, crates/with-editor-core/src/sync.rs, src-tauri/src/tabs.rs, src-tauri/src/closing.rs, src-tauri/src/commands/document.rs, src-tauri/src/commands/agent_edits.rs, src/agent-edits/store.ts, src/agent-edits/colors.ts, src/document/window.ts, src/document/tab.ts, src/document/backend.ts, e2e/support/fake-agent-colors.ts]
---

# エージェントの色は本体が名前のもとごとに割り当て、セッションと記録に載せて送る

## 背景
- [tabs-address-documents-by-id](2026-11-29-tabs-address-documents-by-id.md) は、色を画面でタブの文書ごと（store ごと）に、セッションの始まった順で割り当て、終わったセッションの色は使い直さないとしていた。同じ `claude-code` でも、接続し直す・タブが違うだけで色が変わり、誰の編集かを色で覚えられなかった
- Issue #176 で SPEC（`docs/spec/agent-edits.md` の「エージェントの色」）を、名前のもと（`clientInfo.name`）ごとにアプリ全体で 1 つの割り当てに変えた。割り当ては起動の間だけ持ち、設定に保存しない
- 文書のウィンドウは WebView ごとに別の JS の実行環境で、タブの store も文書ごとに別。終わったセッションの名前のもとの順は、あとから開いたウィンドウには分からない

## 決定
- 色の並び（8 色）と割り当ては本体の `with_editor_core::session::Sessions` が持つ。セッションが始まったとき、名前のもと（`base_name` の結果。番号を付ける前）にまだ色がなければ次の色を割り当て、9 つ目で 1 色目に戻る。割り当ては `Sessions`（＝ `McpServer`）が生きている間（アプリを終了するまで）残し、セッションの終わり・トークンの作り直し・ポートの変更では消さない
- `Session` に `color` を持たせ、画面に送る `AgentSessionPayload`・`AgentEditPayload` に `color`（`#rrggbb`）を足す。セッションの外からの呼び出し（名前 `agent`）も同じ割り当てを使い、アプリの外の編集は `#4b5563`
- 画面（`src/agent-edits/store.ts`）は届いた色をそのまま使い、自分では割り当てない。画面の受け入れテストの模した本体は `e2e/support/fake-agent-colors.ts` で同じ割り当てを模す
- 同じ名前のもとのセッションが同時に 2 つ以上あるときは同じ色にし、名前の ` #2`・` #3`（MCP の「エージェントの名前」）で見分ける。Google Docs・Figma・VS Code Live Share が同じ人の複数の接続を同じ色にし、名前で分けるのに合わせた
- tabs-address-documents-by-id のほかの決定（文書の ID・ウィンドウのラベル、タブの並びを本体が持つ、IPC は `documentId` で文書を指す、イベントに `documentId` を付ける、送り切り・未保存の印は文書ごと、タブごとの `Y.Doc`・エディタ・取り消しの履歴）は変えずに引き継ぐ

## 却下した案
- 画面でタブの文書ごとに割り当てたまま、鍵を名前のもとにする: ウィンドウ・タブごとに初めて見た順が違うので、同じ名前のもとでも色がずれる。開く前に終わったセッションの順も分からない
- 名前のハッシュで色を決める: 8 色では違う 2 つの名前が同じ色になりうる。始まった順の割り当てなら最初の 8 つは必ず別の色になり、SPEC で色を決め打ちして確かめられる
- 同じ名前のもとの ` #2` に別の色を付ける: 同じエージェントの道具が別人に見え、8 色を早く使い切る
- 割り当てを設定に保存して起動をまたぐ: 名前のもとが増え続け、どの色が付くかを起動のたびに予想できない（SPEC で保存しないと決めた）

## 影響
- `AGENT-003`・`AGENT-016`・`AGENT-029`・`AGENT-037`・`AGENT-039`・`AGENT-041`・`AGENT-055`〜`AGENT-059`（`AGENT-015` は欠番）
- `crates/with-editor-core/src/session.rs`・`agent_edits.rs`・`mcp.rs`、`src/agent-edits/store.ts`・`colors.ts`、`e2e/support/`
- 画面と本体の記録・セッションの形（`agent_edits_connect` の返り値と `agent-session-started`・`agent-session-ended`・`agent-edit-added` の中身）に `color` が増える
