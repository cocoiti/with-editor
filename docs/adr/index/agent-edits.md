# ADR の目次: agent-edits

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-agent-direct-edit](../2026-11-28-agent-direct-edit.md) | エージェントの編集は提案ではなく直接本文に入れ、色の強調で見せ、人間の Cmd+Z とは分けて 1 件ずつ取り消せるようにする（提案モードは後） | docs/spec/agent-edits.md, docs/spec/editor.md |
| [2026-11-28-agent-edit-events-to-window](../2026-11-28-agent-edit-events-to-window.md) | エージェントの編集の記録とセッションの変化は、同期の Channel とは別の Tauri のイベントで文書のウィンドウに送り、範囲は Yjs の RelativePosition の符号化（base64）で渡して画面が絶対位置に直し、エージェントの色は画面（ウィンドウ）で割り当てる | docs/spec/agent-edits.md, crates/with-editor-core/src/agent_edits.rs, crates/with-editor-core/src/document.rs, src-tauri/src/commands/agent_edits.rs, src/agent-edits/store.ts, src/agent-edits/agent-edits.ts |
| [2026-11-28-agent-edit-record-sticky-range](../2026-11-28-agent-edit-record-sticky-range.md) | エージェントの編集の記録は本体の文書の状態（DocumentState）に持ち、範囲は yrs の StickyIndex（始まりは後ろの文字・終わりは前の文字に付ける）で追い、規則で足した改行も「入れたテキスト」に含める | docs/spec/agent-edits.md, docs/spec/mcp.md, crates/with-editor-core/src/agent_edits.rs, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/edit.rs |
| [2026-11-28-agent-edit-revert-in-window](../2026-11-28-agent-edit-revert-in-window.md) | エージェントの編集の取り消しと状態（変更済み・取り消し済み）の判定は画面（文書のウィンドウの Y.Doc）で行い、取り消しは人間の取り消しの履歴（Y.UndoManager）に 1 項目として積む人間の編集にし、本体には同期で届ける | docs/spec/agent-edits.md, docs/spec/editor.md, src/agent-edits/revert.ts, src/agent-edits/store.ts, src/editor/editor.ts |
