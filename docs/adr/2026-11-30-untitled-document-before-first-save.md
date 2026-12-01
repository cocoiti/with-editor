---
status: superseded
superseded_by: 2026-12-02-agent-creates-untitled-document
domain: files
summary: 「新規作成」はファイルを作らずパスのない名称未設定の文書（UTF-8・LF・Markdown として扱う）を開き、人間の最初の保存（別名で保存と同じ保存先の画面）で初めてファイルを書いて同じ文書のままパスを持たせ、それまでは控えにも session.json にも入れない
related: [docs/spec/files.md, docs/spec/app.md, docs/spec/mcp.md, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/sync.rs, crates/with-editor-core/src/save.rs, crates/with-editor-core/src/closing.rs, crates/with-editor-core/src/relaunch.rs, crates/with-editor-core/src/recovery.rs, crates/with-editor-core/src/mcp.rs, src-tauri/src/files.rs, src-tauri/src/closing.rs, docs/adr/2026-11-28-file-dialogs-from-rust.md, docs/adr/2026-11-30-follow-renamed-file-by-bookmark.md]
---

# 名称未設定の文書は最初の保存までファイルを持たない

## 背景
- これまでの「新規作成」（Cmd+N）は先に保存先の画面を出し、決めたパスに空のファイルを作ってから開いていた。書き始める前に場所と名前を決めさせ、途中でやめると空のファイルが残る。macOS の HIG・TextEdit・VS Code はすぐに名称未設定の文書を開き、最初の保存で場所と名前を決める（Issue #57）
- 文書はファイルを正本にし（[明示的な保存](2026-11-29-explicit-save-with-save-as-and-duplicate.md)）、控え・監視・最近使った項目・`session.json`・MCP の `path` はどれもパスで文書を指していた
- MCP では文書の ID（`documentId`）で文書を指せるようになった（#56）ので、パスのない文書もエージェントが読み書きできる

## 決定
- 「新規作成」は保存先の画面を出さず、ファイルも作らず、パスを持たない名称未設定の文書（`名称未設定`・`名称未設定 2` …。使われていない最小の番号）を開く。本文は空、最後に書いた内容も空で、文字コードは UTF-8（BOM なし）、改行は LF。最初の保存の名前の既定が `.md` なので Markdown として扱い、表の文書にはしない
- ファイルを作るのは人間の最初の保存だけ（メニューの「保存」「別名で保存…」「すべて保存」と、閉じる・終了の確かめの「保存」）。どれも「別名で保存…」と同じ保存先の画面（シート）で場所と名前を決め、一時ファイルから置き換えて書く。拡張子がなければ `.md` を足す
- 書けたら同じ文書（同じ文書の ID・タブ・取り消しの履歴・編集の記録・コメント）のままパスを持たせ、その時点からファイルの監視と控えを始める（保存の状態の追跡を始め直す）。書けなかったときは帯ではなくダイアログで知らせ、名称未設定のまま残す
- 名称未設定の文書は控え（`recovery/`）に書かず、`session.json` にも入れない。アプリが正しく終わらなかったときの未保存の変更は失われる
- MCP の `path` は `null` にし（outputSchema は string か null）、`documentId` でだけ指せる。エージェントは名称未設定の文書を作れず、保存もできない。フックはパスのない文書を止めない

## 却下した案
- 先に空のファイルを作る（これまでのやり方）: 場所を決めるまで書き始められず、やめると空のファイルが残る。ほかのエディタの慣習とも違う
- 一時フォルダ（アプリのデータのフォルダなど）に仮のファイルを作り、最初の保存で動かす: 監視・控え・パスの仕組みはそのまま使えるが、人間に見えない場所のファイルを MCP の `path` やフックや最近使った項目が指してしまい、エージェントがそのパスを書き換える・残ったファイルを片付ける必要が出る。正本がどこにあるかが分かりにくい
- 名称未設定の文書も控え・`session.json` に入れて復元する（TextEdit）: 控えのファイル名と復元の先・開き直すタブをパスで決めているので、パスのない文書には別の鍵と保存場所が要る。いまは内容をファイルの外に残さない方を選び、必要になったらこの ADR を置き換える

## 影響
- `FILE-233`〜`FILE-246`・`APP-096`・`MCP-093`・`MCP-094`・`EDIT-034`・`PREVIEW-037`。消した `FILE-012`・`FILE-016`・`FILE-024`・`FILE-025`・`FILE-027`〜`FILE-031`・`FILE-125`・`FILE-140`・`FILE-203`（先に空のファイルを作る規則）はこの決定で置き換わった
- [明示的な保存](2026-11-29-explicit-save-with-save-as-and-duplicate.md)は置き換えない。ファイルに書く時点（人間の保存だけ）と「別名で保存…」の書き方は引き継ぎ、最初の保存はその「別名で保存…」の入口の 1 つになる。ファイルを正本にする考え（[元の決定](2026-11-28-local-file-canonical.md)から引き継いだもの）も変えず、名称未設定の文書は「まだ正本のファイルがない」文書として扱う
- [OS のファイルの画面とダイアログは本体から出す](2026-11-28-file-dialogs-from-rust.md)は置き換えないが、決定の 2 点を変えた。開始ウィンドウの「新規作成」のボタンが呼ぶコマンドは `new_file_dialog` から引数のない `new_document` になり（保存先の画面を出さないため）、`with-editor-core` の `files` から空のファイルを作る処理（`create_empty`・`create_new_empty`）を消した。保存先の画面は最初の保存のときに本体から出す。画面・ダイアログを本体（Rust）から dialog のプラグインで出し、WebView に `dialog:*` の権限を与えないこと、開始ウィンドウのボタンが引数のないコマンドを呼ぶだけでパスを渡さないことは引き継ぐ
- [アプリの外での名前の変更・移動の追いかけ](2026-11-30-follow-renamed-file-by-bookmark.md)は置き換えない。名称未設定の文書はファイルがないので手がかり（ブックマーク）を覚えず追いかけず、最初の保存で書けたファイルから追いかける
- `Document::path` は `Option` になり、パスで決めていた処理（監視・控え・最近使った項目・`session.json`・プレビューの相対パス・フック・`kind`）はパスのない文書を飛ばす
