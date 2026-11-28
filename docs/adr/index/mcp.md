# ADR の目次: mcp

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-mcp-access-guard-and-session-tracking](../2026-11-28-mcp-access-guard-and-session-tracking.md) | MCP の接続の検査（Host → Origin → トークン）は rmcp の前に置く自前の axum のミドルウェアで行い、セッションの始まり・終わりは rmcp の LocalSessionManager を包む SessionManager で記録する（rmcp の Host・Origin の検査と HTTP の層の自作は却下） | docs/spec/mcp.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/mcp/access.rs, crates/with-editor-core/src/mcp/session_manager.rs, crates/with-editor-core/src/session.rs |
| [2026-11-28-mcp-builtin-streamable-http](../2026-11-28-mcp-builtin-streamable-http.md) | MCP サーバはアプリに内蔵し、127.0.0.1 の Streamable HTTP（トークンと Origin・Host の検査付き、既定のポート 39217）だけで待ち受ける（別プロセスの stdio は却下、中継は後） | docs/spec/mcp.md, docs/spec/app.md |
| [2026-11-28-mcp-text-anchor-positioning](../2026-11-28-mcp-text-anchor-positioning.md) | エージェントの編集の位置は、ちょうど 1 か所に一致するテキスト（アンカー）と見出しのパスで指定し、行番号・文字のオフセットは編集の位置に使わない | docs/spec/mcp.md, docs/spec/sync.md |
| [2026-11-28-mcp-tool-argument-validation](../2026-11-28-mcp-tool-argument-validation.md) | MCP のツールの入力は rmcp の型付きの逆シリアライズに任せず、生の JSON のオブジェクトで受けて本体で検査し、形の違いも INVALID_ARGUMENT のツールの結果で返す（inputSchema は別の型から作る） | docs/spec/mcp.md, crates/with-editor-core/src/mcp.rs |
