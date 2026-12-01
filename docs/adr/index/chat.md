# ADR の目次: chat

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-12-01-chat-selection-line-column-from-screen](../2026-12-01-chat-selection-line-column-from-screen.md) | 本文なしのメッセージの selection は {startLine, startColumn, endLine, endColumn, text} にし、行は read_document と同じ 1 から、列は行の先頭からの Unicode のコードポイントで 1 から数える。範囲は押した時点に画面がエディタの主の選択範囲から作って chat_notify で送り、本体は位置を確かめて 10000 文字を超える text を null にするだけにする（文字の位置・UTF-16・本体が今の本文から作る案は却下） | docs/spec/chat.md, docs/spec/mcp.md, crates/with-editor-core/src/chat.rs, crates/with-editor-core/src/mcp.rs, src-tauri/src/commands/chat.rs, src/chat/notify.ts, src/chat/backend.ts, src/document/tab.ts |
| [2026-12-01-notify-agent-cmd-shift-enter](../2026-12-01-notify-agent-cmd-shift-enter.md) | 「エージェントに知らせる」はメニューの「編集」の項目にして Cmd+Shift+Enter を付け、前にある文書のウィンドウに menu-notify-agent を送って画面がフォーカスに依らず選んでいるタブの文書と範囲を送る。入力欄（チャットの送る欄・コメントの欄・表のセル・検索の欄）は Cmd+Shift+Enter を自分の操作にせずメニューに任せる（Cmd+Enter・Cmd+L・Cmd+Shift+L・画面だけのキーは却下） | docs/spec/chat.md, docs/spec/app.md, src-tauri/src/menu.rs, src-tauri/src/tabs.rs, src/chat/notify.ts, src/chat/composer.ts, src/comments/field.ts, src/table/grid.ts, src/editor/search.ts, src/document/window.ts |
