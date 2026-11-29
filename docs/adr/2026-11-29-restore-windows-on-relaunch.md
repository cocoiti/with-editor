---
status: accepted
domain: app
summary: 終了のときの文書のウィンドウ（フォルダのウィンドウを含む）とタブは、macOS の NSQuitAlwaysKeepsWindows（ウィンドウを残す設定）と Option+Cmd+Q に従って次の起動で開き直し、そのために自前の session.json にパス・位置・表示の状態だけを書き（内容・取り消しの履歴・編集の記録・コメントは書かない）、文書はファイルの今の内容で開き直す
related: [docs/spec/app.md, docs/spec/files.md, docs/spec/folders.md, docs/spec/preview.md, docs/spec/table.md, crates/with-editor-core/src/relaunch.rs, src-tauri/src/relaunch.rs, src-tauri/src/commands/relaunch.rs, src-tauri/src/menu.rs, src-tauri/src/lib.rs, src/document/window.ts, src/document/tab.ts, src/folders/sidebar.ts]
---

# macOS のウィンドウを残す設定に従い、自前の session.json にパスと位置だけを残して開き直す

## 背景
- 今までは前回のファイル・フォルダを起動のときに開き直さなかった（APP-009）。定番の Mac のアプリ（TextEdit・プレビュー・Xcode）は、システム設定の「アプリケーションを終了するときにウィンドウを閉じる」（`NSQuitAlwaysKeepsWindows`）を切ると、終了のときのウィンドウを次の起動で開き直す。Option+Cmd+Q でその 1 回だけ逆にできる
- 文書の内容の正本はファイル（[明示的な保存](2026-11-29-explicit-save-only.md)）。未保存の本文は、正しく終わらなかったときの[控え](2026-11-29-recovery-prompt-before-reopening-windows.md)だけが持つ
- Tauri（tao）のウィンドウは AppKit の状態の復元（`NSWindowRestoration`）に対応していない

## 決定
- 開き直すかは `NSQuitAlwaysKeepsWindows` で決める。値がなければ「閉じる」（macOS の既定）。アプリのメニューの「with-editor を終了」に Option で出る代わりの項目（`NSMenuItem` の `alternate`。名前は設定で「終了してウィンドウを保持」「終了してすべてのウィンドウを閉じる」）を置き、その 1 回だけ逆にする
- 記録はアプリのデータのフォルダの `session.json`（0600・一時ファイルから置き換え・`version: 1`）に、前面から順のウィンドウの位置と大きさ・タブのパスと文字コード・カーソルと見えている一番上の行・タブの出し方（エディタ／プレビュー／表・テキスト）・右の欄・フォルダとサイドバーの幅と開いた行だけを書く。起動している間は変わってから 1 秒後に書き（`keepWindows: false`）、正しい終了で開き直すときは `keepWindows: true` で書き直し、開き直さないときは消す。起動のときに `keepWindows: false` の記録が残っていれば、正しく終わらなかったとしてその時点の設定で決める
- 開き直す文書はファイルの今の内容を読み、未保存でない状態から始める。文書の ID は新しく振る。開けないタブはダイアログを出さずに飛ばす（TextEdit と同じ）
- タブの出し方は VS Code・TextEdit にならい、見た目の大きな状態（プレビュー・表とテキスト・右の欄・サイドバー）とカーソル・スクロールは戻し、細かい状態（検索・選択範囲・表のセル・列の幅・欄の比と幅）は戻さない

## 却下した案
- `NSWindowRestoration`（AppKit の状態の復元）: tao のウィンドウにクラスと `restoreWindowWithIdentifier:` を足す必要があり、WebView の中の状態（タブ・カーソル）は結局自前で書く。復元のタイミングを MCP サーバの起動・控えの復元の後先と合わせられない
- 設定に依らずいつも開き直す: macOS の設定と Option+Cmd+Q の慣習に反し、ウィンドウを閉じたい人が毎回閉じ直すことになる
- 開き直さない（今までのまま）: 定番の Mac のアプリと違い、仕事の続きを毎回開き直す手間が残る
- 未保存の本文・CRDT の状態・編集の記録・コメントも記録に入れる: [控え](2026-11-29-recovery-prompt-before-reopening-windows.md)が却下した「正しい終了でも持ち越す」と同じく、「保存しない」と決めた変更が戻り、ファイルとの二重管理になる（[ローカルのファイルが正本](2026-11-28-local-file-canonical.md)・[明示的な保存](2026-11-29-explicit-save-only.md)の決定と食い違う）

## 影響
- `APP-009`・`APP-072`〜`APP-083`・`FILE-185`・`FOLDER-029`。`crates/with-editor-core/src/relaunch.rs`（形・開き直すか・書く時点）、`src-tauri/src/relaunch.rs`（設定の読み取り・ウィンドウの作り直し）、`src-tauri/src/menu.rs`（代わりの項目は muda に API がないので `NSMenuItem` を名前で探して `setAlternate:` を呼ぶ）
- 記録の位置と大きさは、チャットのウィンドウと同じく外側の左上の位置と中身の大きさ（論理ピクセル）
- [ローカルのファイルが正本](2026-11-28-local-file-canonical.md)の「CRDT の状態とエージェントの編集の記録は閉じたら残さない」と、それを引き継いだ[明示的な保存](2026-11-29-explicit-save-only.md)は文書の内容についての決定で、パス・位置・表示の状態だけを残すこの ADR とは食い違わない。どちらも置き換えない（APP-009 に当たる ADR はなかった）
- 形を変えるときは `version` を上げる。今の起動は `version` が 1 でない記録を消して開き直さない
