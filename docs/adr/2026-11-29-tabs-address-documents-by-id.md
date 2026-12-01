---
status: superseded
domain: cross
summary: 1 つの文書のウィンドウが複数の文書（タブ）につながるよう、画面と本体のやりとり（IPC のコマンド・Channel・イベント）は文書の ID で文書を指し、タブの並びは本体が持ち、エージェントの色・送り切り・未保存の印は文書ごとに扱う
related: [docs/spec/app.md, docs/spec/files.md, docs/spec/sync.md, docs/spec/agent-edits.md, docs/spec/editor.md, crates/with-editor-core/src/tabs.rs, crates/with-editor-core/src/sync.rs, src-tauri/src/tabs.rs, src-tauri/src/closing.rs, src-tauri/src/commands/document.rs, src-tauri/src/commands/agent_edits.rs, src/document/window.ts, src/document/tab.ts, src/document/backend.ts]
superseded_by: 2026-12-01-agent-color-by-name
---

# 画面と本体は文書の ID で文書を指し、1 つのウィンドウが複数の文書のタブにつながる

## 背景
- 置き換える 3 件（[同期](2026-11-28-window-sync-over-ipc.md)・[エージェントの編集のイベント](2026-11-28-agent-edit-events-to-window.md)・[閉じる前の送り切り](2026-11-28-flush-before-close-and-exit.md)）は「1 つのウィンドウ = 1 つの文書」を前提に、呼んだウィンドウのラベルで文書を決め、色をウィンドウごとに割り当て、未保存の印をウィンドウの題名だけで出していた
- Issue #31 で 1 つの文書のウィンドウに複数のファイルをタブで開く（`docs/spec/app.md` の「タブ」）。選んでいないタブの文書も正本との同期を続け、閉じる・終了のときは文書ごとに送り切って尋ねる。置き換えは人間が 2026-11-29 に承認した

## 決定
- 文書は ID `doc-{連番}`（`DocumentWindows`）、文書のウィンドウはラベル `window-{連番}` で別に数える。タブの並び・選んでいるタブ・最後に前面にあった文書のウィンドウは本体の `with_editor_core::tabs::Tabs` が持ち、変えたらそのウィンドウにイベント `document-tabs`（番号 `revision` 付き）を送る。画面はタブを押す・閉じる・Cmd+数字などをコマンド（`tab_select` など）で本体に頼む
- IPC のコマンドは引数 `documentId` で文書を指す。本文が生のバイト列の `document_sync` だけはヘッダ `document-id` で渡す。本体は、その文書が呼んだウィンドウのタブでなければ断る。Channel はタブの文書ごとに 1 本（`document_sync_connect` を文書ごとに呼ぶ）。y-sync の形・出どころ `human:{文書の ID}`・SyncStep1 からのつなぎ直しは変えない
- 本体→画面のイベントは、文書のタブがあるウィンドウに送り、中身に `documentId` を付ける（`document-flush`・`document-save-status`・`document-imported`・`agent-edit-added`）。画面は `documentId` でタブに振り分け、付いていないもの（セッションの変化）はすべてのタブに届ける
- エージェントの色は、画面でタブの文書ごと（記録の store ごと）に割り当てる。数え方と、終わったセッションの色を使い直さないことは変えない
- 閉じる・保存・終了の前の送り切り（画面の未送信の変更を正本へ入れる。返事を最長 2 秒待つ）は文書ごとに行う。ファイルに書くかどうか・いつ書くか（自動保存の間隔など）はこの ADR では決めず、保存の決まり（[ローカルのファイルが正本](2026-11-28-local-file-canonical.md)、のちに置き換える ADR）に任せる。タブを閉じる・ウィンドウを閉じる（すべてのタブ）・終了で、書けない文書はそのタブを選んでからダイアログを出す。ウィンドウの題名には選んでいるタブの文書の未保存の印だけを本体が付け、タブの印は `document-tabs` の `dirty` で画面が出す
- 画面はタブごとに `Y.Doc`・エディタ・人間の取り消しの履歴を持つ。選んでいないタブのエディタは DOM から外したまま持ち、スクロールの位置は `scrollSnapshot` を変更に合わせてずらして戻す

## 却下した案
- 画面がタブの並びを持つ: 閉じる・終了の手順（本体）がダイアログの前にタブを選べず、メニューの「次のタブを表示」を押せるか・開く先のウィンドウを本体が知れない
- 1 つのエディタ（`Y.Doc`）を切り替えて使い回す: 取り消しの履歴・検索の欄・カーソルをタブごとに作り直す必要があり、選んでいない文書の同期も止まる
- タブごとに WebView を分ける（Tauri の複数の webview）: Tauri の `unstable` の機能が要り、タブの列と帯の欄を WebView をまたいで並べることになる
- macOS のネイティブのタブ（ウィンドウのタブ化）: 実体はタブごとのウィンドウで、tao からは扱いにくく、タブの列の振る舞い（幅・区別の名前・未保存の印）を SPEC のとおりに作れない
- ウィンドウのラベルで文書を決めたままにし、タブの文書だけ ID で指す: 同じ種類のやりとりに 2 つの指し方が残り、取り違えの確かめ（呼んだウィンドウのタブか）ができない

## 影響
- `APP-037`〜`APP-055`・`FILE-058`〜`FILE-060`・`EDIT-013`・`AGENT-029`・`SYNC-012`・`SYNC-013`、既存の `APP-008`・`APP-029`・`APP-033`〜`APP-035`・`FILE-013`・`FILE-038`・`FILE-039`
- [メニューの取り消し](2026-11-28-menu-undo-as-window-event.md)と[エージェントの編集の取り消し](2026-11-28-agent-edit-revert-in-window.md)は置き換えない。前者はウィンドウが受けた `menu-undo`・`menu-redo` を選んでいるタブの文書に効かせる、後者はタブごとの `Y.Doc` と取り消しの履歴で行う、と読み替えれば決定はそのまま成り立つ
- 画面の受け入れテスト（`e2e/`）の模した本体は `document_window_tabs` とタブのコマンドを模す。複数のタブは文書ごとの正本と、`documentId` の付いたイベントで確かめる
