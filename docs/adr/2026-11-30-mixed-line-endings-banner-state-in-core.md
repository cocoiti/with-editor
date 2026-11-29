---
status: accepted
domain: files
summary: LF と CRLF が混ざったファイルは、本体が読んだ内容を LF にする前に文書の文字コードで読んだ文字で数え、帯に出す数と「閉じる」で消したことを保存の状態（SaveStatus の mixedLineEndings）に持って画面へ知らせ、行ごとの改行コードは覚えず保存のときに文書の改行コードへそろえる
related: [docs/spec/files.md, docs/spec/editor.md, crates/with-editor-core/src/text.rs, crates/with-editor-core/src/save.rs, crates/with-editor-core/src/document.rs, src-tauri/src/commands/document.rs, src/document/tab.ts]
---

# 混ざった改行は本体が読んだときに数え、帯の状態は保存の状態に持つ

## 背景
- 文書の中の改行は LF で持ち、保存のときに最初の改行で決めた改行コードを当てる（`text::encode`）。LF と CRLF が混ざったファイルは、人が知らないうちに全部そろえて書かれる
- 帯は文書に続く状態を出す欄で、ほかの帯（なくなった・外部の変更）は本体が保存の状態で知らせ、画面は届いた状態どおりに出す
- 数える時点（開く・取り込み・開き直す・戻す）は本体がファイルを読む所で、画面は LF にした本文しか持たない

## 決定
- 数えるのは `text`（`mixed_line_endings`）で、文書の文字コードで読み BOM を除いた文字を `\r\n` を `\n` にする前に数える。`Decoded` と `decode_counting` が数を返す。単独の `\r` は数えず、本文にも文字のまま残す
- 開いたときの数は `DocumentState` に入れ、保存を始めるときに保存の状態へ移す。帯に出す数（`mixed`）と最後に数えた数（`counted`）を保存の状態に持ち、`SaveStatus.mixed_line_endings`（画面へは `mixedLineEndings: {lf, crlf} | null`）で知らせる。文言は画面と本体の両方が同じ形で作る
- 文書に読んだ内容を入れたとき（取り込み・「ディスクの内容にする」・開き直す・戻す）は数え直して出し直す。読んだファイルが文書に入れた内容と同じだったとき（`Checked::Unchanged`）は、数が前と変わったときだけ出し直す（改行だけが変わったファイル・FILE-262 の戻ったファイルに合わせ、同じファイルの読み直しで閉じた帯を出さない）
- 「閉じる」は本体のコマンド `document_dismiss_line_endings`（`Saver::dismiss_mixed_line_endings`）で保存の状態から消す。保存を書き終えたら消す

## 却下した案
- 行ごとの改行コードを覚えてそのまま書き戻す: 文書は LF の 1 本の Y.Text で、エージェントの編集・外部の変更の取り込みで行が動くたびに対応を保つ仕組みが要る。SPEC は BBEdit・CotEditor と同じく知らせてそろえる形に決めた
- 「閉じる」を画面だけで消す: 保存の状態は編集のたびに届き、タブを開き直す・ウィンドウを開き直すと数がまた届くため、画面が「閉じた数」を覚え続ける必要がある。本体に持てば帯の正本が 1 つになる
- 監視の知らせで読むたびに必ず数え直す: 内容の変わらない知らせ（自分の保存・touch）で閉じた帯が戻る

## 影響
- FILE-259〜FILE-262・FILE-005。`crates/with-editor-core/src/save.rs`（`State::count`・`recount`）、`src/document/tab.ts`（`MIXED_LINE_ENDINGS_BANNER_ID`）
- 「複製…」の新しい文書・名称未設定の文書・ファイルのない復元では数えない（読まないため）
