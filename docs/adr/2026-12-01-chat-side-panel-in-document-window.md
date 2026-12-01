---
status: accepted
domain: cross
summary: チャットは別ウィンドウをやめ、文書のウィンドウの右端に開閉できるチャットの欄（右の欄とは別、Ctrl+Cmd+I）として持ち、出す・隠すと幅はウィンドウの記録の chatPanel と設定ファイルの chatPanelOpen・chatPanelWidth に覚える（メッセージ・手がかり・履歴をメモリだけに持つ決定は引き継ぐ）
related: [docs/spec/chat.md, docs/spec/app.md, docs/spec/editor.md, docs/spec/files.md, docs/spec/folders.md, crates/with-editor-core/src/chat.rs, crates/with-editor-core/src/settings.rs, crates/with-editor-core/src/relaunch.rs, src-tauri/src/commands/chat.rs, src-tauri/src/menu.rs, src-tauri/src/windows.rs, src/chat/panel.ts, src/document/window.ts, src/document/layout.ts]
---

# チャットを文書のウィンドウの右端のチャットの欄にする

## 背景
- [2026-11-29-in-app-chat-to-agents](2026-11-29-in-app-chat-to-agents.md) でアプリの中にチャットを持つと決め、#72 で 1 つだけ開く別のウィンドウ（400×600）にした
- 使ってみると、文書を見ながら頼むのに 2 つのウィンドウを並べ直す手間がかかり、前面のウィンドウが入れ替わるたびにメニュー（取り消す・Cmd+W・開く先）の効く先が分かりにくい。Issue #174 で、VS Code・Cursor・Zed と同じく文書の横に開閉できる欄にすると決めた
- 前の ADR の「画面の置き場所」の部分だけを変える。決定の一部を変えるので置き換える

## 決定
- 引き継ぐ: アプリの中にエージェントへのチャットを持つ。送るのはメッセージの文だけで、本体が送った時刻・開いている文書の一覧・人が選んでいる文書の ID を手がかりに付ける。エージェントは `read_chat_messages`・イベントの流れで受け取り、`post_chat_message` で返事を書く。受け取りは 1 回だけ。履歴はアプリのメモリだけに最新の 1000 件を持つ。エージェントが触れるのは開いている文書だけ
- チャットの別ウィンドウ（ラベル `chat`）はなくす。文書のウィンドウ（フォルダのウィンドウを含む）の右端に、上端から下端の欄の上までを占めるチャットの欄を置く。右の欄（エージェントの編集・コメント）とは別の欄で、両方を同時に出せる
- 履歴は本体に 1 つだけ持ち、どのウィンドウの欄にも同じものを出す。送る欄の打ちかけの文字・スクロールの位置はウィンドウごとに画面が持ち、本体にもディスクにも書かない（本体の `chat_draft`・`chat_set_draft` はなくす）
- 出す・隠すはメニューの「表示」の「チャット」（Ctrl+Cmd+I）。前にある文書のウィンドウに `menu-chat` を送り、文書のウィンドウが前にないときは押せない
- 出す・隠すと幅（280〜640px、既定 360px）は、ウィンドウごとにウィンドウの記録（`session.json`）の `chatPanel`（`{"open", "width"}`。ない・形が違うときは記録を捨てずに設定の値を使う）に、新しいウィンドウのためにアプリに 1 つ設定ファイルの `chatPanelOpen`・`chatPanelWidth` に覚える（設定のウィンドウには出さない）
- Ctrl+Cmd+I は前の別ウィンドウのときと同じ。アプリのメニューのほかの項目のショートカットと重ならない（`src-tauri/src/menu.rs` の単体テスト）。macOS のシステム全体の標準（Ctrl+Cmd+Q の画面のロック・Ctrl+Cmd+F のフルスクリーン・Ctrl+Cmd+Space の絵文字・Ctrl+Cmd+D の辞書）とも、エディタ（CodeMirror の既定のキーは `Mod-i`＝Cmd+I と `Alt-i`）とも重ならないことを確かめた

## 却下した案
- 右の欄の 3 つ目の切り替え（「エージェントの編集」「コメント」「チャット」）: エージェントの編集の一覧やコメントを見ながら頼めない。右の欄の幅（320px）は固定で、長い返事を読むには狭い
- 別ウィンドウを残し、欄と選べるようにする: 取り消す・Cmd+W・開く先の効く先がウィンドウの組み合わせで変わり、SPEC とテストが 2 通りになる。人間の決定は欄に寄せること
- 開始ウィンドウにも欄を置く: 開始ウィンドウは接続情報とファイルを開くための小さいウィンドウで、文書がない間はメッセージの手がかり（開いている文書）もない。文書のウィンドウを開けば使える
- 打ちかけの文字を本体に持ち続ける（ウィンドウをまたいで共有）: ウィンドウごとに欄があるので、別のウィンドウで打った文字が出ると紛らわしい。閉じたら捨てる方が macOS の入力欄の慣習に合う

## 影響
- `CHAT-018`〜`CHAT-037`、`APP-084`・`APP-088`・`APP-097`・`APP-145`〜`APP-148`、`FOLDER-027`。チャットのウィンドウの条件（`CHAT-017`・`CHAT-022`・`CHAT-028`・`CHAT-030`・`APP-065`・`APP-069`）はなくなった
- `src/chat/panel.ts`（欄）、`src/document/window.ts`・`src/document/layout.ts`（置き場所・F6・取り消す）、`src-tauri/src/menu.rs`（`menu-chat`・押せるか）、`crates/with-editor-core/src/settings.rs`・`relaunch.rs`（覚える状態）
- 取り消す・やり直すの届け先は [2026-12-01-menu-undo-to-document-window-focus](2026-12-01-menu-undo-to-document-window-focus.md)
