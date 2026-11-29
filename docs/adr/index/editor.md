# ADR の目次: editor

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-29-print-via-webview](../2026-11-29-print-via-webview.md) | 「プリント…」は、画面が選んでいるタブの今の出し方の中身を印刷用の要素に作り直して @media print でそれだけを出し、本体がそのウィンドウの WKWebView の printOperationWithPrintInfo: を共有の NSPrintInfo（OS の既定の余白）のままシートで動かす（Tauri の WebviewWindow::print・window.print()・PDF を作る案は却下） | docs/spec/editor.md, docs/spec/app.md, docs/spec/preview.md, docs/spec/table.md, src-tauri/src/print.rs, src-tauri/src/menu.rs, src/document/print.ts, src/app/style.css |
