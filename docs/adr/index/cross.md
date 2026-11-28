# ADR の目次: cross

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-single-human-local-agents](../2026-11-28-single-human-local-agents.md) | MVP の同時編集の相手は 1 台のマシンの 1 人の人間と同じマシンの複数のエージェントに限り、エージェントが触れるのはアプリで開いている文書だけにする（複数の人間・複数台は範囲外） | docs/spec/README.md, docs/spec/mcp.md, docs/spec/sync.md, docs/spec/app.md, docs/design/concept.md |
| [2026-11-28-tauri-desktop-app](../2026-11-28-tauri-desktop-app.md) | デスクトップアプリの枠組みを Tauri にし、画面は TypeScript（CodeMirror 6・Yjs）、本体は Rust（yrs・rmcp）で作る | docs/design/concept.md, docs/spec/app.md, docs/spec/sync.md, docs/spec/mcp.md |
