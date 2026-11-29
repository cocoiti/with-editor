---
status: accepted
domain: editor
summary: エディタの文字の種類・大きさ・行の折り返しはアプリで 1 つの値として settings.json の editorFontFamily・editorFontSize・lineWrapping に持ち、本体（McpServerController）が読み書きして editor-settings-changed ですべてのウィンドウに送り、画面は CodeMirror の Compartment で当て直す。拡大と縮小は WebView のズームではなく editorFontSize を変える（ウィンドウ・タブごとの値、session.json・localStorage に持つ案は却下）
related: [docs/spec/editor.md, docs/spec/app.md, crates/with-editor-core/src/settings.rs, crates/with-editor-core/src/server.rs, src-tauri/src/commands/app.rs, src-tauri/src/menu.rs, src/editor/display.ts, src/editor/editor.ts, src/document/tab.ts]
---

# エディタの表示の設定は settings.json に持ち、本体が配る

## 背景
#62 でエディタのフォントと大きさの設定、Cmd+／Cmd-／Cmd+0 の拡大縮小、行の折り返しの切り替えを足した。SPEC は、値をアプリで 1 つにしてすべての文書のウィンドウ・タブに開き直さずに当て、文書のウィンドウがないとき（開始ウィンドウ・設定のウィンドウだけのとき）もメニューから変えられ、メニューの「拡大」「縮小」を端の値で押せなくし、「行を折り返す」にチェックを付けると決めた。プレビュー・表・印刷・タブの列などには効かない。

制約は次のとおり。メニューの押せるか・チェックは本体（Rust）が持つので、本体が今の値を知っていなければならない。WebView の保存場所（localStorage）は本体から読めない。session.json（ウィンドウの記録）は「ウィンドウを残す設定」が切ってあると次の起動で使わない。設定ファイル全体の扱いの ADR は #69 で書く予定で、まだない。

## 決定
- `settings.json` に `editorFontFamily`（7 つの名前のどれか）・`editorFontSize`（9〜36 の整数）・`lineWrapping`（真偽値）を足す。ポート・トークンと同じく、ない・正しくない項目だけを既定値にして書き直し、知らない項目は残す（`with_editor_core::settings`）
- 値は `McpServerController` が設定ファイルと一緒に持ち、変えるたびに保存して `watch` で知らせる。Tauri はそれを `editor-settings-changed` ですべてのウィンドウに送り、メニューの「拡大」「縮小」の押せるかと「行を折り返す」のチェックを合わせる。保存できなくてもメモリの値は変え、接続情報の「設定を保存できません」を出す
- 画面は、エディタごとに文字のテーマと折り返しを CodeMirror の `Compartment` に入れて `reconfigure` で当て直す（CSS の変数を書き換えるだけでは CodeMirror が行の高さを測り直さない）。選んでいないタブにも当てる
- 拡大・縮小は `editorFontSize` を 1 ずつ変えることで行い、WebView のズームは使わない
- メニューのキーは 1 つしか付けられないので「拡大」は Cmd+= にし、Cmd++（`+` の文字になるキー）は画面が keydown で受けて同じコマンドを呼ぶ
- この決定は settings.json に項目を足すことだけを決める。設定ファイルの全体の扱い（版・移し替え・ほかの項目の置き場）は #69 の ADR に任せる

## 却下した案
- WebView のズーム（`WebviewWindow::set_zoom`・CSS の `zoom`）: タブの列・下端の欄・プレビュー・表まで大きくなり、SPEC の「本文の文字だけを変える」に合わない。ウィンドウごとの値になり、開いていないウィンドウにも当てられない
- ウィンドウ・タブごとの大きさ（VS Code の `window.zoomLevel`・ブラウザのサイトごとのズーム）: SPEC がアプリで 1 つと決めた。タブを切り替えるたびに大きさが変わり、メニューの押せるかも前のウィンドウで変わってしまう
- `session.json` に持つ: ウィンドウの記録で、ウィンドウを残さない設定のときは次の起動で読まないので、設定が消えたように見える
- 画面の `localStorage` に持つ: 本体が読めず、メニューの押せるか・チェックを合わせられない。文書のウィンドウがないときの「拡大」も効かせられない
- 別のファイル（`editor-settings.json`）にする: 書き方（一時ファイルから置き換え・0600・壊れたときの移し替え）を二重に持つことになる。分けるかは #69 で決め直せる

## 影響
- `EDIT-040`〜`EDIT-047`・`APP-109`〜`APP-115`、`APP-010`（書き直した設定ファイルに 3 つの項目が足される）
- `crates/with-editor-core/src/settings.rs`・`server.rs`、`src-tauri/src/commands/app.rs`・`menu.rs`、`src/editor/display.ts`・`editor.ts`、`src/document/tab.ts`・`window.ts`、`src/app/settings-view.ts`
- 古い版の with-editor で書いた settings.json は、初めて起動したときに 3 つの項目が既定値で足されて書き直される
