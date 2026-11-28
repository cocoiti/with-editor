# ADR の目次: files

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-file-dialogs-from-rust](../2026-11-28-file-dialogs-from-rust.md) | ファイルを選ぶ画面・保存先を決める画面・警告のダイアログは tauri-plugin-dialog を本体（Rust）から呼んで出し、画面（WebView）には dialog のプラグインの権限を与えない | docs/spec/files.md, src-tauri/src/files.rs, src-tauri/src/commands/files.rs, src-tauri/Cargo.toml, src-tauri/capabilities/default.json, crates/with-editor-core/src/files.rs |
| [2026-11-28-local-file-canonical](../2026-11-28-local-file-canonical.md) | ローカルのファイルを内容の正本にして変更から 1 秒後に自動保存し、CRDT の状態とエージェントの編集の記録はアプリを閉じたら残さない | docs/spec/files.md, docs/spec/agent-edits.md, docs/spec/sync.md |
