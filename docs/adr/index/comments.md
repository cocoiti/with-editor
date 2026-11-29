# ADR の目次: comments

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-29-comments-in-memory-sticky-range](../2026-11-29-comments-in-memory-sticky-range.md) | 本文の範囲に付けるコメントのスレッドは本体の文書の状態に持ち、範囲は yrs の StickyIndex で追い、本文（Y.Text）には入れず、保存はいったんメモリだけにする（人間の決定）。保持は差し替えられる 1 つの型の後ろに置き、後でアプリのデータの領域や文書の隣のファイルに広げられるようにする（本文に書く・今から隣のファイルに残す・画面だけに持つは却下） | docs/spec/comments.md, docs/spec/mcp.md, docs/spec/chat.md, crates/with-editor-core/src/comments.rs, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/mcp/events.rs |
