---
status: accepted
domain: app
summary: トークンを作り直す前の確かめは、本体が設定のウィンドウに NSAlert のシートで出し、コマンド regenerate_token の中で答えを待って、「キャンセル」なら作り直さずに null を返す（画面の HTML のダイアログや、確かめと作り直しの 2 つのコマンドにはしない）
related: [docs/spec/app.md, src-tauri/src/commands/app.rs, src-tauri/src/alert.rs, crates/with-editor-core/src/settings.rs, src/app/backend.ts, src/app/settings-view.ts]
---

# トークンの作り直しの確かめは、本体のシートで regenerate_token の中で行う

## 背景
- Issue #64 で、設定のウィンドウの「トークンを作り直す」を押したら、設定のウィンドウのシートで確かめてから作り直すことにした（APP-120・APP-121）。作り直すと MCP のセッション・`/events`・フックのスクリプトの接続が切れ、元に戻せない
- 題名・本文・ボタンの並び（右に既定の「キャンセル」、Return・Esc はキャンセル）は、最後に保存した版に戻す・文字コードを指定して開き直すときの確かめと同じ形（`src-tauri/src/alert.rs` の `confirm_reopen`。NSAlert をウィンドウのシートで出す）
- 設定のウィンドウの画面は、e2e では IPC を模して動かす

## 決定
- 確かめは本体が出す。コマンド `regenerate_token` は、呼んだウィンドウ（設定のウィンドウ）のシートで `confirm_reopen` を出して答えを待ち、「作り直す」なら作り直して新しい接続情報を、「キャンセル」なら何もせず `null` を返す
- 文言は `with_editor_core::settings::regenerate_confirmation`（開き直すときの確かめと同じ型 `ReopenConfirmation`）に置く
- 画面は `null` を受けたら何も変えない。e2e の模した本体は、シートで選ぶボタンを決めて `null` か新しい接続情報を返す

## 却下した案
- 画面（WebView）の HTML の `<dialog>` で確かめる: macOS のシート（ウィンドウに付き、取り返せない操作を既定にしない並びとキー）をほかの確かめと揃えられない。e2e では見た目まで確かめられるが、ほかの確かめと形が分かれる
- 確かめのコマンドと作り直しのコマンドを分ける: 画面を経ずに作り直しのコマンドだけを呼べば確かめを飛ばせ、確かめと作り直しの間に別の操作が挟まる。1 つのコマンドにすれば確かめを通らない作り直しが画面からはできない
- `window.confirm`: 題名とボタンの名前を決められない

## 影響
- APP-007・APP-013・APP-120・APP-121。シートそのものは `docs/manual-tests/app.md` で確かめる
- `regenerate_token` の戻り値は `ConnectionInfo | null` になる（`src/app/backend.ts`）
