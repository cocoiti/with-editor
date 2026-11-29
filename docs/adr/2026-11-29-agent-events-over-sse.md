---
status: accepted
domain: mcp
summary: エージェントへの知らせは、MCP と同じ待ち受け（127.0.0.1・同じポート・同じトークン・同じ検査のミドルウェア）の GET /events の SSE で出し、同じ内容を MCP のツール（read_chat_messages）でも読めるようにする（WebSocket・MCP の通知と購読・ツールだけ・別のポート・URL の問い合わせのトークンは却下）
related: [docs/spec/chat.md, docs/spec/mcp.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/mcp/events.rs, crates/with-editor-core/src/mcp/access.rs, crates/with-editor-core/src/chat.rs]
---

# エージェントへの知らせは MCP と同じ待ち受けの GET /events の SSE で出す

## 背景
- [アプリの中のチャット](2026-11-29-in-app-chat-to-agents.md)で人が送ったメッセージに、エージェントがすぐ反応できるようにしたい。読みに来るのを待つだけでは、人が送ったことにエージェントが気づけない
- PMO（Claude Code）は Monitor で `curl -N` の出力を 1 行ずつ受ける。Monitor は loopback への WebSocket を断る。1 行ごとに知らせるので、1 行で種類と中身が分かる形が要る
- MCP の待ち受けは 127.0.0.1・トークン・Host／Origin の検査をミドルウェアで行っている（[内蔵の MCP サーバ](2026-11-28-mcp-builtin-streamable-http.md)・[接続の検査](2026-11-28-mcp-access-guard-and-session-tracking.md)）

## 決定
- 本体からエージェントへの知らせは、MCP と同じ axum の Router に足した `GET /events` の SSE（`text/event-stream`）で出す。同じポート・同じトークン（`Authorization: Bearer`）で、Router 全体の前の同じ検査のミドルウェアを通す。トークンの作り直し・ポートの変更・終了で接続を切る
- 1 つのイベントは `id:`・`event:`・`data:`（JSON 1 行。`eventId`・`type`・中身）にし、`grep --line-buffered '^data: '` で 1 イベント 1 行になるようにする。番号は通し番号で、`Last-Event-ID` からつなぎ直せるよう最新の 1000 件を覚える
- 同じ内容を MCP のツールでも読めるようにする（チャットは `read_chat_messages`）。SSE を受けないエージェントも使える
- 接続は MCP のセッションとは別に数え（同時に 16 本まで）、セッションの時間切れは当てない。生きているかは 15 秒ごとの `: ping` の書き込みで知る
- 種類はほかの領域（コメントなど）が `docs/spec/chat.md` の表に行を足して増やす

## 却下した案
- WebSocket: Monitor が loopback への WebSocket を断る。`curl` で受けられない
- MCP のサーバからの通知（`notifications/*`・resources の購読）: クライアントが通知をモデルに渡すとは限らず、Monitor で受けられない
- ツールだけ（エージェントが `read_chat_messages` を繰り返し呼ぶ）: 呼ぶまで気づけず、繰り返し呼ぶとエージェントの文脈と手間を食う
- 別のポートで待ち受ける: 設定・接続情報・検査・ポートの変更の扱いが 2 つになる
- トークンを URL の問い合わせ（`?token=`）に入れる: シェルの履歴やログに残る。`curl -H` でヘッダを付けられるので要らない

## 影響
- `docs/spec/chat.md` の「イベントの流れ」（`CHAT-009`〜`CHAT-015`）、`docs/spec/mcp.md` の「接続」（`MCP-058`）
- `crates/with-editor-core/src/mcp/events.rs`（SSE の応答）、`crates/with-editor-core/src/chat.rs`（イベントの記憶と接続）、`crates/with-editor-core/src/mcp.rs`（Router に `/events` を足す・トークンの作り直しで切る）
- 接続情報に `/events` の行を出すのは続く Issue（#72）
