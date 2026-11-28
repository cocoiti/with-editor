# ADR の目次: mcp

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-mcp-builtin-streamable-http](../2026-11-28-mcp-builtin-streamable-http.md) | MCP サーバはアプリに内蔵し、127.0.0.1 の Streamable HTTP（トークンと Origin・Host の検査付き、既定のポート 39217）だけで待ち受ける（別プロセスの stdio は却下、中継は後） | docs/spec/mcp.md, docs/spec/app.md |
| [2026-11-28-mcp-text-anchor-positioning](../2026-11-28-mcp-text-anchor-positioning.md) | エージェントの編集の位置は、ちょうど 1 か所に一致するテキスト（アンカー）と見出しのパスで指定し、行番号・文字のオフセットは編集の位置に使わない | docs/spec/mcp.md, docs/spec/sync.md |
| [2026-11-28-mcp-tool-argument-validation](../2026-11-28-mcp-tool-argument-validation.md) | MCP のツールの入力は rmcp の型付きの逆シリアライズに任せず、生の JSON のオブジェクトで受けて本体で検査し、形の違いも INVALID_ARGUMENT のツールの結果で返す（inputSchema は別の型から作る） | docs/spec/mcp.md, crates/with-editor-core/src/mcp.rs |
