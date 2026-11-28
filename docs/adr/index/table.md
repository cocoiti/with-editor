# ADR の目次: table

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-table-as-text-view](../2026-11-28-table-as-text-view.md) | 表の文書（CSV・TSV）の正本はほかの文書と同じく CSV／TSV のテキスト（Y.Text）のまま持ち、表は読むたびにテキストから作る見え方にして、セルの編集はそのセルのテキストの範囲だけを置き換える（セルを Y.Array／Y.Map の構造で持つことは却下） | docs/spec/table.md, docs/spec/mcp.md, docs/spec/files.md, crates/with-editor-core/src/table.rs, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/tests/fixtures/table |
