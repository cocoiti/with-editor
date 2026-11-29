---
status: accepted
domain: sync
summary: 人間とエージェントの同時編集は CRDT で収束させ、画面はタブの文書ごとの Yjs、本体の正本は yrs にし、範囲は相対位置・人間の取り消しは出どころで分ける（awareness は使わず、人間のカーソルは本体にもエージェントにも送らない。OT・ロック・Automerge は却下）
related: [docs/spec/sync.md, docs/spec/agent-edits.md, docs/spec/editor.md, docs/design/concept.md, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/sync.rs, src/document/tab.ts, src/document/sync.ts, src/document/compat.test.ts]
---

# 同時編集を CRDT（画面は Yjs、本体は yrs）で行う

## 背景
- `2026-11-28-crdt-yjs-yrs` の決定を引き継ぎ、記述を今の実装に合わせる。元の ADR は画面で awareness を使うとしたが、実装は使っていない。保存・同期・控えの決まりを指したリンク先も、タブ（Issue #31）と明示的な保存（Issue #41）で置き換わった
- 人間がタブで打っている間に、複数のエージェントが MCP で、さらにアプリの外のファイルの変更が、同じ文書に同時に変更を入れる。どの変更も失わずに収束させ、エージェントの編集の範囲（強調）を周りの変更があっても追い続け、人間の Cmd+Z を人間の編集だけに限り、エージェントの編集を 1 件ずつ取り消せる必要がある。アプリは Tauri で、画面は TypeScript（CodeMirror 6）、本体は Rust（[ADR](2026-11-28-tauri-desktop-app.md)）

## 決定
- 同時編集の方式は CRDT にする。画面は Yjs（`Y.Text`、`y-codemirror.next`）、本体の文書の正本は Yjs と更新の形式・同期の手順（y-sync）が互換の `yrs`（`crates/with-editor-core/src/document.rs`）
- 正本は本体に置き、エージェントの編集は本体で正本に 1 つのトランザクションとして入れる。画面はタブの文書ごとに `Y.Doc` の複製を持ち、Tauri の IPC の上で y-sync のメッセージで同期する（文書の ID で指す。[ADR](2026-11-29-tabs-address-documents-by-id.md)）
- 範囲の追跡は相対位置（`RelativePosition`・yrs の `StickyIndex`）、人間の取り消しは変更の出どころ（origin）で分ける
- awareness（y-protocols の在席の仕組み）は使わない。エージェントのカーソルは、本体が記録したエージェントの編集の範囲の終わり（消しただけの編集なら消した位置）から画面が出す（`docs/spec/agent-edits.md` の「カーソル」、[ADR](2026-11-29-tabs-address-documents-by-id.md)）。人間のカーソルと選択範囲は画面だけが持ち、本体にもエージェントにも送らない
- CRDT の状態はディスクに保存しない。ファイルが内容の正本で、人間が保存したときだけ書く（[ADR](2026-11-29-explicit-save-with-save-as-and-duplicate.md)）。未保存の文書の控えも本文だけで、CRDT の状態は控えない（[ADR](2026-11-29-recovery-prompt-before-reopening-windows.md)）
- 人間の決定（2026-11-28）

## 却下した案
- OT（`@codemirror/collab`）: 中心が 1 つの今の構成には自然で依存も小さいが、エージェントの編集の範囲の追跡・origin ごとの取り消し・在席を自作することになる。中心なし・複数台への拡張にも弱い
- 本体だけが編集し、エージェントの編集中は人間の入力をロックする: 簡単だが「同時に編集できる」というプロダクトの価値がなくなる
- CRDT の Automerge: Rust が本体で履歴を完全に持つが、CodeMirror との結び付け・テキストのカーソル・取り消しの部品が Yjs より少ない

## 影響
- `SYNC-001`〜`SYNC-016`、`AGENT-005`〜`AGENT-009`、`EDIT-004` はこの方式の部品（相対位置・origin）を前提にしている
- Yjs と yrs の更新の互換は `src/document/compat.test.ts` と `crates/with-editor-core/src/sync.rs` の `compat` で、収束は `crates/with-editor-core/tests/acceptance/sync_property.rs` で確かめる
- 削除した文字の記録が残るため長いセッションで文書が育つ。状態は保存しないので開き直せば小さくなる
- 複数台へ広げるときは、本体の同期の口を WebSocket で外に出せば同じ方式のまま広げられる（[ADR](2026-11-28-single-human-local-agents.md)）。人間どうしの在席が要るようになったら、そのときに awareness を足すかを決める
