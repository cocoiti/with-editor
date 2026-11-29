---
status: accepted
domain: mcp
summary: MCP のツールは文書を path か documentId（画面と本体のやりとりと同じ、起動してから開いた順の doc-{番号}。パスが変わっても変えず、閉じた番号は使い直さない）のちょうど 1 つで指し、list_documents・read_document が documentId を返す（path だけ・documentId だけ・パスから作る ID・起動し直しても変わらない ID は却下）
related: [docs/spec/mcp.md, docs/spec/comments.md, docs/spec/chat.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/mcp/table_tools.rs]
---

# MCP のツールは path か documentId のちょうど 1 つで文書を指す

## 背景
- MCP のツールは文書をファイルのパス（`path`）で指していた。「別の場所に保存」や、今後の名前の変更・別名で保存・アプリの外での移動の追いかけでパスが変わると、エージェントが覚えたパスが `NOT_OPEN` になる。今後足す名称未設定の文書（ファイルのない文書）はパスで指せない
- 画面と本体のやりとりはすでに文書の ID `doc-{連番}` で文書を指し（[タブの ADR](2026-11-29-tabs-address-documents-by-id.md)）、チャットの `openDocuments`・`focusedDocumentId` とコメントのスレッドの `documentId` もその値をエージェントに見せている。同じ文書に 2 つの ID を持たせたくない
- エージェントが触れるのは開いている文書だけという決定（[ADR](2026-11-28-single-human-local-agents.md)）は変えない

## 決定
- 文書の ID は、画面と本体のやりとりで使う `doc-{番号}` をそのまま MCP の `documentId` にする。番号はアプリを起動してから文書を開いた（作った）順の通し番号で 1 から。パスが変わっても変えず、閉じた文書の番号は使い直さない（同じファイルを開き直すと新しい番号）
- 文書を受けるすべてのツール（テキスト・表・コメント）は `path` か `documentId` のちょうど 1 つを受ける。`inputSchema` では両方を任意にし、説明に「どちらか 1 つ」と書く。`list_comments` は任意で 1 つ
- `list_documents` の各文書と `read_document` の結果に `documentId` を返す。ほかの成功の結果は変えない
- 開いていない ID（形の違うもの・閉じた文書のもの）は、開いていないパスと同じ `NOT_OPEN` にする

## 却下した案
- `path` だけで指す: パスが変わると見失い、名称未設定の文書を指せない
- `documentId` だけで指す: 今のエージェントの呼び方と、ファイルのパスで指すやり方（Claude Code が自分の読んだファイルのパスで指す）を壊す
- パスから作る ID（ハッシュなど）: パスが変わると ID も変わり、`path` で指すのと変わらない
- 起動し直しても変わらない ID（ファイルに保存する UUID など）: 文書がアプリのメモリにしかない今、覚えておく先がなく、ファイルの外に状態を持つことになる。必要になったら置き換える
- MCP 用に別の ID を振る: 同じ文書に 2 つの ID ができ、チャット・コメントの `documentId` とツールの入力を取り違える

## 影響
- `MCP-085`〜`MCP-091`。既存の `MCP-004`・`MCP-005`・`MCP-014` などは `path` で指す条件のまま
- [コメントのツール](2026-11-29-comments-in-memory-sticky-range.md)が `path` だけで受けていたのを揃え、`add_comment` で文書の指定がないときの文を `path か documentId のどちらかを指定してください。` にする
- 起動し直したあとに前の起動の ID を渡すと、同じ番号の別の文書を指すことがある。エージェントには `list_documents` で確かめ直してもらう
- 実装は `crates/with-editor-core/src/mcp.rs` の文書の解決の 1 か所にまとめ、テキスト・表・コメントのツールが共通に使う
