# ADR の目次: table

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-table-as-text-view](../2026-11-28-table-as-text-view.md) | 表の文書（CSV・TSV）の正本はほかの文書と同じく CSV／TSV のテキスト（Y.Text）のまま持ち、表は読むたびにテキストから作る見え方にして、セルの編集はそのセルのテキストの範囲だけを置き換える（セルを Y.Array／Y.Map の構造で持つことは却下） | docs/spec/table.md, docs/spec/mcp.md, docs/spec/files.md, crates/with-editor-core/src/table.rs, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/tests/fixtures/table |
| [2026-11-29-table-view-mode-reported-by-screen](../2026-11-29-table-view-mode-reported-by-screen.md) | 表の文書の「表で表示」「テキストで表示」の出し方は画面がタブごとに持ち、選んでいるタブの出し方をコマンド document_view_mode で本体に知らせ、本体はそれで前にある文書のウィンドウのメニューのチェックと押せるかを決める（出し方を本体のタブの状態に持つことは却下） | docs/spec/table.md, docs/spec/app.md, src/document/tab.ts, src/document/window.ts, src/document/backend.ts, src-tauri/src/menu.rs, src-tauri/src/tabs.rs, src-tauri/src/commands/tabs.rs |
