---
status: superseded
superseded_by: 2026-11-30-macos-e2e-embedded-webdriver-and-ax
domain: cross
summary: 受け入れテストは、本体を rmcp のクライアントから操作する cargo test を中心にし、画面は Vite で起動して IPC を模した Playwright（Chromium）で、自動化できない条件は docs/manual-tests/ の手順で確かめる
related: [crates/with-editor-core/tests/acceptance, e2e, playwright.config.ts, docs/manual-tests, docs/design/concept.md]
---

# 受け入れテストを、MCP のクライアント・IPC を模した画面・手の 3 層にする

## 背景
受け入れ条件の多くは「エージェントがツールを呼んだとき、文書とファイルがこうなる」形で、本体だけで確かめられる。一方、macOS では tauri-driver（WebDriver）が使えず、アプリを起動した E2E を自動化できない（`docs/design/concept.md` の 8 章）。CI は Linux の VM で、ブラウザの依存ライブラリは Chromium の分だけ入っている。

## 決定
- 本体: `crates/with-editor-core/tests/acceptance/` に、本体の MCP サーバを 127.0.0.1 の空いているポートで起動し、rmcp のクライアント（Streamable HTTP）から操作するテストを書く。`cargo test` で流れる
- 画面: `e2e/` に Playwright のテストを書く。画面を Vite で起動し、Tauri の IPC（`window.__TAURI_INTERNALS__`）を `e2e/support/mock-ipc.ts` で模す。ブラウザは Chromium だけ
- 手: 日本語の IME・WKWebView に固有の表示など自動化できない条件は `docs/manual-tests/<領域>.md` に手順を書く
- どの層でも、テストの名前（手順の見出し）に受け入れ条件の ID を付ける

## 却下した案
- tauri-driver（WebDriver）でアプリを起動する E2E: macOS では使えない
- 本体の受け入れテストを TypeScript の MCP の SDK から書く: 実際のエージェントに近いが、本体のプロセスの起動と後片付けを別に作ることになり、Rust の `cargo test` 1 つで済まなくなる
- Playwright で WebKit を使う: WKWebView に近いが、CI の VM に WebKit の依存ライブラリが入っていない。WKWebView に固有のことは手で確かめる
- `@tauri-apps/api/mocks` の `mockIPC` をそのまま使う: 画面のコードに模す処理を入れることになるため、Playwright の `addInitScript` で外から入れる

## 影響
- `crates/with-editor-core` に MCP のクライアント（rmcp の `client`・`transport-streamable-http-client-reqwest`）が dev-dependencies として入る
- 本体の受け入れテストは Tauri なしで動くので CI で流れる（`docs/adr/2026-11-28-ci-excludes-tauri-crate.md`）
