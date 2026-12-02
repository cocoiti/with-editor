---
status: accepted
domain: cross
summary: 名称未設定の文書は最初の保存までファイルを持たない決定（UTF-8・LF・Markdown、人間の最初の保存だけがファイルを書く、控えにも session.json にも入れない）を引き継ぎ、エージェントも MCP の create_untitled_document で同じ名称未設定の文書を作れるようにし、任意の最初の本文は 1 回のエージェントの編集として記録し、タブは最後に前面にあった文書のウィンドウに足してアプリを前面に出さない（ファイルを作るツール・一時フォルダの仮のファイル・人間に頼むだけ・前面に出すは却下）
related: [docs/spec/mcp.md, docs/spec/files.md, docs/spec/app.md, docs/spec/agent-edits.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/sync.rs, crates/with-editor-core/src/agent_edits.rs, src-tauri/src/commands/document.rs, src-tauri/src/windows.rs, src-tauri/src/lib.rs, docs/agents.md, docs/agents.ja.md, docs/adr/2026-11-30-untitled-document-before-first-save.md]
---

# エージェントも名称未設定の文書を作れる（ファイルは作らず、アプリを前面に出さない）

## 背景
- [名称未設定の文書は最初の保存までファイルを持たない](2026-11-30-untitled-document-before-first-save.md)で、「新規作成」はファイルを作らずパスのない文書を開くことにし、そのとき「エージェントは名称未設定の文書を作れず、保存もできない」とした。エージェントは人間に Cmd+N を頼むしかなく、チャットで下書きを始めたいときに一往復かかる（Issue #208）。この要望は人間の決定（PMO 経由）で、MCP のツールとして足す
- 名称未設定の文書は `documentId` で読み書きでき、ファイル・控え・`session.json` を持たないので、エージェントが作ってもディスクには何も残らない。保存は人間だけ（[エージェントは保存できない](2026-11-29-agent-cannot-save.md)）は変えない
- 人間が頼んでいないウィンドウの変化は人間の作業の場所を奪いうる。macOS の HIG はアプリが自分を前面に出すことを避けるよう求める

## 決定
- 前の ADR の決定のうち、エージェントが作れないこと以外はすべて引き継ぐ: 「新規作成」は保存先の画面を出さずパスのない名称未設定の文書（使われていない最小の番号、本文は空、UTF-8・BOM なし・LF、Markdown として扱い表の文書にしない）を開く。ファイルを作るのは人間の最初の保存だけで、書けたら同じ文書のままパスを持たせて監視と控えを始める。名称未設定の文書は控えにも `session.json` にも入れない。MCP の `path` は `null` で `documentId` でだけ指せ、フックはパスのない文書を止めない
- MCP に `create_untitled_document`（任意の `text`）を足し、人間の「新規作成」と同じ名称未設定の文書を作って `{documentId, name, version}` を返す。ファイルも保存先の画面も作らない。`name` は表示の言語に依らず日本語
- `text` が空でなければ、空の文書の先頭に入れた 1 回のエージェントの編集（ツール名 `create_untitled_document`）として記録する（エージェントが書いた範囲が見え、取り消せるようにするため）。強調・一覧・「取り消す」を効かせる。最後に書いた内容は空のままなので未保存になる。結果の `version` は本文を入れたあとの版
- タブは最後に前面にあった文書のウィンドウの、選んでいるタブのすぐ右に足して選ぶ。アプリを前面に出さず（HIG が、頼まれていないのにアプリが自分を前面に出すことを避けるよう求めるため）、ウィンドウを前に出さず最小化から戻さず、キーウィンドウを変えない。文書のウィンドウがなければ、キーにしない新しいウィンドウを開いて開始ウィンドウを閉じる
- 終了の手順の途中・文書のウィンドウを開けないときは `UNAVAILABLE`。どの文書を開くか・終了の途中かの判定と最初の本文の記録は `with-editor-core`（`DocumentWindows::open_untitled_for_agent`）に置き、ウィンドウを出す部分だけをアプリが関数（`McpServer::set_untitled_opener`）で入れ、main thread で行う

## 却下した案
- エージェントがファイルを作るツール（パスを受けて空のファイルを作る）: エージェントが人間の見ていない場所にファイルを残せるようになり、保存は人間だけという境界が崩れる
- アプリのデータのフォルダに仮のファイルを作る: 前の ADR で却下した理由（見えない場所のパスを MCP・フック・最近使った項目が指す）がそのまま当たる
- これまでどおり人間に頼むだけにする: 下書きを始めるたびに一往復かかり、Issue の目的を満たさない
- 人間の「新規作成」と同じくウィンドウを前に出してアプリを前面にする: 人間が別のアプリで作業しているときに入力の先を奪う
- 最初の本文を人間の編集・記録なしで入れる: エージェントが書いた範囲が見えず、取り消せない

- `wedt --new`（コマンドで新しい文書を作らせる）: 結果として `documentId` を返せず、エージェントがその後 MCP で読み書きできない。新しい IPC と認証が要り、フックの外の経路が増える

## 影響
- `MCP-080`・`MCP-099`〜`MCP-103`・`APP-171`・`APP-172`。前の ADR の `FILE-233`〜`FILE-246`・`APP-096`・`MCP-093`・`MCP-094`・`EDIT-034`・`PREVIEW-037` はそのまま
- `with-editor-core` の `mcp`（ツール・`UNAVAILABLE`）・`sync`（`open_untitled_for_agent`）・`agent_edits`（`EditTool::CreateUntitledDocument`）、`src-tauri/src/commands/document.rs`（`untitled_opener`）・`src-tauri/src/windows.rs`（キーにしないウィンドウ）
- 新しいウィンドウを `focused(false)` で作っても macOS が前に出さないかは、手の確かめ（`docs/manual-tests/app.md` の APP-171・APP-172）で確かめる
