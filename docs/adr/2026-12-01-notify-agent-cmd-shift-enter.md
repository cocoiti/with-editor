---
status: accepted
domain: chat
summary: 「エージェントに知らせる」はメニューの「編集」の項目にして Cmd+Shift+Enter を付け、前にある文書のウィンドウに menu-notify-agent を送って画面がフォーカスに依らず選んでいるタブの文書と範囲を送る。入力欄（チャットの送る欄・コメントの欄・表のセル・検索の欄）は Cmd+Shift+Enter を自分の操作にせずメニューに任せる（Cmd+Enter・Cmd+L・Cmd+Shift+L・画面だけのキーは却下）
related: [docs/spec/chat.md, docs/spec/app.md, src-tauri/src/menu.rs, src-tauri/src/tabs.rs, src/chat/notify.ts, src/chat/composer.ts, src/comments/field.ts, src/table/grid.ts, src/editor/search.ts, src/document/window.ts]
---

# 「エージェントに知らせる」はメニューの項目にして Cmd+Shift+Enter を付ける

## 背景
- #175 で、文を打たずに今の文書と選んでいる範囲をエージェントに知らせる操作を足す。Issue の申し送りで Cmd+Shift+Enter が第一の案とされ、アプリのメニュー・macOS の定番・CodeMirror の既定のキーと衝突しないことを確かめることになった
- フォーカスがエディタ・チャットの送る欄・コメントの欄・表・プレビューのどこにあっても同じに動き、フォーカスと選択範囲を変えない（`docs/spec/chat.md` の「エージェントに知らせる」）
- 本体はウィンドウの中のフォーカスもエディタの選択範囲も知らない。メニューの「チャット」（Ctrl+Cmd+I）・「コメントを追加」（Cmd+Shift+K）と同じく、前にある文書のウィンドウにイベントを送る形がある

## 決定
- メニューの「編集」の「コメントを追加」の次に「エージェントに知らせる」（`CmdOrCtrl+Shift+Enter`）を置く。押せるのは前にあるウィンドウが選んでいるタブのある文書のウィンドウのときだけ（「プリント…」と同じ条件）
- 選ばれたら前にある文書のウィンドウに `menu-notify-agent` を送る。画面は選んでいるタブのエディタの範囲を作り、IPC のコマンド `chat_notify` で送る
- 確かめたこと: アプリのメニューのほかの項目のショートカットと重ならない（`src-tauri/src/menu.rs` の単体テスト。「確認済みにする」の Cmd+Option+Enter とも別）。macOS のシステム全体の標準のショートカットにない。CodeMirror の既定のキーは `Mod-Enter`（空の行を入れる）だけで、Shift 付きの割り当てはない
- 入力欄は Cmd+Shift+Enter を自分の操作にしない: チャットの送る欄は送らない（これまでは Cmd+Enter と同じく送っていた）、新しいスレッドの欄は付けない、表のセルの編集は確定しない、検索・置換の欄は検索・置換しない（`isNotifyAgentKey`）。WebView がキーを先に受けても、既定の動きを止めずにメニューに渡すため
- 欄を隠しているときは欄を出さず通知にする: この操作は文を打たずに知らせるだけで、欄を出すとフォーカスと画面の広さが変わる。送ったことは通知で分かり、欄を出せば履歴に入っている

## 却下した案
- Cmd+Enter: CodeMirror の既定（空の行を入れる）と、チャットの送る欄の「送る」・新しいスレッドの欄の「付ける」に使っている
- Cmd+L（Cursor・VS Code の「選択をチャットに足す」）: それらはチャットを出して入力欄にフォーカスを移す操作で、欄を出さずフォーカスも変えないこの操作と動きが違い、覚えている人を戸惑わせる
- Cmd+Shift+L: CodeMirror の検索の既定のキー（同じ文字をすべて選ぶ）
- メニューに置かず画面だけでキーを受ける: メニューから見つけられず、フォーカスが WebView の外（ネイティブのシートなど）にあるときと押せないときの見え方を OS に任せられない

## 影響
- `CHAT-038`〜`CHAT-041`。`src-tauri/src/menu.rs`（`notify_agent_item`・`set_notify_agent_enabled`）、`src-tauri/src/tabs.rs`（押せるか）、`src/document/window.ts`（`menu-notify-agent`）
- チャットの送る欄の Cmd+Shift+Enter は送らなくなった（`CHAT-019` の Cmd+Enter は変わらない）
