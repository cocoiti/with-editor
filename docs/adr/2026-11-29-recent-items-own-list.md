---
status: accepted
domain: files
summary: 最近使った項目は macOS の NSDocumentController（システムの最近使った項目・Dock のメニュー）に登録せず、アプリが自前で新しい順に最大 10 件のパス（シンボリックリンクを解いた先）を持ち、設定ファイルと同じフォルダの専用の recent.json（version 1・権限 0600・一時ファイルから置き換え）に一覧が変わるたびにすぐ書き、読めない記録は空の一覧として扱い、書けなくてもメモリの一覧で続ける
related: [docs/spec/files.md, docs/spec/app.md, docs/spec/folders.md, crates/with-editor-core/src/recent.rs, src-tauri/src/recent.rs, src-tauri/src/menu.rs, src-tauri/src/lib.rs]
---

# 最近使った項目は自前の recent.json で持ち、NSDocumentController には登録しない

## 背景
メニューの「ファイル」に「最近使った項目を開く」を足す（Issue #52）。macOS の HIG と TextEdit は、`NSDocumentController` の最近使った項目（アップルメニュー・Dock のアイコンのメニューにも出る）を使う。一方 with-editor は Tauri（muda のメニュー）で作り、文書は `NSDocument` ではなく本体（Rust）の登録簿が持つ。アプリのデータのフォルダには、すでに設定ファイル（ポート・トークン）と `session.json`（ウィンドウの復元。`2026-11-29-restore-windows-on-relaunch`）がある。CI は Linux で Tauri のクレートをビルドしないため、一覧の規則は `with-editor-core` でテストできる形にしたい。

## 決定
- 一覧はアプリが自前で持ち（`with_editor_core::recent::RecentItems`）、`NSDocumentController` にも OS のほかの最近使った項目の仕組みにも登録しない。サブメニューは muda の項目で組み立て、一覧が変わるたびに中身を出し直す
- 一覧はパス（シンボリックリンクを解いた先）だけを新しい順に最大 10 件持つ。フォルダは入れない
- 記録は設定ファイルと同じフォルダの専用のファイル `recent.json`（`{"version": 1, "paths": [...]}`）にし、一覧が変わるたびにすぐ、同じフォルダの一時ファイル（権限 0600）に書いてから置き換える
- 読めない・版が違う・形が違う記録は空の一覧として扱って記録（ログ）に残すだけにし、次に書くときに正しい形で書き直す。書けないときも画面には出さず、起動している間はメモリの一覧からメニューを出す
- 足すのは人間がメニュー・開始ウィンドウ・サイドバー・プレビューのリンクで開いたとき、作ったとき、別名で保存・複製・名称変更・移動でパスが変わったとき。Tauri の側の呼び出し口（`src-tauri/src/recent.rs` の `record`）で足し、前回のウィンドウの開き直し・控えからの復元・エージェントの操作では足さない

## 却下した案
- `NSDocumentController` の `noteNewRecentDocumentURL:` に登録する（TextEdit と同じ）: Dock のメニューやアップルメニューに出るのは利点だが、選ばれたファイルは OS からアプリに開く依頼（Tauri では `RunEvent::Opened`）として届くため、そのためのファイルの種類の宣言（`CFBundleDocumentTypes`）と受け口を新しく持つことになる。システムの一覧は OS が件数・並び・消去を決めるため、SPEC の 10 件・同じ名前の区別・開けない項目を消すことを決められず、`with-editor-core` でテストもできない。ほかの OS にも移せない
- `session.json` にまとめる: `session.json` は正しい終了で開き直さないと決めたときと読めないときに消す記録で、終了のときに書く。最近使った項目は終了のしかたにかかわらず残し、開くたびにすぐ書くので、寿命と書く時点が合わない
- 設定ファイル（ポート・トークン）にまとめる: 設定ファイルは MCP の接続情報の正本で、開くたびに書き換えると、壊れたときや書き込みが重なったときにトークンを失うおそれがある。読めないときの扱い（最近使った項目は空にして続ける）も違う

## 影響
- `FILE-196`〜`FILE-206`。`crates/with-editor-core/src/recent.rs`（一覧・記録・項目の文言）、`src-tauri/src/recent.rs`（サブメニュー・選んだときに開く・足す時点）、`src-tauri/src/menu.rs`、`src-tauri/src/lib.rs`
- Dock のアイコンのメニューとアップルメニューの「最近使った項目」には with-editor のファイルが出ない。出すことにするなら、この ADR を置き換え、OS から開く依頼を受ける経路を足す
- 開く・作る・パスを変える新しい入口を足すときは、`crate::recent::record` を呼ぶかを決める
