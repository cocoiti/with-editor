# with-editor

MCP サーバと人間が同時編集できるエディタ。人間がデスクトップアプリ（macOS）で開いている Markdown／テキストのファイルを、AI エージェント（Claude Code など）が MCP のツールで同時に読み書きできる。エージェントの編集は誰が書いたか分かる形で現れ、1 件ずつ取り消せる。

- 構成: Tauri。画面は TypeScript（CodeMirror 6・Yjs）、本体は Rust（yrs・rmcp）
- 企画: `docs/design/concept.md`
- 仕様: `docs/spec/`（領域ごとの今の仕様）。設計判断の記録: `docs/adr/`

開発コマンドは最初の Issue で決めて、ここに書く。
