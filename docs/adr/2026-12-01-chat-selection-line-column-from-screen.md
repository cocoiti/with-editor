---
status: accepted
domain: chat
summary: 本文なしのメッセージの selection は {startLine, startColumn, endLine, endColumn, text} にし、行は read_document と同じ 1 から、列は行の先頭からの Unicode のコードポイントで 1 から数える。範囲は押した時点に画面がエディタの主の選択範囲から作って chat_notify で送り、本体は位置を確かめて 10000 文字を超える text を null にするだけにする（文字の位置・UTF-16・本体が今の本文から作る案は却下）
related: [docs/spec/chat.md, docs/spec/mcp.md, crates/with-editor-core/src/chat.rs, crates/with-editor-core/src/mcp.rs, src-tauri/src/commands/chat.rs, src/chat/notify.ts, src/chat/backend.ts, src/document/tab.ts]
---

# 選んでいる範囲は行と列（コードポイント）にし、押した時点に画面が作って送る

## 背景
- #175 で、人のメッセージに選んでいる範囲を足す。`read_chat_messages` とイベントの流れの `chat.message` の両方に同じ形で出し、エージェントが MCP のツールで読む手がかりにする
- エージェントが本文を読むツールは行で指す（`read_document` の `startLine`・`endLine`）。編集のツールはテキストのアンカーで指し、文字の位置は使わない
- 本体はエディタの選択範囲を持たない。押してから本体が受け取るまでに人やエージェントが本文を変えることがある

## 決定
- 形は `{"startLine", "startColumn", "endLine", "endColumn", "text"}`。行は `read_document` と同じ数え方で 1 から、列は行の先頭からの Unicode のコードポイントの数で 1 から。`end` は最後の文字の直後。後ろ向きの選択も前の端を `start` にする。範囲が空なら `selection` は null
- `text` は範囲の文字そのまま。10000 文字（`MAX_TEXT_CHARS` と同じ）を超えるときは null にして位置だけを渡す
- 範囲は押した時点に画面（`src/chat/notify.ts` の `selectionOf`）がエディタの主の選択範囲から作り、文書の ID と一緒に IPC のコマンド `chat_notify` で送る。本体（`Chat::notify_human`）は、文書が開いているか・位置が 1 以上で `start` が `end` より前かを確かめ、`text` が 10000 文字を超えていれば null にして履歴に入れる。画面も 10000 文字を超えると分かれば文字を送らない（大きな選択を IPC で運ばないため）

## 却下した案
- 文字の位置（オフセット）: エージェントのツールに文字の位置で読む口がなく、行に直す手間がエージェントに残る。UTF-16 の位置は JavaScript の都合で、ほかの言語のクライアントと数え方が食い違う
- 列を UTF-16 の単位で数える: 絵文字などで本体（Rust の文字）と画面の数え方がずれる。`read_document` の内容を読むエージェントにも合わない
- 本体が今の本文から範囲を作る（画面は位置だけを送る）: 押してから受け取るまでに本文が変わると、押した時点の文字と違うものを `text` にしてしまう。押した時点の写しにする SPEC の決まりに合わない
- `text` を付けない（位置だけ）: エージェントが読み直す 1 往復が要る。長い選択だけ null にすれば大きさは抑えられる

## 影響
- `CHAT-038`・`CHAT-039`・`CHAT-041`。`ChatMessage` に `selection` が増え、`read_chat_messages` の `outputSchema` に `ChatSelection` が入る（`crates/with-editor-core/src/mcp.rs` の単体テスト）
- チャットの欄から送った人のメッセージとエージェントのメッセージの `selection` は null
