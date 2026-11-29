---
status: accepted
domain: mcp
summary: エージェントは文書を保存できず（MCP はエディタの中の文書を操作し、ファイルは操作しない）、保存は人間が行い、エージェントには list_documents・read_document の unsaved で未保存を知らせる（save_document は却下。今後変わる可能性あり）
related: [docs/spec/mcp.md, docs/spec/files.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/document.rs]
---

# エージェントは保存できず、保存は人間が行い、未保存は unsaved で知らせる

## 背景
- [明示的な保存](2026-11-29-explicit-save-only.md)で自動保存をやめ、ファイルに書くのは人間が保存したときだけになった。エージェントの編集も、人間が保存するまでディスクに出ない
- エージェントは自分のファイルの読み取り・テスト・git でディスクを読むことがあり、未保存のままだとアプリの内容より古いファイルを見る。それに気づく手段がなかった
- エージェントに保存させるか（#45 の `save_document`）、未保存を知らせるだけにするかを決める必要があった

## 決定
- MCP のツールは開いている文書（エディタの中の内容）を操作するもので、ファイルを操作しない。エージェントが文書をファイルに保存するツールは作らない。保存は人間が行う
- エージェントに未保存を知らせるのは、`list_documents` の各文書と `read_document` の結果の `unsaved`（boolean、必須）で行う。定義は files.md の「未保存」（本文が最後に書いた内容と違う）をそのまま使い、人間の編集とエージェントの編集を分けない。本体の正本で決め、画面から届いていない変更は数えない
- 2 つのツールの `description` に、`unsaved` が `true` のときディスクのファイルが古いこと、保存は人間が行うことを書く
- 人間の決定（Q-014、2026-11-29）。今後変わる可能性あり（エージェントに保存を許す場合は、この ADR を置き換える）

## 却下した案
- `save_document`（#45。エージェントが保存する）: ファイルに出す時点を人間が選ぶという明示的な保存の意味が崩れる。人間とエージェントの変更が混ざった文書を、人間が確かめる前にディスクへ書くことになる
- 未保存を知らせない: エージェントがディスクの古い内容をもとに作業し、誤りに気づけない
- `unsaved` を人間の編集・エージェントの編集に分けて返す: 本体の未保存の定義（files.md）が分けておらず、取り消しで戻ったときの扱いが二重になる
- 画面の未保存の印 `●`（未送信の変更を含む）と同じにする: 本体は画面に届いていない変更を知らず、MCP の呼び出しの時点で決められない

## 影響
- `MCP-055`・`MCP-056`・`MCP-057`、`MCP-004`・`MCP-005`（結果に `unsaved` が加わる）
- `crates/with-editor-core/src/mcp.rs`（`DocumentSummary`・`ReadDocumentOutput` の `unsaved`、2 つのツールの説明）、`crates/with-editor-core/src/document.rs`（`DocumentState::unsaved`）
- 保存のツールを足すときは、この ADR を置き換え、files.md の「保存」と closing の確かめとの関係を決め直す
