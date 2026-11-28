# ADR の目次: agent-edits

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-agent-direct-edit](../2026-11-28-agent-direct-edit.md) | エージェントの編集は提案ではなく直接本文に入れ、色の強調で見せ、人間の Cmd+Z とは分けて 1 件ずつ取り消せるようにする（提案モードは後） | docs/spec/agent-edits.md, docs/spec/editor.md |
| [2026-11-28-agent-edit-record-sticky-range](../2026-11-28-agent-edit-record-sticky-range.md) | エージェントの編集の記録は本体の文書の状態（DocumentState）に持ち、範囲は yrs の StickyIndex（始まりは後ろの文字・終わりは前の文字に付ける）で追い、規則で足した改行も「入れたテキスト」に含める | docs/spec/agent-edits.md, docs/spec/mcp.md, crates/with-editor-core/src/agent_edits.rs, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/edit.rs |
