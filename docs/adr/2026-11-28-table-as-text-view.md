---
status: superseded
superseded_by: 2026-11-30-table-as-text-view
domain: table
summary: 表の文書（CSV・TSV）の正本はほかの文書と同じく CSV／TSV のテキスト（Y.Text）のまま持ち、表は読むたびにテキストから作る見え方にして、セルの編集はそのセルのテキストの範囲だけを置き換える（セルを Y.Array／Y.Map の構造で持つことは却下）
related: [docs/spec/table.md, docs/spec/mcp.md, docs/spec/files.md, crates/with-editor-core/src/table.rs, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/tests/fixtures/table]
---

# 表の文書の正本は CSV／TSV のテキストのままにし、表はテキストから作る見え方にする

## 背景
CSV・TSV のファイルを開き、人間とエージェントが表として読み書きできるようにする（Issue #32）。
今の文書は、ローカルのファイルを正本にし（`2026-11-28-local-file-canonical`）、開いている間の内容を
yrs の `Y.Text` 1 つに置き、外部の変更はテキストの差分で取り込み（`2026-11-28-external-change-text-rebase`）、
エージェントの編集はテキストのアンカーで位置を決めて、入った範囲を `Y.Text` の位置で記録する
（`2026-11-28-agent-edit-record-sticky-range`）。表の文書をどう持つかで、これらをそのまま使えるかが決まる。

## 決定
- 表の文書の正本も、ほかの文書と同じ CSV／TSV のテキスト（`Y.Text`）のまま持つ
- 表（行とセル）は、読むたびにそのテキストから作る見え方にする（`crates/with-editor-core/src/table.rs` の `parse`）。
  区切り文字は今のパスの拡張子だけで決める
- 表を変える操作（セルの書き換え・行や列の挿入と削除）は、表を書き直さず、変わるセルや行のテキストの範囲だけを
  置き換える変更の列にし、1 つのトランザクションで正本に入れる。ほかのセルの引用符の付け方は書き直さない
- 読み方と書き方の例は JSON（`crates/with-editor-core/tests/fixtures/table/`）に置き、本体の単体テストで確かめる。
  画面の側で同じ規則を書くときも同じ例で確かめる

## 却下した案
- セルを `Y.Array`（行）と `Y.Map`／`Y.Array`（セル）の構造で持ち、保存のときに CSV に書く:
  セルの単位で同時の編集が収束しやすいが、ファイルが正本の決定・外部の変更の取り込み（テキストの差分を構造に
  写す変換が要る）・テキストのツール（`read_document`・`replace_text`・`insert_text`）・エージェントの編集の範囲
  （`Y.Text` の位置）がすべてテキストと構造の二重になる。書き戻すたびに引用符や空白が正規化され、
  人間が書いた CSV の見た目が変わる
- 開くときに表に変換し、テキストとしては扱わない: 閉じない引用符などの形が正しくない CSV を開けない・直せない

## 影響
- `TABLE-001`〜`TABLE-010`・`MCP-044` が当たる。表の文書でも BOM・改行コード・自動保存・外部の変更はテキストの文書と同じに働く
- 同時の変更はテキストの単位で収束するので、同じセルを同時に変えると両方の文字が混ざることがある（テキストの文書と同じ）
- 大きな表では読むたびに全体を読み直す。遅くなったら、そのときに読み方を速くする
