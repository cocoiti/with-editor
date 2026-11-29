# ADR の目次: mcp

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-mcp-access-guard-and-session-tracking](../2026-11-28-mcp-access-guard-and-session-tracking.md) | MCP の接続の検査（Host → Origin → トークン）は rmcp の前に置く自前の axum のミドルウェアで行い、セッションの始まり・終わりは rmcp の LocalSessionManager を包む SessionManager で記録する（rmcp の Host・Origin の検査と HTTP の層の自作は却下） | docs/spec/mcp.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/mcp/access.rs, crates/with-editor-core/src/mcp/session_manager.rs, crates/with-editor-core/src/session.rs |
| [2026-11-28-mcp-builtin-streamable-http](../2026-11-28-mcp-builtin-streamable-http.md) | MCP サーバはアプリに内蔵し、127.0.0.1 の Streamable HTTP（トークンと Origin・Host の検査付き、既定のポート 39217）だけで待ち受ける（別プロセスの stdio は却下、中継は後） | docs/spec/mcp.md, docs/spec/app.md |
| [2026-11-28-mcp-table-position-value-check](../2026-11-28-mcp-table-position-value-check.md) | テキストのツールの位置はアンカーのテキストと見出しのパスで指定する決定をそのまま引き継ぎ、表のツール（set_cells・insert_rows・delete_rows・insert_columns・delete_columns）は行・列の番号で指したうえで今の値の照合を必須にし、1 つでも一致しなければ何も書かずに VALUE_MISMATCH を返す | docs/spec/mcp.md, docs/spec/sync.md, docs/spec/agent-edits.md, docs/spec/table.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/table.rs |
| [2026-11-28-mcp-tool-argument-validation](../2026-11-28-mcp-tool-argument-validation.md) | MCP のツールの入力は rmcp の型付きの逆シリアライズに任せず、生の JSON のオブジェクトで受けて本体で検査し、形の違いも INVALID_ARGUMENT のツールの結果で返す（inputSchema は別の型から作る） | docs/spec/mcp.md, crates/with-editor-core/src/mcp.rs |
| [2026-11-29-agent-cannot-save](../2026-11-29-agent-cannot-save.md) | エージェントは文書を保存できず（MCP はエディタの中の文書を操作し、ファイルは操作しない）、保存は人間が行い、エージェントには list_documents・read_document の unsaved で未保存を知らせる（save_document は却下。今後変わる可能性あり） | docs/spec/mcp.md, docs/spec/files.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/document.rs |
| [2026-11-29-agent-events-over-sse](../2026-11-29-agent-events-over-sse.md) | エージェントへの知らせは、MCP と同じ待ち受け（127.0.0.1・同じポート・同じトークン・同じ検査のミドルウェア）の GET /events の SSE で出し、同じ内容を MCP のツール（read_chat_messages）でも読めるようにする（WebSocket・MCP の通知と購読・ツールだけ・別のポート・URL の問い合わせのトークンは却下） | docs/spec/chat.md, docs/spec/mcp.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/mcp/events.rs, crates/with-editor-core/src/mcp/access.rs, crates/with-editor-core/src/chat.rs |
