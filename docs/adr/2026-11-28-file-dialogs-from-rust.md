---
status: accepted
domain: files
summary: ファイルを選ぶ画面・保存先を決める画面・警告のダイアログは tauri-plugin-dialog を本体（Rust）から呼んで出し、画面（WebView）には dialog のプラグインの権限を与えない
related: [docs/spec/files.md, src-tauri/src/files.rs, src-tauri/src/commands/files.rs, src-tauri/Cargo.toml, src-tauri/capabilities/default.json, crates/with-editor-core/src/files.rs]
---

# OS のファイルの画面とダイアログは本体から dialog のプラグインで出す

## 背景
`docs/spec/files.md` の「開く」「新しく作る」には、OS のファイルを選ぶ画面・保存先を決める画面（置き換えの確かめを含む）と、開けない・作れないことを知らせる警告のダイアログが要る。メニューの「開く…」「新規作成」は本体（Rust）で受け取り、開始ウィンドウのボタンは画面（WebView）で受け取る。どちらも同じ動きにする。画面から任意のパスを開いたりファイルを作ったりできると、WebView に読み込んだ内容から本体のファイル操作に届く道が増える。

## 決定
- 依存に `tauri-plugin-dialog`（2.x。中は rfd）を足し、`.plugin(tauri_plugin_dialog::init())` で登録する
- 画面・ダイアログは本体の `src-tauri/src/files.rs` から `DialogExt` で出す。開始ウィンドウのボタンは、引数のないコマンド `open_file_dialog`・`new_file_dialog` を呼ぶだけで、パスを渡さない
- `src-tauri/capabilities/default.json` には `dialog:*` の権限を足さない（画面から dialog のプラグインのコマンドは呼べない）
- 選んだあとの名前の決め方（`.md` を足す・拡張子を確かめる）、空のファイルを作ること、ダイアログの題名と本文は `with-editor-core` の `files` に置き、Linux の CI でもテストする

## 却下した案
- 画面から `@tauri-apps/plugin-dialog` の JS の API を呼び、選んだパスを `open_document_window` に渡す: WebView に dialog の権限と、任意のパスを渡して開くコマンドの両方を与えることになり、メニュー（本体）からの道と処理が 2 つに分かれる
- rfd を直接使う: Tauri の main thread での呼び出しと親ウィンドウの扱いを自前で書くことになる。dialog のプラグインがすでにそれを包んでいる
- 警告を画面（HTML）のダイアログで出す: 開始ウィンドウを閉じたあとやメニューから開いたときに出す先のウィンドウがない。SPEC は OS の警告のダイアログを求める

## 影響
- FILE-003・FILE-015〜FILE-029: 画面とダイアログは手で確かめる（`docs/manual-tests/files.md`）。本体の側は `crates/with-editor-core/tests/acceptance/files.rs`
- 依存に `tauri-plugin-dialog` と、それが引く `tauri-plugin-fs` が入る（Tauri のクレートだけ。CI ではビルドしない）
- 開始ウィンドウのボタンは画面を出させるだけで、結果を画面に返さない。将来、画面が結果を知る必要が出たらイベントで送る
