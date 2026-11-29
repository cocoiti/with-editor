# ADR の目次: folders

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-29-folder-sidebar-watch-expanded-only](../2026-11-29-folder-sidebar-watch-expanded-only.md) | フォルダのウィンドウのサイドバーの一覧は、見えている開いたフォルダだけをそれぞれ中のフォルダを含めずに notify で監視し（開いたフォルダそのものの消失・復活はその親を同じく監視して知る）、閉じたら監視をやめ、閉じている間の変化は開いたときに読み直す | docs/spec/folders.md, crates/with-editor-core/src/folders.rs, src-tauri/src/folders.rs, src-tauri/src/commands/folders.rs, src/folders/sidebar.ts, src/folders/tree.ts |
