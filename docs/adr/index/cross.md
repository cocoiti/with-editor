# ADR の目次: cross

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-acceptance-test-layers](../2026-11-28-acceptance-test-layers.md) | 受け入れテストは、本体を rmcp のクライアントから操作する cargo test を中心にし、画面は Vite で起動して IPC を模した Playwright（Chromium）で、自動化できない条件は docs/manual-tests/ の手順で確かめる | crates/with-editor-core/tests/acceptance, e2e, playwright.config.ts, docs/manual-tests, docs/design/concept.md |
| [2026-11-28-ci-excludes-tauri-crate](../2026-11-28-ci-excludes-tauri-crate.md) | 本体のうち Tauri に依存しないロジックを with-editor-core のクレートに分け、Linux の CI では Tauri のクレートを除いてビルド・テストする（Tauri のクレートは手元の macOS で確かめる） | Cargo.toml, crates/with-editor-core, src-tauri, Makefile, .github/workflows/ci.yml |
| [2026-11-28-flush-before-close-and-exit](../2026-11-28-flush-before-close-and-exit.md) | 閉じる・保存・Cmd+Q は本体が閉じる・終了の要求を止め、画面にイベントで未送信の変更を送り切らせて返事（最長 2 秒）を待ってから書き、止められない Dock の「終了」は RunEvent::Exit で書けるものだけ書く | docs/spec/files.md, docs/spec/app.md, src-tauri/src/closing.rs, src-tauri/src/lib.rs, src/document/window.ts, src/document/sync.ts, crates/with-editor-core/src/autosave.rs |
| [2026-11-28-single-human-local-agents](../2026-11-28-single-human-local-agents.md) | MVP の同時編集の相手は 1 台のマシンの 1 人の人間と同じマシンの複数のエージェントに限り、エージェントが触れるのはアプリで開いている文書だけにする（複数の人間・複数台は範囲外） | docs/spec/README.md, docs/spec/mcp.md, docs/spec/sync.md, docs/spec/app.md, docs/design/concept.md |
| [2026-11-28-tauri-desktop-app](../2026-11-28-tauri-desktop-app.md) | デスクトップアプリの枠組みを Tauri にし、画面は TypeScript（CodeMirror 6・Yjs）、本体は Rust（yrs・rmcp）で作る | docs/design/concept.md, docs/spec/app.md, docs/spec/sync.md, docs/spec/mcp.md |
