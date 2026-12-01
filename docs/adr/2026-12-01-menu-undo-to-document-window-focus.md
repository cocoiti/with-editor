---
status: accepted
domain: app
summary: メニューの「取り消す」「やり直す」は自前の項目のまま前にある文書のウィンドウにだけ menu-undo・menu-redo を送り、画面がフォーカスで振り分ける（チャットの欄の送る欄にあれば送る欄の入力を画面で持つ取り消しの履歴で戻し、なければ選んでいるタブの文書の人間の編集を戻す）
related: [docs/spec/app.md, docs/spec/chat.md, docs/spec/editor.md, src-tauri/src/menu.rs, src/editor/edit-menu.ts, src/chat/input-history.ts, src/chat/panel.ts, src/document/window.ts]
---

# 取り消し・やり直しのメニューは前の文書のウィンドウに送り、画面がフォーカスで振り分ける

## 背景
- [2026-11-29-menu-undo-to-document-or-chat](2026-11-29-menu-undo-to-document-or-chat.md) は、「取り消す」「やり直す」を前にある文書のウィンドウか前にあるチャットのウィンドウに送ると決めた
- [2026-12-01-chat-side-panel-in-document-window](2026-12-01-chat-side-panel-in-document-window.md) でチャットのウィンドウをなくし、送る欄は文書のウィンドウの中のチャットの欄に移った。本体はウィンドウの中のどこにフォーカスがあるかを知らない
- 届け先の決め方が変わるので、前の ADR を置き換える

## 決定
- 引き継ぐ: 「取り消す」（Cmd+Z）・「やり直す」（Cmd+Shift+Z）・「with-editor を終了」（Cmd+Q）は自前の項目のまま。カット・コピー・ペースト・すべてを選択は OS の既定の項目のまま。文書は `Y.UndoManager` で人間の編集だけを戻す。送る欄は値と選択の範囲の履歴を画面で持ち（`src/chat/input-history.ts`）、それで戻す
- 本体は、前にある（フォーカスのある）文書のウィンドウにだけ `menu-undo`・`menu-redo` を送る。なければ何もしない（設定のポートの欄などの取り消しは扱わない）
- 文書のウィンドウの画面は、フォーカスがチャットの欄の送る欄にあれば送る欄の取り消し・やり直しにして文書には届けず、そうでなければ今までどおり選んでいるタブの文書に届ける
- 「タブを閉じる」（Cmd+W）・「ウィンドウを閉じる」は、フォーカスがチャットの欄にあってもタブ・ウィンドウを閉じる（チャットのウィンドウを閉じる特別扱いはなくす）

## 却下した案
- 本体がフォーカスのある欄を画面から知らされて振り分ける: フォーカスが動くたびに IPC が要り、メニューを選ぶ時機と食い違うことがある。画面はその場で `document.activeElement` を見られる
- 送る欄でだけ OS の既定の取り消し（`document.execCommand("undo")`）を使う: メニューの Cmd+Z はメニューが先に受け取るので届かず、前の ADR で却下した理由（非推奨・画面が値を入れ直すと食い違う）も変わらない
- 送る欄にフォーカスがあるときは取り消しを効かせない: APP-145 を満たせず、macOS の入力欄の慣習に合わない

## 影響
- `APP-026`・`APP-029`・`APP-145`、EDIT の取り消しの条件。`src-tauri/src/menu.rs`、`src/document/window.ts`（振り分け）、`src/chat/panel.ts`、`src/chat/input-history.ts`
- 前の ADR は superseded にする
