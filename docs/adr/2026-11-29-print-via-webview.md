---
status: accepted
domain: editor
summary: 「プリント…」は、画面が選んでいるタブの今の出し方の中身を印刷用の要素に作り直して @media print でそれだけを出し、本体がそのウィンドウの WKWebView の printOperationWithPrintInfo: を共有の NSPrintInfo（OS の既定の余白）のままシートで動かす（Tauri の WebviewWindow::print・window.print()・PDF を作る案は却下）
related: [docs/spec/editor.md, docs/spec/app.md, docs/spec/preview.md, docs/spec/table.md, src-tauri/src/print.rs, src-tauri/src/menu.rs, src/document/print.ts, src/app/style.css]
---

# 印刷は WKWebView の印刷と @media print で、中身は画面が印刷のたびに作り直す

## 背景
- Issue #53 で「ファイル」に「プリント…」（Cmd+P）を足した。SPEC は、選んでいるタブの今の出し方（ソース・「プレビューだけ」のプレビュー・表で表示の表）を、黒の文字・白の背景で、macOS のプリントのダイアログ（シート）と OS の既定の余白で印刷するとした（EDIT-016〜EDIT-021）
- エディタ（CodeMirror 6）と表（`src/table/grid.ts`）は見えている行と列しか DOM に描かないので、画面の DOM をそのまま印刷すると見えていない行が出ない（EDIT-018・EDIT-020）
- Tauri 2.12 の `WebviewWindow::print` は wry の `print()` を呼び、wry は `PrintOptions` の既定（余白 0）を共有の `NSPrintInfo` に書いてから WKWebView の `printOperationWithPrintInfo:` をシートで動かす。余白とヘッダ・フッタを指定する API はない
- WKWebView の `window.print()` は、WebView の持ち主（wry）が印刷の UI の委任を持たないので何も起きない

## 決定
- 本体はメニューの「プリント…」で、保存と同じく画面に送り切らせてから（`flush_then`）、その文書のウィンドウに `menu-print`（`{ documentId }`）を送る（`src-tauri/src/print.rs`）
- 画面は、その文書が選んでいるタブなら、今の出し方の中身（本文全体のテキスト・プレビューの欄の写し・`tableValues` の全部の行と列の `<table>`）を文書のウィンドウの `.print-root` に作り直し（`src/document/print.ts`）、次の描画のあとでコマンド `window_print` を呼ぶ。`@media print` では `.print-root` だけを出し、色を黒と白に固める（`src/app/style.css`）。強調・カーソル・選択・検索・右の欄は `.print-root` に入れないので出ない
- `window_print` は、そのウィンドウの WKWebView に `printOperationWithPrintInfo:` を共有の `NSPrintInfo` のまま（余白を書き換えずに）送り、`runOperationModalForWindow:` でシートにする。シートがもう出ていれば何もしない。macOS 以外では Tauri の `print()` を使う
- `.print-root` の中身は次の印刷まで残す（ダイアログの見本は印刷の操作の間に描き直されるため、閉じるまで消せない。完了の知らせは受け取らない）

## 却下した案
- Tauri の `WebviewWindow::print` をそのまま使う: 余白が 0 になり、文字が用紙の端に付く・プリンタで欠ける。SPEC の「余白は macOS の既定のまま」を満たせない。`@page` の余白で補うのは、WKWebView の印刷で `NSPrintInfo` の余白より効くかが WebKit の版に依り、頼れない
- 画面の DOM（CodeMirror・表）をそのまま `@media print` で整える: 見えていない行と列が描かれず、行番号・強調の装飾を全部消すにも CodeMirror の内部のクラスに頼ることになる
- 本体で PDF を作って（`createPDFWithConfiguration:` など）プレビューのアプリで開く: ダイアログの見本・部数・プリンタの選択が macOS のプリントのダイアログと別の流れになり、一時ファイルが残る
- 印刷用の隠した WebView を別に作る: プレビューの図と手元の画像（Blob の URL）を描き直す必要があり、文書のウィンドウの WebView の中で写すより重い

## 影響
- EDIT-016〜EDIT-021・APP-084。`src-tauri/src/print.rs`・`src-tauri/src/commands/document.rs`（`window_print`）・`src-tauri/src/menu.rs`・`src/document/print.ts`・`src/document/window.ts`・`src/document/tab.ts`・`src/app/style.css`
- objc2-app-kit の `NSPrintInfo`・`NSPrintOperation` の feature を足した（Tauri がすでに使っている版）。WKWebView の印刷の見え方は `docs/manual-tests/editor.md` の EDIT-021 で手で確かめる
