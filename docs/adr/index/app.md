# ADR の目次: app

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-mcp-listen-without-reuseaddr](../2026-11-28-mcp-listen-without-reuseaddr.md) | MCP サーバは SO_REUSEADDR を付けずに 127.0.0.1 のポートへ bind し、ほかのプログラムが同じポートを 0.0.0.0 などで使っているときも「使われている」と判定する（TIME_WAIT で戻せないことがあるのは受け入れる） | docs/spec/app.md, crates/with-editor-core/src/server.rs |
