# ADR の目次: comments

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-29-comment-ranges-as-relative-positions](../2026-11-29-comment-ranges-as-relative-positions.md) | 文書のウィンドウと本体の間でコメントの範囲は位置の番号でなく Yjs の RelativePosition の符号化で受け渡す。画面は選んだ範囲を画面の Y.Doc の RelativePosition にして送り切ってから comment_add に渡し、本体はそれを今の本文で辿ってスレッドを作る。本体はスレッドを start・end（StickyIndex の encode_v1 を base64）付きで送り、画面は自分の Y.Doc で位置に直して強調を動かす（UTF-16 の位置の番号を渡す案、行と文字で渡す案、画面が本体の currentText から位置を探す案は却下） | docs/spec/comments.md, crates/with-editor-core/src/comments.rs, src-tauri/src/commands/comments.rs, src/comments/store.ts, src/comments/comments.ts, src/comments/backend.ts |
| [2026-11-29-comments-in-memory-sticky-range](../2026-11-29-comments-in-memory-sticky-range.md) | 本文の範囲に付けるコメントのスレッドは本体の文書の状態に持ち、範囲は yrs の StickyIndex で追い、本文（Y.Text）には入れず、保存はいったんメモリだけにする（人間の決定）。保持は差し替えられる 1 つの型の後ろに置き、後でアプリのデータの領域や文書の隣のファイルに広げられるようにする（本文に書く・今から隣のファイルに残す・画面だけに持つは却下） | docs/spec/comments.md, docs/spec/mcp.md, docs/spec/chat.md, crates/with-editor-core/src/comments.rs, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/mcp/events.rs |
