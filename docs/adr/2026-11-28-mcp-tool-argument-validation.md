---
status: accepted
domain: mcp
summary: MCP のツールの入力は rmcp の型付きの逆シリアライズに任せず、生の JSON のオブジェクトで受けて本体で検査し、形の違いも INVALID_ARGUMENT のツールの結果で返す（inputSchema は別の型から作る）
related: [docs/spec/mcp.md, crates/with-editor-core/src/mcp.rs]
---

# ツールの入力は本体で検査し、形の違いも INVALID_ARGUMENT のツールの結果で返す

## 背景
- SPEC（`docs/spec/mcp.md` の「エラー」）は、入力が足りない・形が違う（`path` が絶対パスでない、`startLine` が整数でない・1 未満、など）ときに `isError: true` のツールの結果で `INVALID_ARGUMENT: {どの入力がどう違うか}` を返すと定める
- rmcp 3.12 の `Parameters<T>` は、入力を `T` に逆シリアライズできないと `isError: true` のツールの結果を返す（`router/tool.rs` の `into_tool_argument_error`）。ただし文は英語の `failed to deserialize parameters: {serde の文}` に固定され、SPEC の `INVALID_ARGUMENT: {説明}` の形と日本語の説明にできない。エージェントはエラーの種類を先頭の符号で見分けられず、どの入力をどう直すかも serde の文からしか読めない
- 以後の編集のツール（`replace_text`・`insert_text`・`replace_section`）も、位置の指定が 0 個・2 個以上などを同じ形で返す必要がある

## 決定
- 各ツールは入力を rmcp の `JsonObject`（生の JSON のオブジェクト）で受け、`mcp.rs` の検査の関数（`path_arg`・`line_arg` など）で取り出す。足りない・型が違う・範囲の外は、すべて `INVALID_ARGUMENT` のツールの結果にする
- `tools/list` の `inputSchema` は、検査には使わない説明のための型（`ReadDocumentInput` など、`JsonSchema` だけを導く）から `#[tool(input_schema = ...)]` で作る。検査の規則を変えたら、この型も合わせる
- 知らない入力の名前は無視する

## 却下した案
- `Parameters<T>` の型付きの逆シリアライズ（rmcp の既定）: 形の違いは `isError` のツールの結果になるが、文が英語の `failed to deserialize parameters: ...` に固定され、SPEC の `INVALID_ARGUMENT: {説明}` の形と日本語の説明を返せない
- 各フィールドを `serde_json::Value` にした型を `Parameters` で受ける: 必須の入力がないときに逆シリアライズで落ちる。`#[serde(default)]` を付けると `inputSchema` から `required` が消える
- 逆シリアライズのエラーを rmcp の層で包み直す: rmcp の内部（`FromContextPart`）を置き換える必要があり、版を上げるたびに壊れやすい

## 影響
- `MCP-010`・`MCP-018`・`MCP-019`・`MCP-020` と、以後のツールの `INVALID_ARGUMENT`
- `crates/with-editor-core/src/mcp.rs`: 入力の型（`*Input`）と検査（`*Args::parse`）が二重になる。`tools_have_descriptions_and_output_schemas` の単体テストで `inputSchema` の形を確かめる
