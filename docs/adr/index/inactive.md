# ADR の目次: 置き換え済み・廃止・取り下げ

普段は読まない。決定の経緯を追うときだけ開く。

| ADR | 決定の要点 | 状態 |
|-----|-----------|------|
| [2026-11-28-agent-edit-events-to-window](../2026-11-28-agent-edit-events-to-window.md) | エージェントの編集の記録とセッションの変化は、同期の Channel とは別の Tauri のイベントで文書のウィンドウに送り、範囲は Yjs の RelativePosition の符号化（base64）で渡して画面が絶対位置に直し、エージェントの色は画面（ウィンドウ）で割り当てる | 置き換え済み → [2026-11-29-tabs-address-documents-by-id](../2026-11-29-tabs-address-documents-by-id.md) |
| [2026-11-28-external-change-text-rebase](../2026-11-28-external-change-text-rebase.md) | 外部の変更は、最後に書いた内容から新しい内容への文字の単位の差分（similar の Myers）を取り、最後に書いた内容から今の内容への差分で位置を今の内容の上に移して、出どころ external の 1 つのトランザクションで正本に入れる | 置き換え済み → [2026-11-29-external-change-ask-when-unsaved](../2026-11-29-external-change-ask-when-unsaved.md) |
| [2026-11-28-flush-before-close-and-exit](../2026-11-28-flush-before-close-and-exit.md) | 閉じる・保存・Cmd+Q は本体が閉じる・終了の要求を止め、画面にイベントで未送信の変更を送り切らせて返事（最長 2 秒）を待ってから書き、止められない Dock の「終了」は RunEvent::Exit で書けるものだけ書く | 置き換え済み → [2026-11-29-tabs-address-documents-by-id](../2026-11-29-tabs-address-documents-by-id.md) |
| [2026-11-28-local-file-canonical](../2026-11-28-local-file-canonical.md) | ローカルのファイルを内容の正本にして変更から 1 秒後に自動保存し、CRDT の状態とエージェントの編集の記録はアプリを閉じたら残さない | 置き換え済み → [2026-11-29-explicit-save-only](../2026-11-29-explicit-save-only.md) |
| [2026-11-28-mcp-table-position-value-check](../2026-11-28-mcp-table-position-value-check.md) | テキストのツールの位置はアンカーのテキストと見出しのパスで指定する決定をそのまま引き継ぎ、表のツール（set_cells・insert_rows・delete_rows・insert_columns・delete_columns）は行・列の番号で指したうえで今の値の照合を必須にし、1 つでも一致しなければ何も書かずに VALUE_MISMATCH を返す | 置き換え済み → [2026-11-29-mcp-edit-base-version-conflict](../2026-11-29-mcp-edit-base-version-conflict.md) |
| [2026-11-28-mcp-text-anchor-positioning](../2026-11-28-mcp-text-anchor-positioning.md) | エージェントの編集の位置は、ちょうど 1 か所に一致するテキスト（アンカー）と見出しのパスで指定し、行番号・文字のオフセットは編集の位置に使わない | 置き換え済み → [2026-11-28-mcp-table-position-value-check](../2026-11-28-mcp-table-position-value-check.md) |
| [2026-11-28-menu-undo-as-window-event](../2026-11-28-menu-undo-as-window-event.md) | メニューの「取り消す」「やり直す」と「with-editor を終了」は OS の既定の項目にせず自前の項目にし、取り消し・やり直しは前にある文書のウィンドウへのイベント（menu-undo・menu-redo）にして画面の Y.UndoManager で戻す | 置き換え済み → [2026-11-29-menu-undo-to-document-or-chat](../2026-11-29-menu-undo-to-document-or-chat.md) |
| [2026-11-28-window-sync-over-ipc](../2026-11-28-window-sync-over-ipc.md) | ウィンドウと正本は y-protocols の sync のメッセージを 1 つずつ、画面→本体は IPC のコマンドの生のバイト列、本体→画面は Tauri の Channel で運び、送れなかったら SyncStep1 からつなぎ直す（送り直しの列は持たない） | 置き換え済み → [2026-11-29-tabs-address-documents-by-id](../2026-11-29-tabs-address-documents-by-id.md) |
| [2026-11-29-external-change-ask-when-unsaved](../2026-11-29-external-change-ask-when-unsaved.md) | 外部の変更は、読んだ時点の文書が未保存でなければ最後に書いた内容からの文字の差分を今の内容の上に移して出どころ external で入れ、未保存なら入れずに帯で「ディスクの内容にする／自分の内容を残す」を選ばせ、保存の書き込みの前に同じロックの中でディスクを読んで違えば上書きを確かめる | 置き換え済み → [2026-11-29-external-change-merge-unless-overlapping](../2026-11-29-external-change-merge-unless-overlapping.md) |
