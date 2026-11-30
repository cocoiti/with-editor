# ADR の目次: sync

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-30-crdt-yjs-yrs](../2026-11-30-crdt-yjs-yrs.md) | 人間とエージェントの同時編集は CRDT で収束させ、画面はタブの文書ごとの Yjs、本体の正本は yrs にし、範囲は相対位置・人間の取り消しは出どころで分ける（awareness は使わず、人間のカーソルは本体にもエージェントにも送らない。OT・ロック・Automerge は却下） | docs/spec/sync.md, docs/spec/agent-edits.md, docs/spec/editor.md, docs/design/concept.md, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/sync.rs, src/document/tab.ts, src/document/sync.ts, src/document/compat.test.ts |
| [2026-11-30-csp-connect-src-tauri-ipc](../2026-11-30-csp-connect-src-tauri-ipc.md) | ウィンドウの CSP に connect-src 'self' ipc: http://ipc.localhost を足し、Tauri の IPC をカスタムプロトコル（生のバイト列を運べる経路）で通す。default-src・script-src・img-src は変えず、外への通信は許さない | docs/spec/sync.md, docs/manual-tests/preview.md, src-tauri/tauri.conf.json, src/document/backend.ts, src-tauri/src/commands/document.rs |
