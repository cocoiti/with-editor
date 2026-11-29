# ADR の目次: editor

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-29-print-via-webview](../2026-11-29-print-via-webview.md) | 「プリント…」は、画面が選んでいるタブの今の出し方の中身を印刷用の要素に作り直して @media print でそれだけを出し、本体がそのウィンドウの WKWebView の printOperationWithPrintInfo: を共有の NSPrintInfo（OS の既定の余白）のままシートで動かす（Tauri の WebviewWindow::print・window.print()・PDF を作る案は却下） | docs/spec/editor.md, docs/spec/app.md, docs/spec/preview.md, docs/spec/table.md, src-tauri/src/print.rs, src-tauri/src/menu.rs, src/document/print.ts, src/app/style.css |
| [2026-11-30-editor-display-settings-in-settings-json](../2026-11-30-editor-display-settings-in-settings-json.md) | エディタの文字の種類・大きさ・行の折り返しはアプリで 1 つの値として settings.json の editorFontFamily・editorFontSize・lineWrapping に持ち、本体（McpServerController）が読み書きして editor-settings-changed ですべてのウィンドウに送り、画面は CodeMirror の Compartment で当て直す。拡大と縮小は WebView のズームではなく editorFontSize を変える（ウィンドウ・タブごとの値、session.json・localStorage に持つ案は却下） | docs/spec/editor.md, docs/spec/app.md, crates/with-editor-core/src/settings.rs, crates/with-editor-core/src/server.rs, src-tauri/src/commands/app.rs, src-tauri/src/menu.rs, src/editor/display.ts, src/editor/editor.ts, src/document/tab.ts |
| [2026-11-30-system-colors-via-css-supports](../2026-11-30-system-colors-via-css-supports.md) | 画面の色は src/app/style.css の :root の CSS の変数 1 か所にまとめ、既定の値をシステムの色を使えないときの色にし、@supports (color: -apple-system-label) の中でだけ変数を WebKit のシステムの色に差し替える（変数に -apple-system-* を直接書く案・Tauri から OS の色を取って渡す案は却下） | docs/spec/editor.md, docs/spec/app.md, docs/spec/preview.md, docs/spec/table.md, src/app/style.css, src/editor/theme.ts, src/editor/markdown.ts, src/app/window-active.ts |
