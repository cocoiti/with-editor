---
status: accepted
domain: cross
summary: デスクトップアプリの枠組みを Tauri にし、画面は TypeScript（CodeMirror 6・Yjs）、本体は Rust（yrs・rmcp）で作る
related: [docs/design/concept.md, docs/spec/app.md, docs/spec/sync.md, docs/spec/mcp.md]
---

# デスクトップアプリの枠組みを Tauri にする（画面は TypeScript、本体は Rust）

## 背景
with-editor は、人間が編集している文書を AI エージェントが MCP 経由で同時に読み書きするエディタ。当初は「TypeScript で作る」と決めていたが、人間からブラウザの Web アプリではなくアプリにしたいという要望があり、デスクトップアプリの枠組みを選ぶ必要が生じた。アプリの本体は、文書の正本（CRDT）・ファイルの読み書きと監視・MCP サーバを持つ。画面は日本語の IME を含むテキスト編集が中心で、エディタ部品の成熟度が重要になる。

## 決定
- 枠組みは Tauri（2 系）にする
- 画面（WebView）は TypeScript で書き、エディタ部品は CodeMirror 6、CRDT は Yjs（y-codemirror.next）を使う
- 本体は Rust で書き、文書の正本は `yrs`（Yjs と形式・同期の手順が互換）、MCP サーバは公式の Rust SDK `rmcp` を使う
- 人間の決定（2026-11-28）

## 却下した案
- Electron（全部 TypeScript）: MCP の公式 TypeScript SDK・Yjs・CodeMirror が 1 つの言語とプロセスにそろい、Playwright でアプリを起動したテストもできる。だが、アプリが大きく（100MB 以上）メモリを使う。人間は本体を Rust にした軽さ・堅さを選んだ
- Rust だけ（egui / iced / gpui など）: 1 つの言語で軽いが、日本語の IME（変換中の文字の表示・候補の位置）の対応が弱く、装飾・Markdown のハイライト・他者のカーソルを備えたテキスト編集の部品がそろっていない。エディタを自作することになり、日本語の入力という主な用途に直結するリスクが大きい
- Wails（Go）・Neutralinojs・Flutter など: CodeMirror 相当の部品や MCP の SDK の実績の点で比べる対象から外した

## 影響
- 言語が 2 つになる。テストは Rust（`cargo test`）と TypeScript の両方を持つ（コマンドは最初の Issue で決める）
- 画面の Yjs と本体の yrs の間で、同時の編集が収束することを最初に確かめる（`docs/spec/sync.md`）
- rmcp の Streamable HTTP の成熟度を最初に確かめる（`docs/spec/mcp.md`）
- macOS では tauri-driver（WebDriver）が使えないため、画面を含む受け入れテストの方法を最初の Issue で決める
- SPEC は枠組みに依らない書き方にしてある。枠組みを変えるときは、この ADR を置き換える
