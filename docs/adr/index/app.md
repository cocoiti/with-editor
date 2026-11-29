# ADR の目次: app

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-clipboard-via-webview](../2026-11-28-clipboard-via-webview.md) | 接続情報の「コピー」は WebView の navigator.clipboard.writeText で書き、Tauri のクリップボードのプラグインは足さない（書けなければ「コピーできません」を出す） | docs/spec/app.md, src/app/copy-button.ts |
| [2026-11-28-mcp-listen-without-reuseaddr](../2026-11-28-mcp-listen-without-reuseaddr.md) | MCP サーバは SO_REUSEADDR を付けずに 127.0.0.1 のポートへ bind し、ほかのプログラムが同じポートを 0.0.0.0 などで使っているときも「使われている」と判定する（TIME_WAIT で戻せないことがあるのは受け入れる） | docs/spec/app.md, crates/with-editor-core/src/server.rs |
| [2026-11-29-encoding-status-popup-in-webview](../2026-11-29-encoding-status-popup-in-webview.md) | 下端の欄の文字コードの要素のポップアップは、画面（WebView）が HTML の menu（項目は menuitemradio）で要素の上に描き、選んだ文字コードはコマンド document_reopen で本体に頼む。アプリのメニューの「文字コードを指定して開き直す」は本体のチェックの項目のサブメニューにする | docs/spec/app.md, docs/spec/files.md, src/document/encoding.ts, src/document/tab.ts, src/document/backend.ts, src-tauri/src/commands/document.rs, src-tauri/src/menu.rs, src-tauri/src/tabs.rs |
| [2026-11-29-menu-undo-to-document-or-chat](../2026-11-29-menu-undo-to-document-or-chat.md) | メニューの「取り消す」「やり直す」は自前の項目のまま、前にある文書のウィンドウか前にあるチャットのウィンドウに menu-undo・menu-redo を送り、チャットのウィンドウは送る欄の入力を画面で持つ取り消しの履歴で戻す（どちらもなければ何もしない。「with-editor を終了」・カットなどの扱いは変えない） | docs/spec/app.md, docs/spec/chat.md, docs/spec/editor.md, src-tauri/src/menu.rs, src/editor/edit-menu.ts, src/chat/input-history.ts |
