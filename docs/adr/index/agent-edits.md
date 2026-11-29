# ADR の目次: agent-edits

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-agent-direct-edit](../2026-11-28-agent-direct-edit.md) | エージェントの編集は提案ではなく直接本文に入れ、色の強調で見せ、人間の Cmd+Z とは分けて 1 件ずつ取り消せるようにする（提案モードは後） | docs/spec/agent-edits.md, docs/spec/editor.md |
| [2026-11-28-agent-edit-record-sticky-range](../2026-11-28-agent-edit-record-sticky-range.md) | エージェントの編集の記録は本体の文書の状態（DocumentState）に持ち、範囲は yrs の StickyIndex（始まりは後ろの文字・終わりは前の文字に付ける）で追い、規則で足した改行も「入れたテキスト」に含める | docs/spec/agent-edits.md, docs/spec/mcp.md, crates/with-editor-core/src/agent_edits.rs, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/edit.rs |
| [2026-11-29-background-tab-mark-in-window](../2026-11-29-background-tab-mark-in-window.md) | 選んでいないタブの印は画面（文書のウィンドウ）が持ち、タブの文書の記録（store）が 1 回目の接続のあとに増えたときに、本体が選んでいるタブでなければ出し、そのタブが選ばれたら消す（本体の document-tabs には足さない） | docs/spec/agent-edits.md, docs/spec/app.md, src/document/window.ts, src/document/tab-bar.ts, src/agent-edits/store.ts |
| [2026-11-29-external-change-as-agent-edit](../2026-11-29-external-change-as-agent-edit.md) | 未保存でない文書に取り込んだアプリの外の変更は、取り込みの差分を「変わらない行が 1 行以上あるか」で分けたまとまりごとに、名前 アプリの外・灰色 #4b5563・editId ext-{番号} のエージェントの編集として本体で記録し、まとまりが 20 件を超えたら 1 件にする | docs/spec/agent-edits.md, docs/spec/files.md, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/agent_edits.rs, crates/with-editor-core/src/merge.rs, src/agent-edits/ |
| [2026-11-30-agent-edit-revert-in-window](../2026-11-30-agent-edit-revert-in-window.md) | エージェントの編集の取り消しと状態（変更済み・取り消し済み）の判定は画面のタブの文書ごとの Y.Doc で行い、取り消しはそのタブの人間の取り消しの履歴（Y.UndoManager）に 1 項目として積む人間の編集にし、本体には同期で届ける | docs/spec/agent-edits.md, docs/spec/editor.md, src/agent-edits/revert.ts, src/agent-edits/store.ts, src/agent-edits/agent-edits.ts, src/document/tab.ts, src/editor/editor.ts |
