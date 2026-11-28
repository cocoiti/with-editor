---
status: accepted
domain: agent-edits
summary: エージェントの編集の記録は本体の文書の状態（DocumentState）に持ち、範囲は yrs の StickyIndex（始まりは後ろの文字・終わりは前の文字に付ける）で追い、規則で足した改行も「入れたテキスト」に含める
related: [docs/spec/agent-edits.md, docs/spec/mcp.md, crates/with-editor-core/src/agent_edits.rs, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/edit.rs]
---

# エージェントの編集の記録は本体に持ち、範囲を StickyIndex で追う

## 背景
- SPEC（`agent-edits.md` の「範囲」「記録」）は、編集ごとに `editId`・名前・時刻・消したテキスト・入れたテキスト・範囲を記録し、範囲は後から周りに変更が入っても同じ文字の間を指し、境目のすぐ外に入った文字は範囲に入らないと定める
- 記録は MCP のツールの呼び出しの中（文書のロックの中）で作られる。画面（Yjs）はまだ本体とつながっていない
- `sectionEnd`・`replace_section` は規則で改行を足す（`mcp.md` の「編集のツールの細部」）。状態（`変更済み`）は「範囲のテキストが入れたテキストと違うか」で決まり、取り消しは範囲を消したテキストに戻す

## 決定
- 記録（`AgentEdit`）は本体の `DocumentState` に受け取った順に持つ。文書を登録簿から外すと一緒に消える（記録の寿命と同じ）
- 範囲は yrs の `StickyIndex` で持つ。始まりは `Assoc::After`（後ろの文字に付く）、終わりは `Assoc::Before`（前の文字に付く）。入れたテキストが空なら、始まりと同じ 1 点
- 「入れたテキスト」と範囲は、規則で足した改行を含む実際に入れた文字列にする。結果の `startLine`・`endLine` だけは SPEC どおり足した改行を数えない
- `editId` の通し番号（`EditIds`）は登録簿（アプリの寿命）に持ち、位置が決まって成功が確定した後にだけ取る
- 1 回の編集は 1 つのトランザクションで入れ、origin を `editId` にする（画面で人間の編集と分けるため）

## 却下した案
- 範囲を数値のオフセットで持ち、変更のたびにずらす: 同時の変更・外部の変更のすべてでずらす処理が要り、CRDT がすでに持つ仕組みの作り直しになる
- 記録を画面（Yjs）だけに持つ: ツールの結果を返す時点で記録ができている保証がなく、画面がない状態（受け入れテスト）で確かめられない
- 足した改行を範囲の外にする: 範囲のテキストを消したテキストに戻す取り消しで、改行が 1 つ残る

## 影響
- `MCP-035`・`MCP-038`・`AGENT-005`〜`AGENT-010` の状態と取り消しの前提
- 画面へ記録を伝える Issue では、`AgentEdit::range` の位置（UTF-16）をそのまま Yjs の位置として使える
