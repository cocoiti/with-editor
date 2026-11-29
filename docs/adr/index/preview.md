# ADR の目次: preview

このファイルは scripts/adr-index.py が作る。手で書き換えない。

| ADR | 決定の要点 | 関連 |
|-----|-----------|------|
| [2026-11-29-diagram-preview-bundled-mermaid](../2026-11-29-diagram-preview-bundled-mermaid.md) | プレビューの Mermaid の図は、画面に同梱した mermaid.js（11 系、版を固定）を使うときだけ読み込んで securityLevel strict で描き、外へは通信しない。PlantUML はいまは描かず、後で手元の plantuml コマンドで描く形を足せるよう、図の描き手をコードブロックの言語ごとに差し替えられる形にする | docs/spec/preview.md, src/preview/diagrams/, package.json, src-tauri/tauri.conf.json |
| [2026-11-29-markdown-preview-markdown-it-escaped-html](../2026-11-29-markdown-preview-markdown-it-escaped-html.md) | Markdown のプレビューは画面（TypeScript）で markdown-it を使って描き、HTML のタグは解釈せず文字として出し（html false）、プレビューの中ではスクリプトを動かさず外部の資源も読み込まない（CSP は default-src 'self' のまま広げない） | docs/spec/preview.md, src/preview/, src-tauri/tauri.conf.json, package.json |
