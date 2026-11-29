---
status: accepted
domain: mcp
summary: テキストの編集のツール（replace_text・insert_text・replace_section）の位置は、ちょうど 1 か所に完全一致するテキスト（アンカー）と見出しのパスで指定し、行番号・文字のオフセットは編集の位置に使わない（2026-11-28 の決定を書き直したもの。行番号・文字のオフセット・古ければ拒否する版・あいまい一致は却下）
related: [docs/spec/mcp.md, docs/spec/sync.md, crates/with-editor-core/src/mcp.rs]
---

# テキストの編集の位置はアンカーのテキストと見出しのパスで指定する

## 背景
この決定は `2026-11-28-mcp-text-anchor-positioning` で人間が承認し（2026-11-28、`docs/design/concept.md` 6.4 のおすすめを MCP の接続方式とあわせて）、`2026-11-28-mcp-table-position-value-check` がテキストの部分をそのまま引き継いだ。ところが表の ADR がテキストの ADR を `superseded` にし、表の ADR も `2026-11-29-mcp-edit-base-version-conflict` に `superseded` にされたため、有効なままの決定が目次（`index/mcp.md`）から消えていた。この ADR は 2 つの ADR のテキストの部分を引き継いで今の形で書き直したもので、新しい決定は足さない。

事情は元のまま。人間が同時に書いているので、エージェントが読んだ時点の位置は編集のツールを呼ぶ時点ではずれている。間違った場所を黙って書き換えることが、このプロダクトでいちばん避けたい壊れ方になる。LLM は文字数を正確に数えられない。主な使い方は「この節を書いて」「ここを直して」。

## 決定
- `replace_text` は置き換える元のテキスト（`oldText`）で、`insert_text` はアンカーのテキスト（`before`／`after`）・文書の先頭末尾（`at`）・見出しのパス（`sectionEnd`）のちょうど 1 つで、`replace_section` は見出しのパス（`heading`）で位置を指定する
- アンカーは、ツールを受け取った時点の正本で探し、ちょうど 1 か所に完全一致したときだけ編集する。0 か所なら `NOT_FOUND`、2 か所以上なら一致した数を入れた `AMBIGUOUS` を返し、文書は変えない
- 見出しのパスは `親 > 子` の形で、末尾の部分だけでもよい。当たらなければ `HEADING_NOT_FOUND`、2 つ以上に当たれば `HEADING_AMBIGUOUS` で候補を返す
- 位置を探してから書くまでは 1 回の変更で、ほかの変更は割り込まない
- 行番号は `read_document`・`get_outline` の表示と、編集の結果（`startLine`・`endLine`）の目安だけに使う
- エラーの文には、次にどうすればよいか（読み直す・前後の文を足す・親の見出しを足す）を入れる

## 却下した案
- 行番号: 数えやすいが、人間が上で改行するとずれ、違う行を黙って書き換える
- 文字のオフセット: LLM が正確に数えられず、人間の入力でもずれる
- 版（リビジョン）を付けて古ければ拒否する: 安全だが、人間が打ち続けている間はエージェントの編集がほとんど拒否される（範囲が重なるときだけ断る任意の `baseVersion` は、この理由に当たらないとして `2026-11-29-mcp-edit-base-version-conflict` で足した）
- あいまい一致（空白の違いなどを許す）: 意図と違う箇所に当たる危険が増える。完全一致に絞る

## 影響
- `MCP-007`〜`MCP-013`、`SYNC-004`。`crates/with-editor-core/src/mcp.rs`
- Claude Code の `Edit`（`old_string`）と同じ考え方なので、エージェントが慣れている
- 短いアンカーが偶然 1 か所に一致する危険は残る。強調と 1 件ずつの取り消し（`docs/spec/agent-edits.md`）で人間がすぐ戻せるようにして補う
- 表のツールの位置（番号と今の値の照合）と版の照合は、`2026-11-28-mcp-table-position-value-check` を引き継いだ `2026-11-29-mcp-edit-base-version-conflict` のまま
