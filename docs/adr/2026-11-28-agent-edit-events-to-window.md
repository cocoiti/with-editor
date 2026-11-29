---
status: superseded
superseded_by: 2026-11-29-tabs-address-documents-by-id
domain: agent-edits
summary: エージェントの編集の記録とセッションの変化は、同期の Channel とは別の Tauri のイベントで文書のウィンドウに送り、範囲は Yjs の RelativePosition の符号化（base64）で渡して画面が絶対位置に直し、エージェントの色は画面（ウィンドウ）で割り当てる
related: [docs/spec/agent-edits.md, crates/with-editor-core/src/agent_edits.rs, crates/with-editor-core/src/document.rs, src-tauri/src/commands/agent_edits.rs, src/agent-edits/store.ts, src/agent-edits/agent-edits.ts]
---

# エージェントの編集の記録は別のイベントで送り、範囲は相対位置で渡し、色は画面で割り当てる

## 背景
- 記録は本体の `DocumentState` に持つ（[ADR](2026-11-28-agent-edit-record-sticky-range.md)）。強調・カーソル・一覧は画面に出すので、記録とセッションの始まり・終わりを画面に伝える必要があった
- 範囲は後から周りに変更が入っても同じ文字の間を指す。本体と画面の内容は同期の途中でずれることがある
- 色は文書（ウィンドウ）ごとに、その文書を開いている間に始まった順に割り当て、使い直さない（SPEC の「エージェントの色」）

## 決定
- 文書のウィンドウは開いたときにコマンド `agent_edits_connect` を呼び、今の接続中のセッション（始まった順）とその文書の今までの記録を受け取る。記録の取り出しと購読は文書のロックの中で同時にし、間の記録を取りこぼさない
- その後の記録はそのウィンドウにイベント `agent-edit-added`、セッションの変化はすべてのウィンドウに `agent-session-started`・`agent-session-ended` で送る。同期の Channel（[ADR](2026-11-28-window-sync-over-ipc.md)）には混ぜない
- 範囲の始まり・終わりは yrs の `StickyIndex` を `encode_v1`（Yjs の `RelativePosition` と同じ形）で符号化して base64 にする。時刻は RFC 3339（UTC）で送り、画面がローカルの時刻に直す
- 画面は相対位置を描くたびに自分の `Y.Doc` で絶対位置に直す。その編集の更新がまだ届いていなければ出さず、届いたら出す（イベントと同期の届く順に依らない）
- 色は画面の文書のウィンドウごとに割り当てる。つないだときのセッションを始まった時刻の順に先に割り当て、つなぐ前に届いたイベントはその後に入れる

## 却下した案
- 記録を同期の Channel に混ぜる: Channel は y-sync のバイト列だけを運ぶ形にしており、別の種別を足すと同期の読み手を両側で変える必要がある
- 範囲を絶対位置（数値）で送る: 本体で記録を足した時点と画面で受け取った時点の内容がずれると位置が狂い、届いた後も画面で人間の入力に合わせてずらす処理が要る
- 色を本体で割り当てて送る: 色はウィンドウごとで、開いた時点からの順に依る。本体にウィンドウごとの割り当ての表を持つと、閉じる・開き直すときの片付けが要る。画面で持てばウィンドウを閉じると一緒に消える

## 影響
- `AGENT-001`〜`AGENT-004`・`AGENT-012`・`AGENT-014`〜`AGENT-019`・`MCP-016` の画面での見え方
- 画面の受け入れテスト（`e2e/`）は、模した本体から同期の更新と `agent-edit-added` などのイベントを送って確かめる
