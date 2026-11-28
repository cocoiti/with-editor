# ADR の目次: sync

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-crdt-yjs-yrs](../2026-11-28-crdt-yjs-yrs.md) | 人間とエージェントの同時編集は CRDT で収束させ、画面は Yjs、本体の正本は yrs にする（OT・ロックは却下） | docs/spec/sync.md, docs/spec/agent-edits.md, docs/spec/editor.md, docs/design/concept.md |
| [2026-11-28-window-sync-over-ipc](../2026-11-28-window-sync-over-ipc.md) | ウィンドウと正本は y-protocols の sync のメッセージを 1 つずつ、画面→本体は IPC のコマンドの生のバイト列、本体→画面は Tauri の Channel で運び、送れなかったら SyncStep1 からつなぎ直す（送り直しの列は持たない） | docs/spec/sync.md, crates/with-editor-core/src/sync.rs, src-tauri/src/commands/document.rs, src/document/sync.ts, src/document/backend.ts, package.json |
