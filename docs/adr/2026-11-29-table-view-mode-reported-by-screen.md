---
status: accepted
domain: table
summary: 表の文書の「表で表示」「テキストで表示」の出し方は画面がタブごとに持ち、選んでいるタブの出し方をコマンド document_view_mode で本体に知らせ、本体はそれで前にある文書のウィンドウのメニューのチェックと押せるかを決める（出し方を本体のタブの状態に持つことは却下）
related: [docs/spec/table.md, docs/spec/app.md, src/document/tab.ts, src/document/window.ts, src/document/backend.ts, src-tauri/src/menu.rs, src-tauri/src/tabs.rs, src-tauri/src/commands/tabs.rs]
---

# 表で表示かテキストで表示かは画面が持ち、メニューのチェックのために本体へ知らせる

## 背景
表の文書（CSV・TSV）はタブごとに「表で表示」と「テキストで表示」を切り替え、タブを閉じたら忘れる（`docs/spec/table.md`）。メニューの「表示」の 2 つの項目には、前にある文書のウィンドウの選んでいるタブの今の出し方にチェックを付け、表の文書でなければ押せなくする。メニューは本体（Tauri）が持ち、タブの並びと選んでいるタブも本体が持つ（`docs/adr/2026-11-29-tabs-address-documents-by-id.md`）。一方で、出し方を変える操作の多くは画面の中で起きる（帯のボタン「テキストで表示」、「別の場所に保存」で拡張子が変わったとき、タブを開いたときの既定）。

## 決定
- 出し方は画面のタブの文書（`src/document/tab.ts`）が持つ。タブを閉じたら、タブの文書と一緒に捨てる
- 画面は、選んでいるタブを出したときと、選んでいるタブの出し方が変わったときに、コマンド `document_view_mode`（引数 `mode`: `"table"`・`"text"`、表の文書でなければ `null`）で本体に知らせる
- 本体はウィンドウごとに最後に知らされた出し方を持ち（`src-tauri/src/tabs.rs` の `ViewModes`）、前にある文書のウィンドウが変わったとき・知らされたときに、メニューの 2 つのチェックの項目の押せるかとチェックを合わせる。ウィンドウを閉じたら忘れる
- メニューの項目が選ばれたら、本体はチェックを今の出し方に戻してから、前にある文書のウィンドウにイベント `menu-view-table`・`menu-view-text` を送る（macOS はチェックの項目を押すとチェックを変えるため）。画面は選んでいるタブに効かせ、変わらなくても知らせ直す

## 却下した案
- 出し方を本体のタブの状態（`with_editor_core::tabs`）に持ち、画面に送る: 帯のボタン・既定の出し方・拡張子の変化のたびに画面と本体を往復し、画面の切り替え（選んでいたセル・カーソルの引き継ぎ）と本体の状態の順序をそろえる手間が増える。MCP のツールは出し方を見ないので、本体が持つ理由がない
- メニューをいつも押せるようにし、チェックを付けない: SPEC の「今の出し方にチェックを付ける」「表の文書でないときは押せない」を満たせない

## 影響
- SPEC: `docs/spec/table.md` の「表の表示とテキストの表示の切り替え」、TABLE-020・TABLE-027・TABLE-028
- パス: `src/document/tab.ts`・`src/document/window.ts`・`src/document/backend.ts`・`src-tauri/src/menu.rs`・`src-tauri/src/tabs.rs`・`src-tauri/src/commands/tabs.rs`
