---
status: superseded
superseded_by: 2026-11-29-tabs-address-documents-by-id
domain: cross
summary: 閉じる・保存・Cmd+Q は本体が閉じる・終了の要求を止め、画面にイベントで未送信の変更を送り切らせて返事（最長 2 秒）を待ってから書き、止められない Dock の「終了」は RunEvent::Exit で書けるものだけ書く
related: [docs/spec/files.md, docs/spec/app.md, src-tauri/src/closing.rs, src-tauri/src/lib.rs, src/document/window.ts, src/document/sync.ts, crates/with-editor-core/src/autosave.rs]
---

# 閉じる・終了の前に画面へ送り切らせ、書いてから閉じる

## 背景
`docs/spec/files.md` の「閉じる」と `docs/spec/app.md` の「起動と終了」は、打った直後に閉じても・終了しても打った内容をファイルに残すこと（FILE-013・FILE-038・APP-033）と、書けないときは閉じずにダイアログで尋ねること（FILE-039・APP-034）を求める。画面（WebView）の変更は IPC で本体の正本へ送るので、閉じる瞬間には送っている途中の変更がありうる。自動保存は本体（`with-editor-core`）にあり、閉じるボタン・Cmd+W・Cmd+Q・Dock の「終了」は本体（Tauri）が受け取る。macOS の Dock の「終了」は `applicationWillTerminate` で知らされ、Tauri（tao）では `RunEvent::Exit` だけが届き、止められない。

## 決定
- 閉じるボタンは `WindowEvent::CloseRequested` を `prevent_close` で止め、Cmd+W・Cmd+S・Cmd+Q は自前のメニューの項目で受け取る。どれも本体から文書のウィンドウにイベント `document-flush` を送り、画面は送っている途中の同期のメッセージがすべて終わってから（`DocumentSync.flush`）コマンド `document_flushed` を呼ぶ
- 本体は返事を最長 2 秒（`FLUSH_TIMEOUT`）待ち、待たずにすぐ書く（`DocumentWindows::write_pending`・`save`）。書けたら `WebviewWindow::destroy` で閉じ、書けなかったら tauri-plugin-dialog で「保存せずに閉じる」「キャンセル」を尋ねる。Cmd+Q は全部の文書を書いてから、書けなかった文書を 1 つずつ尋ね、最後に `app.exit(0)` を呼ぶ
- Dock の「終了」は止められないので、`RunEvent::Exit` でまだ書いていない自動保存を書くだけにする。画面に送り切らせることと、書けないときのダイアログは行わない
- 未保存の印（`a.md ●`）は本体がウィンドウの題名に付け外しし、帯の文言は本体から `document-save-status` で画面に送る

## 却下した案
- 自動保存だけに任せ、閉じるときは正本にある分だけ書く: 打ってから IPC が届くまでの変更を失いうる（FILE-013・FILE-038 を満たせない）
- 画面の `onCloseRequested` で閉じる手順を持つ: 閉じるボタンには効くが、Cmd+Q・Dock の「終了」は画面を通らず、本体の終了の手順と 2 つに分かれる
- 返事を待たずに一定時間だけ待つ: 画面が早く送り終えても待たされ、遅いときは足りない
- Dock の「終了」を止めるため、objc で `applicationShouldTerminate:` を差し替える: tao のアプリの delegate に手を入れることになり、依存と unsafe のコードが増える。APP-035 は書いてから終わることだけを求める

## 影響
- FILE-013・FILE-038・FILE-039・APP-033・APP-034・APP-035。`src-tauri/src/closing.rs`、`src/document/window.ts`
- Dock の「終了」では、画面からまだ届いていない打ったばかりの変更と、書けない文書の内容は残らない（記録に出すだけ）。これを満たす必要が出たら、`applicationShouldTerminate:` で終了を遅らせる案で置き換える
- 画面が応えないときも、閉じる・終了は 2 秒で先に進む
