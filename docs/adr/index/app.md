# ADR の目次: app

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-clipboard-via-webview](../2026-11-28-clipboard-via-webview.md) | 接続情報の「コピー」は WebView の navigator.clipboard.writeText で書き、Tauri のクリップボードのプラグインは足さない（書けなければ「コピーできません」を出す） | docs/spec/app.md, src/app/copy-button.ts |
| [2026-11-28-mcp-listen-without-reuseaddr](../2026-11-28-mcp-listen-without-reuseaddr.md) | MCP サーバは SO_REUSEADDR を付けずに 127.0.0.1 のポートへ bind し、ほかのプログラムが同じポートを 0.0.0.0 などで使っているときも「使われている」と判定する（TIME_WAIT で戻せないことがあるのは受け入れる） | docs/spec/app.md, crates/with-editor-core/src/server.rs |
| [2026-11-28-menu-undo-as-window-event](../2026-11-28-menu-undo-as-window-event.md) | メニューの「取り消す」「やり直す」と「with-editor を終了」は OS の既定の項目にせず自前の項目にし、取り消し・やり直しは前にある文書のウィンドウへのイベント（menu-undo・menu-redo）にして画面の Y.UndoManager で戻す | docs/spec/app.md, docs/spec/editor.md, src-tauri/src/menu.rs, src/editor/edit-menu.ts |
