# ADR の目次: cross

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-acceptance-test-layers](../2026-11-28-acceptance-test-layers.md) | 受け入れテストは、本体を rmcp のクライアントから操作する cargo test を中心にし、画面は Vite で起動して IPC を模した Playwright（Chromium）で、自動化できない条件は docs/manual-tests/ の手順で確かめる | crates/with-editor-core/tests/acceptance, e2e, playwright.config.ts, docs/manual-tests, docs/design/concept.md |
| [2026-11-28-ci-excludes-tauri-crate](../2026-11-28-ci-excludes-tauri-crate.md) | 本体のうち Tauri に依存しないロジックを with-editor-core のクレートに分け、Linux の CI では Tauri のクレートを除いてビルド・テストする（Tauri のクレートは手元の macOS で確かめる） | Cargo.toml, crates/with-editor-core, src-tauri, Makefile, .github/workflows/ci.yml |
| [2026-11-28-single-human-local-agents](../2026-11-28-single-human-local-agents.md) | MVP の同時編集の相手は 1 台のマシンの 1 人の人間と同じマシンの複数のエージェントに限り、エージェントが触れるのはアプリで開いている文書だけにする（複数の人間・複数台は範囲外） | docs/spec/README.md, docs/spec/mcp.md, docs/spec/sync.md, docs/spec/app.md, docs/design/concept.md |
| [2026-11-28-tauri-desktop-app](../2026-11-28-tauri-desktop-app.md) | デスクトップアプリの枠組みを Tauri にし、画面は TypeScript（CodeMirror 6・Yjs）、本体は Rust（yrs・rmcp）で作る | docs/design/concept.md, docs/spec/app.md, docs/spec/sync.md, docs/spec/mcp.md |
| [2026-11-29-in-app-chat-to-agents](../2026-11-29-in-app-chat-to-agents.md) | アプリの中にエージェントへのチャットを持ち（concept.md の W-10 を変える。人間の決定）、送るのはメッセージだけで、送った時点の開いている文書の一覧と人が選んでいる文書の ID を手がかりに付け、履歴はアプリのメモリだけに持つ（エージェントが触れるのは開いている文書だけという決定は変えない） | docs/spec/chat.md, docs/spec/mcp.md, docs/design/concept.md, crates/with-editor-core/src/chat.rs, crates/with-editor-core/src/mcp.rs, src-tauri/src/commands/chat.rs |
| [2026-11-29-tabs-address-documents-by-id](../2026-11-29-tabs-address-documents-by-id.md) | 1 つの文書のウィンドウが複数の文書（タブ）につながるよう、画面と本体のやりとり（IPC のコマンド・Channel・イベント）は文書の ID で文書を指し、タブの並びは本体が持ち、エージェントの色・送り切り・未保存の印は文書ごとに扱う | docs/spec/app.md, docs/spec/files.md, docs/spec/sync.md, docs/spec/agent-edits.md, docs/spec/editor.md, crates/with-editor-core/src/tabs.rs, crates/with-editor-core/src/sync.rs, src-tauri/src/tabs.rs, src-tauri/src/closing.rs, src-tauri/src/commands/document.rs, src-tauri/src/commands/agent_edits.rs, src/document/window.ts, src/document/tab.ts, src/document/backend.ts |
