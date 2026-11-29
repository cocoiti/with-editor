---
status: accepted
domain: files
summary: 文字コードを指定して開き直すときは、書き込みと同じロックの中でファイルを選んだ文字コードで読み（推測・バイナリの判定なし。BOM はその文字コードの BOM があるかで決める）、今の本文からの差分を出どころ external の 1 つのトランザクションで入れ、エージェントの編集の記録と人間の取り消しの履歴は捨てずにそのまま残し、文書の文字コード・BOM・改行コードを変え、画面へは保存の状態（SaveStatus）の encoding・bom で知らせる
related: [docs/spec/files.md, docs/spec/agent-edits.md, docs/spec/editor.md, crates/with-editor-core/src/save.rs, crates/with-editor-core/src/reopen.rs, crates/with-editor-core/src/text.rs, crates/with-editor-core/src/document.rs, src-tauri/src/reopen.rs, src-tauri/src/menu.rs, src-tauri/src/alert.rs]
---

# 開き直しは今の本文からの差分を外部の変更と同じ出どころで入れ、記録と履歴は残す

## 背景
- 推測は短い中身で外れる（Shift_JIS の `日本語\n` は windows-1250）。開き直す操作を持つこと・控えの encoding での復元・UTF-16 の文書でバイナリの判定をしないことは 2026-11-29-detect-encoding-and-reopen-by-choice（2026-11-29-detect-encoding-on-open を置き換え）で決めた。ここでは開き直すときに文書へどう入れるかを決める
- 開き直すと本文がほぼ丸ごと替わる。その文書には、エージェントの編集の記録・強調、コメントの範囲、画面の Yjs の取り消しの履歴（人間の編集だけを戻す）、MCP の版の記録がある
- 開き直している間も MCP の編集と外部の変更は入り続ける。保存・外部の変更の取り込みは書き込みのロックの中で 1 つずつにしている

## 決定
- 読むのは `Saver::reopen`。書き込みのロックの中でファイルを読み、`text::decode_with` で選んだ文字コードとして読む（推測もバイナリの判定もしない。先頭がその文字コードの BOM なら除いて BOM 付き、なければ BOM なし）。正しくない並びが 1 つでもあれば何も変えない
- 文書のロックの中で、今の本文から読んだ内容への文字の差分を `reload_external`（出どころ `external`。「ディスクの内容にする」と同じ）で 1 つのトランザクションとして入れ、それを最後に書いた内容にし、文書の文字コード・BOM・改行コードを変え、帯を消す
- 入れた差分はエージェントの編集の記録（アプリの外の編集を含む）に入れない。人が自分で選んだ操作で、エージェントがした変更ではないため。それまでの記録・人間の取り消しの履歴は捨てない（強調・コメントの範囲は差分に合わせて動く）
- 未保存なら確かめる（`src-tauri/src/reopen.rs`）。確かめの前に保存と同じく画面に送り切らせ、未保存かは本体の保存の状態で決める
- 画面への文書の文字コードは、保存の状態（`SaveStatus`。イベント `document-save-status` と `document_sync_connect` の戻り値）の `encoding`（名前）・`bom` で送る。メニューの ✓ と押せるかも、この状態とタブの状態から決め直す
- 控えから復元するときは、控えの `encoding` で読めればそれにし、読めなければ推測する（指定して開き直した文書を推測し直して文字化けさせない）。UTF-16 の文書では外部の変更・復元でバイナリの判定をしない

## 却下した案
- 文書を作り直す（新しい `Doc` にする・登録簿から閉じて開き直す）: 文書の ID・タブ・カーソルとスクロール・コメントが変わるか作り直しになり、画面とエージェントのつながりが切れる
- 開き直したときに記録・取り消しの履歴を捨てる: 捨てても本文は戻らず、開き直す前の編集の経緯が見えなくなるだけ。差分で入れれば、変わらない部分の範囲は保たれる
- 開き直した差分をアプリの外の編集として記録する: 一覧に人が選んだ操作が「アプリの外」として並び、戻すボタンで文字化けした内容に戻せてしまう
- 文字コードを別のイベントで画面に送る: 保存の状態はすでに文書ごとに届き、つなぎ直したときも取り直せる。別にすると、つなぎ直しとの順序を合わせる手間が増える

## 影響
- SPEC: `docs/spec/files.md` の「開き直す」・FILE-143〜FILE-153、`docs/spec/agent-edits.md` の「記録の寿命」、`docs/spec/editor.md` の「人間の取り消し」
- パス: `crates/with-editor-core/src/save.rs`（`Saver::reopen`・`SaveStatus` の `encoding`・`bom`）、`crates/with-editor-core/src/text.rs`（`decode_with`）、`crates/with-editor-core/src/document.rs`（`decode_backup`）、`src-tauri/src/reopen.rs`
- 開き直す操作を持つ・控えの `encoding` で復元する・UTF-16 の文書でバイナリの判定をしない決定は 2026-11-29-detect-encoding-and-reopen-by-choice（2026-11-29-detect-encoding-on-open を置き換える）
