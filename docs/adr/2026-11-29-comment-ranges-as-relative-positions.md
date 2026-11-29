---
status: accepted
domain: comments
summary: 文書のウィンドウと本体の間でコメントの範囲は位置の番号でなく Yjs の RelativePosition の符号化で受け渡す。画面は選んだ範囲を画面の Y.Doc の RelativePosition にして送り切ってから comment_add に渡し、本体はそれを今の本文で辿ってスレッドを作る。本体はスレッドを start・end（StickyIndex の encode_v1 を base64）付きで送り、画面は自分の Y.Doc で位置に直して強調を動かす（UTF-16 の位置の番号を渡す案、行と文字で渡す案、画面が本体の currentText から位置を探す案は却下）
related: [docs/spec/comments.md, crates/with-editor-core/src/comments.rs, src-tauri/src/commands/comments.rs, src/comments/store.ts, src/comments/comments.ts, src/comments/backend.ts]
---

# 画面と本体の間で、コメントの範囲は RelativePosition の符号化で受け渡す

## 背景
人は文書のウィンドウで選んだ範囲にコメントを付け、右の欄でスレッドを読み、本文の強調を見る（`docs/spec/comments.md` の「画面」）。本体はスレッドの範囲を yrs の `StickyIndex` で持つ（`docs/adr/2026-11-29-comments-in-memory-sticky-range.md`）。画面の `Y.Doc` は正本の複製で、画面で打った文字は少し遅れて本体に届き、エージェントの編集は少し遅れて画面に届く。入力欄で打っている間に範囲の文字が変わる・消えることもある（COMMENT-027）。同時編集の画面操作で対象を位置の番号で持ち、ずれた範囲を指した不具合が前にあった（#38）。

## 決定
- 画面→本体: 選んだ範囲の始まり・終わりを、画面の `Y.Text` の `RelativePosition`（始まりは assoc 0、終わりは assoc -1。本体の `Assoc::After`・`Assoc::Before` と同じ）にして入力の間持つ。付けるときは同期を送り切ってから、`encodeRelativePosition` のバイト列を `comment_add` に渡す。本体は `StickyIndex::decode_v1` で読み、文書のロックの中で今の本文の位置に辿ってから付ける。辿れなければ `RangeOutside`、文字がなくなっていれば `EmptyRange` のエラーにする
- 本体→画面: スレッドは `ThreadPayload`（`Thread` に、範囲の `StickyIndex` を `encode_v1` して base64 にした `start`・`end` を足したもの）で送る。エージェントの編集の記録と同じ形（`docs/adr/2026-11-28-agent-edit-events-to-window.md`）。画面は自分の `Y.Doc` で位置に直し、本文が変わるたびに直し直す。範囲が空になったことは画面でも見つけて覚え、戻さない
- スレッドの変化は `comment-changed` で、その文書のタブがあるウィンドウにだけ送る。本文の変更による範囲の移動は送らない（画面が自分で辿る）

## 却下した案
- UTF-16 の位置の番号を渡す: 画面で選んでから本体で付けるまでに、ほかの変更が入ると別の文字の間に付く。本体から送る範囲も、画面に届くまでの変更でずれ、出し直しの知らせを本文の変更ごとに送る必要がある
- 行と文字で渡す: 位置の番号と同じくずれ、行の数え方を画面と本体でそろえる手間も増える
- 画面が `currentText` や `quotedText` を本文から探して位置を決める: 同じ文字が何か所にもあると決まらない

## 影響
- `COMMENT-018`・`COMMENT-020`・`COMMENT-022`・`COMMENT-027`
- `crates/with-editor-core/src/comments.rs`（`ThreadPayload`・`Comments::add_human_at`・`payloads`）、`src-tauri/src/commands/comments.rs`、`src/comments/store.ts`
- yjs と yrs の `RelativePosition` の符号化（v1）がそろっていることに頼る。そろっていることは、yjs で作ったバイト列を固定して持つ単体テスト（`comments.rs` の `add_human_at_reads_positions_encoded_by_yjs`。yrs が読めることと、yrs が同じバイト列を作ること）で確かめる。画面の受け入れテスト（`e2e/`）は本体を模すので、ここは確かめない。どちらかを上げて符号化が変わったら、テストのバイト列を yjs で作り直して確かめる
