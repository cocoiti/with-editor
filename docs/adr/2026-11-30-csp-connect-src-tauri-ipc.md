---
status: accepted
domain: sync
summary: ウィンドウの CSP に connect-src 'self' ipc: http://ipc.localhost を足し、Tauri の IPC をカスタムプロトコル（生のバイト列を運べる経路）で通す。default-src・script-src・img-src は変えず、外への通信は許さない
related: [docs/spec/sync.md, docs/manual-tests/preview.md, src-tauri/tauri.conf.json, src/document/backend.ts, src-tauri/src/commands/document.rs]
---

# ウィンドウの CSP に Tauri の IPC の connect-src を足す

## 背景
- 画面→本体の同期のメッセージは IPC のコマンドの本文に生のバイト列を入れて送る（[2026-11-29-tabs-address-documents-by-id](2026-11-29-tabs-address-documents-by-id.md) が引き継いだ同期の決定）。Tauri 2 の画面の IPC は `fetch` で `ipc://localhost/<コマンド>`（Windows は `http://ipc.localhost`）を呼び、失敗すると `postMessage` に切り替える。`postMessage` では本文が JSON になり、生のバイト列が届かない
- CSP は `default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:` で、`connect-src` がなく `default-src 'self'` が `ipc:` への `fetch` を止めていた。Tauri は `connect-src` を自動では足さない
- そのため本物のアプリ（開発用・配るビルドとも）で、文書のウィンドウの `document_sync` が「同期のデータはバイト列で送ってください」で失敗し続け、同期できないときの帯が出たまま内容が出なかった（#157 の WebDriver の E2E の FILE-001・APP-038・FILE-061・AGENT-001・APP-072 で見つけた。Vite で IPC を模す `e2e/` では出ない）
- プレビューの決定（[2026-11-29-preview-local-images-via-backend](2026-11-29-preview-local-images-via-backend.md)）は、外へ通信させず、`default-src 'self'` と `script-src` を変えないと決めている

## 決定
- CSP に `connect-src 'self' ipc: http://ipc.localhost` を足す。`'self'` は `connect-src` を書くと `default-src` から引き継がれなくなるため残す
- `default-src`・`script-src`・`style-src`・`img-src` は変えない。`connect-src` に `http:`・`https:` などの外の行き先は入れない（プレビューの決定を変えずに足すだけなので、その ADR は置き換えない）

## 却下した案
- 同期のメッセージを数値の配列や base64 の JSON にして `postMessage` でも届くようにする: 同期の決定（生のバイト列）を変えることになり、大きな文書で JSON の変換の分だけ遅くなる。CSP で IPC が止まっている状態はほかのコマンドも遅い経路に落とす
- CSP を外す（`csp: null`）: プレビューの安全の決定に反する

## 影響
- `src-tauri/tauri.conf.json` の `app.security.csp`。手で確かめる手順の PREVIEW-019・PREVIEW-025（`docs/manual-tests/preview.md`）の CSP の文字列
- 画面の IPC がカスタムプロトコルで通るので、`postMessage` に落ちる警告（`IPC custom protocol failed`）が出なくなる
