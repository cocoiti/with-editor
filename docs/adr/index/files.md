# ADR の目次: files

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-28-file-dialogs-from-rust](../2026-11-28-file-dialogs-from-rust.md) | ファイルを選ぶ画面・保存先を決める画面・警告のダイアログは tauri-plugin-dialog を本体（Rust）から呼んで出し、画面（WebView）には dialog のプラグインの権限を与えない | docs/spec/files.md, src-tauri/src/files.rs, src-tauri/src/commands/files.rs, src-tauri/Cargo.toml, src-tauri/capabilities/default.json, crates/with-editor-core/src/files.rs |
| [2026-11-28-watch-parent-folder-with-notify](../2026-11-28-watch-parent-folder-with-notify.md) | 開いている文書のファイルは notify のクレートでファイルのあるフォルダを（中のフォルダを含めずに）監視し、そのパスに当たる変化を知ったら 200 ms まとめてから読んで最後に書いた内容と比べる。読むのは自動保存の書き込みと同じロックで 1 つずつにする | docs/spec/files.md, crates/with-editor-core/src/watch.rs, crates/with-editor-core/src/autosave.rs, Cargo.toml, crates/with-editor-core/Cargo.toml |
| [2026-11-29-explicit-save-only](../2026-11-29-explicit-save-only.md) | ファイルを内容の正本のままにし、ファイルに書くのは人間の保存（Cmd+S・閉じる・終了の確かめの「保存」「すべて保存」・帯の「元の場所に保存」「別の場所に保存」）のときだけにし、未保存は本文と最後に書いた内容の比較で決め、閉じる・終了（Dock の「終了」・ログアウトを含む）で未保存があれば確かめる | docs/spec/files.md, docs/spec/app.md, docs/spec/sync.md, docs/spec/agent-edits.md, crates/with-editor-core/src/save.rs, crates/with-editor-core/src/closing.rs, crates/with-editor-core/src/document.rs, src-tauri/src/closing.rs, src-tauri/src/alert.rs, src-tauri/src/terminate.rs, src-tauri/src/lib.rs, src-tauri/src/menu.rs |
| [2026-11-29-external-change-ask-when-unsaved](../2026-11-29-external-change-ask-when-unsaved.md) | 外部の変更は、読んだ時点の文書が未保存でなければ最後に書いた内容からの文字の差分を今の内容の上に移して出どころ external で入れ、未保存なら入れずに帯で「ディスクの内容にする／自分の内容を残す」を選ばせ、保存の書き込みの前に同じロックの中でディスクを読んで違えば上書きを確かめる | docs/spec/files.md, docs/spec/sync.md, docs/spec/editor.md, docs/spec/agent-edits.md, crates/with-editor-core/src/merge.rs, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/save.rs, crates/with-editor-core/src/watch.rs, src-tauri/src/alert.rs |
