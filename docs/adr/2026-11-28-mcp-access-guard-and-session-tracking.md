---
status: accepted
domain: mcp
summary: MCP の接続の検査（Host → Origin → トークン）は rmcp の前に置く自前の axum のミドルウェアで行い、セッションの始まり・終わりは rmcp の LocalSessionManager を包む SessionManager で記録する（rmcp の Host・Origin の検査と HTTP の層の自作は却下）
related: [docs/spec/mcp.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/mcp/access.rs, crates/with-editor-core/src/mcp/session_manager.rs, crates/with-editor-core/src/session.rs]
---

# 接続の検査は rmcp の前の自前のミドルウェアで、セッションの記録は rmcp のセッション管理を包んで行う

## 背景
SPEC（`docs/spec/mcp.md` の「接続」「セッション」）は、`Host` → `Origin` → `Authorization` の検査の順番、それぞれの応答の本文（`Forbidden: Host` など）、`/mcp` 以外のパスも検査の後に 404 にすること、作り直したトークンを直後から使うことを定める。セッションは ID・エージェントの名前（番号付き）・始まった時刻を持ち、DELETE・リクエストのない 10 分・サーバの停止・トークンの作り直しのどれで終わっても 1 回だけ終わる。`docs/adr/2026-11-28-mcp-builtin-streamable-http.md` は、rmcp で足りなければ HTTP の層を自分で書くとしていた。rmcp 3.12 の `StreamableHttpServerConfig` にも `allowed_hosts`・`allowed_origins` の検査がある。

## 決定
- 検査は `axum::middleware` の自前のミドルウェア（`mcp/access.rs`）で、Router の全体（`/mcp` と 404 の fallback）の前に置く。rmcp の Host の検査は切り、Origin の検査は使わない
- トークンは `Arc<RwLock<String>>` で持ち、リクエストのたびに読む。比較の時間は期待するトークンの長さだけで決まるように自前で書く（依存は足さない）
- セッションは rmcp の `LocalSessionManager` を包む `SessionManager`（`mcp/session_manager.rs`）で記録する。`initialize_session` が成功したら `clientInfo.name` から名前を決めて一覧（`session.rs` の `Sessions`）に入れ、`close_session` で一覧から消す。rmcp は DELETE・リクエストのない時間の超過（`SessionConfig::keep_alive` に 10 分を入れる）・サーバの停止のどれでも `close_session` を呼ぶ
- トークンの作り直しでは、トークンを替えてから一覧のすべてのセッションを `close_session` で閉じる

## 却下した案
- rmcp の `allowed_hosts`・`allowed_origins`: ホスト名だけならどのポートも通し、`Origin` のポートの扱いも SPEC と違う。トークンの検査より後に順番を決められず、応答の本文も SPEC の形にできない
- HTTP の層（Streamable HTTP のセッション・SSE）を自分で書く: rmcp で足りるのに、プロトコルの細部を自分で追うことになる
- `ServerHandler::initialize` で名前を記録する: 初期化の時点ではセッションの ID がハンドラに渡らず、終わりも知れない

## 影響
- `MCP-002`・`MCP-003`・`MCP-016`・`MCP-024`〜`MCP-032` がこの決定に当たる
- rmcp を上げるときは、`SessionManager` のメソッドが増えていないか、`close_session` が終わりのどの理由でも呼ばれるかを確かめる（`mcp_029`・`mcp_028` の受け入れテストで確かめられる）
- `keep_alive` は rmcp のセッションの worker に届くイベントで延びる。SSE の ping は延ばさない
