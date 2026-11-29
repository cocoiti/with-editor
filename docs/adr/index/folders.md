# ADR の目次: folders

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-29-folder-sidebar-watch-kqueue-on-macos](../2026-11-29-folder-sidebar-watch-kqueue-on-macos.md) | サイドバーの一覧は見えている開いたフォルダ（と開いたフォルダの親）だけをそれぞれ中のフォルダを含めずに監視し、macOS は FSEvents が混むと数秒遅れるので kqueue で直に、ほかは notify で監視する | docs/spec/folders.md, crates/with-editor-core/src/folders.rs, crates/with-editor-core/src/folders/kqueue.rs, src-tauri/src/folders.rs, src-tauri/src/commands/folders.rs, src/folders/sidebar.ts, src/folders/tree.ts |
