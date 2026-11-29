---
status: superseded
superseded_by: 2026-11-30-crdt-yjs-yrs
domain: sync
summary: 人間とエージェントの同時編集は CRDT で収束させ、画面は Yjs、本体の正本は yrs にする（OT・ロックは却下）
related: [docs/spec/sync.md, docs/spec/agent-edits.md, docs/spec/editor.md, docs/design/concept.md]
---

# 同時編集を CRDT（画面は Yjs、本体は yrs）で行う

## 背景
人間がウィンドウで打っている間に、複数のエージェントが MCP で、さらにアプリの外のファイルの変更が、同じ文書に同時に変更を入れる。どの変更も失わずに収束させ、エージェントの編集の範囲（強調）とカーソルを周りの変更があっても追い続け、人間の Cmd+Z を人間の編集だけに限り、エージェントの編集を 1 件ずつ取り消せる必要がある。アプリは Tauri で、画面は TypeScript（CodeMirror 6）、本体は Rust（[ADR](2026-11-28-tauri-desktop-app.md)）。

## 決定
- 同時編集の方式は CRDT にする。画面は Yjs（`Y.Text`、`y-codemirror.next`、awareness）、本体の文書の正本は Yjs と更新の形式・同期の手順（y-sync）が互換の `yrs`
- 正本は本体に置き、エージェントの編集は本体で正本に 1 つのトランザクションとして入れる。画面は複製を持ち、Tauri の IPC の上で y-sync のメッセージで同期する
- 範囲の追跡は相対位置（`RelativePosition`）、人間の取り消しは変更の出どころ（origin）で分ける
- CRDT の状態はディスクに保存しない（ファイルが正本。[ADR](2026-11-28-local-file-canonical.md)）
- 人間の決定（2026-11-28）

## 却下した案
- OT（`@codemirror/collab`）: 中心が 1 つの今の構成には自然で依存も小さいが、エージェントの編集の範囲の追跡・origin ごとの取り消し・在席を自作することになる。中心なし・複数台への拡張にも弱い
- 本体だけが編集し、エージェントの編集中は人間の入力をロックする: 簡単だが「同時に編集できる」というプロダクトの価値がなくなる
- CRDT の Automerge: Rust が本体で履歴を完全に持つが、CodeMirror との結び付け・テキストのカーソル・取り消しの部品が Yjs より少ない

## 影響
- `SYNC-001`〜`SYNC-008`、`AGENT-005`〜`AGENT-009`、`EDIT-004` はこの方式の部品（相対位置・origin）を前提にしている
- Yjs と yrs の間で同時の編集が収束することと、相対位置・取り消しの扱いの違いを、最初の Issue の小さな試作とテストで確かめる
- 削除した文字の記録が残るため長いセッションで文書が育つ。状態は保存しないので開き直せば小さくなる
- 複数台へ広げるときは、本体の同期の口を WebSocket で外に出せば同じ方式のまま広げられる（[ADR](2026-11-28-single-human-local-agents.md)）
