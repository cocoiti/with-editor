---
status: accepted
domain: app
summary: 接続情報の「コピー」は WebView の navigator.clipboard.writeText で書き、Tauri のクリップボードのプラグインは足さない（書けなければ「コピーできません」を出す）
related: [docs/spec/app.md, src/app/copy-button.ts]
---

# 「コピー」のボタンは WebView の navigator.clipboard で書く

## 背景
開始ウィンドウと MCP の接続情報のウィンドウの「コピー」は、URL・トークン・コマンドをクリップボードに書く（`docs/spec/app.md` の「接続情報」）。書く手段は、WebView の `navigator.clipboard.writeText` と、Tauri のプラグイン `tauri-plugin-clipboard-manager`（本体から OS のクリップボードに書く）がある。対象は macOS（WKWebView）だけ。

## 決定
- `navigator.clipboard.writeText` で書く（`src/app/copy-button.ts`）。ボタンを押したときに呼ぶので、ユーザーの操作の中で書ける
- 使えない・失敗したときは、ボタンの文言を 2 秒だけ「コピーできません」にする
- クリップボードのプラグイン（Rust のクレート・npm のパッケージ・権限の設定）は足さない

## 却下した案
- `tauri-plugin-clipboard-manager`: 依存（Rust のクレートと npm のパッケージ）と capability の権限が増える。書くのは文字だけで、macOS の WKWebView では `navigator.clipboard` で足りる。画面の受け入れテスト（Chromium）でも同じ経路を確かめられる

## 影響
- APP-003・APP-021・APP-022。`src/app/copy-button.ts`
- WKWebView で書けない場面が見つかったら、プラグインに替える ADR を書き、`ClipboardWriter` の実装を差し替える
