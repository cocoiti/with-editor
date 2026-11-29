---
status: superseded
superseded_by: 2026-11-29-menu-undo-to-document-or-chat
domain: app
summary: メニューの「取り消す」「やり直す」と「with-editor を終了」は OS の既定の項目にせず自前の項目にし、取り消し・やり直しは前にある文書のウィンドウへのイベント（menu-undo・menu-redo）にして画面の Y.UndoManager で戻す
related: [docs/spec/app.md, docs/spec/editor.md, src-tauri/src/menu.rs, src/editor/edit-menu.ts]
---

# 取り消し・やり直しと終了のメニューは自前の項目にし、取り消しは文書のウィンドウへのイベントにする

## 背景
macOS のアプリのメニューには、Tauri の既定の項目（`PredefinedMenuItem::undo`・`redo`・`quit`）がある。既定の「取り消す」は WebView の入力の取り消し（`undo:` のアクション）を呼び、Yjs の文書を通らない。この製品の取り消しは人間の編集だけを戻し、エージェントの編集と外部の変更は戻さない（`docs/spec/editor.md`）。その履歴は画面の `Y.UndoManager` にある。また、終了のときはまだ書いていない自動保存を書いてから終わる（`docs/spec/files.md`）。

## 決定
- 「取り消す」（Cmd+Z）・「やり直す」（Cmd+Shift+Z）は自前の項目にする。選ばれたら、本体は前にある（フォーカスのある）文書のウィンドウ（ラベル `doc-*`）にだけイベント `menu-undo`・`menu-redo` を送り、画面はエディタの `Y.UndoManager` で戻す（`src/editor/edit-menu.ts`）。前に文書のウィンドウがなければ何もしない
- 「with-editor を終了」（Cmd+Q）も自前の項目にし、`AppHandle::exit` で終わる。終了の前の書き込みは、この項目の処理か `RunEvent::Exit` に足す
- 「カット」「コピー」「ペースト」「すべてを選択」は OS の既定の項目にする（ないと WebView で Cmd+C などが効かない）

## 却下した案
- 既定の「取り消す」「やり直す」: WebView の取り消しの履歴は Yjs の更新を知らず、エージェントの編集と混ざった文書を壊れた形に戻しうる。人間の編集だけを戻す条件を満たせない
- メニューに取り消しを置かず、エディタのキーの割り当て（Cmd+Z）だけにする: メニューから選べず、macOS の慣習に合わない。メニューに Cmd+Z を付けるとキーはメニューが先に受け取るので、どちらにしても同じ処理に寄せる必要がある
- 既定の「終了」: 終了の前に自動保存を書く処理を挟む場所がない

## 影響
- APP-026・APP-029、EDIT の取り消しの条件。`src-tauri/src/menu.rs`、`src/editor/edit-menu.ts`
- メニューの Cmd+Z は入力欄（設定のポートの欄など）の取り消しにもならない。入力欄の取り消しは扱わない
- 文書のウィンドウ（Issue #9）は、エディタを作ったら `connectEditMenu` でイベントにつなぐ
