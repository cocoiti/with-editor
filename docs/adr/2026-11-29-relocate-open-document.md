---
status: accepted
domain: files
summary: 「名称変更…」「移動…」は書き込みと同じロックの中でファイルを rename（別のボリュームなら一時ファイルに写して置き換えてから元を消す）し、同じ文書のままパス・監視・控えの書き先を付け替え、名称変更の枠は画面の中の枠にして名前の確かめは本体の document_rename に任せ、移動のフォルダを選ぶ画面は macOS ではボタンの文言を決めるため NSOpenPanel を本体から直接出す
related: [docs/spec/files.md, crates/with-editor-core/src/relocate.rs, crates/with-editor-core/src/save.rs, crates/with-editor-core/src/sync.rs, src-tauri/src/folder_panel.rs, src-tauri/src/files.rs, src-tauri/src/commands/document.rs, src-tauri/src/menu.rs, src-tauri/Cargo.toml, src/document/rename-dialog.ts, src/document/window.ts]
---

# 名称変更・移動は文書を開いたままファイルを動かし、同じ文書のパスを付け替える

## 背景
`docs/spec/files.md` の「名称変更と移動」は、未保存の変更をファイルに書かずに、開いている文書のファイルの名前・場所だけを変え、文書の ID・取り消しの履歴・エージェントの編集の記録・コメントを保つことを求める。アプリが動かしたことでファイルの監視が知らせる変化を、外部の変更やファイルがなくなったこと（`ファイルが見つかりません`）と取り違えてはいけない。移動先が別のボリュームのときは `rename` が `EXDEV` で失敗する。名称変更の枠はウィンドウの中のモーダル（入力欄・理由の文）で、「移動…」は決めるボタンの文言が `移動` の OS のフォルダを選ぶ画面と決まっている。tauri-plugin-dialog（rfd）にはボタンの文言を決める手段がない。

## 決定
- ファイルを動かして文書のパスを変えるのは `Saver::relocate` 1 つにし、保存・監視の読み込みと同じ書き込みのロックの中で `rename` してから文書のパスと監視の先を変える。監視の知らせで読むときには新しいパスを読むので、アプリが動かしたことを外部の変更ともなくなったこととも扱わない（帯・未保存の印・最後に書いた内容はそのまま）
- 別のボリュームなら（`ErrorKind::CrossesDevices`）、移動先のフォルダの一時ファイル（保存と同じ `temp_path`）に中身を写して元の権限を当て、ディスクに書き切ってから置き換え、元を消す。元を消せなければ移動先に付け替えたうえで知らせる
- 控えは、付け替えたあとに未保存なら「変わった」と知らせて 1 秒後に新しいパスに書かせ（そのときに元のパスの控えを消す）、未保存でなければ消させる。控えの仕組み（`recovery`）は変えない
- 名前・移動先の確かめ（使えない名前・同じ名前・同じ名前のファイル・ほかの開いている文書）と理由の文は本体（`with-editor-core` の `relocate`・`DocumentWindows::rename`・`move_to`）に置く。画面の名称変更の枠は入力をそのまま `document_rename`（呼んだウィンドウのタブの文書だけ）に渡し、返った理由の文を出すだけにする
- 「移動…」のフォルダを選ぶ画面は、macOS では本体から `NSOpenPanel` を文書のウィンドウのシートで出し（`setPrompt` で `移動`）、ほかの OS では dialog のプラグインのフォルダを選ぶ画面を出す。画面（WebView）には dialog の権限を与えない決まり（`2026-11-28-file-dialogs-from-rust`）は変えない

## 却下した案
- 新しいパスに今の内容を書いてから元を消す（「別名で保存…」と同じ形）: 未保存の変更がファイルに書かれ、SPEC の「中身は書き換えない」に反する
- 動かしたあとの監視の知らせを、時間を決めて読み飛ばす: 待ちの長さに頼り、その間のアプリの外の変更を取りこぼす
- 名称変更の枠を NSAlert に入力欄を足して本体から出す: 入力欄の下に理由の文を出したまま枠を閉じずに待つことが難しく、OS ごとに別の作りになる
- 名前の確かめを画面に置く: 同じ名前のファイル・開いている文書を知るのは本体で、Linux の CI でテストできない
- 「移動…」を dialog のプラグインの画面のまま出し、題名だけを `移動` にする: macOS ではボタンが「開く」のままになる

## 影響
- FILE-168〜FILE-184。`crates/with-editor-core/src/relocate.rs`・`save.rs`・`sync.rs`、`src-tauri/src/folder_panel.rs`（`objc2-app-kit` の `NSOpenPanel`・`NSSavePanel`・`NSPanel`、`objc2-foundation` の `NSURL` の機能を足す）、`src/document/rename-dialog.ts`
- アプリの外での名前の変更を追う（#55）ときも、文書のパスを変えるのは `Saver::relocate` と同じ付け替えに寄せる
