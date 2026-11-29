---
status: accepted
domain: editor
summary: 画面の色は src/app/style.css の :root の CSS の変数 1 か所にまとめ、既定の値をシステムの色を使えないときの色にし、@supports (color: -apple-system-label) の中でだけ変数を WebKit のシステムの色に差し替える（変数に -apple-system-* を直接書く案・Tauri から OS の色を取って渡す案は却下）
related: [docs/spec/editor.md, docs/spec/app.md, docs/spec/preview.md, docs/spec/table.md, src/app/style.css, src/editor/theme.ts, src/editor/markdown.ts, src/app/window-active.ts]
---

# 画面の色は CSS の変数にまとめ、@supports の中でだけ WebKit のシステムの色に差し替える

## 背景
- #61 で画面の色を macOS のシステムの色（外観・アクセントカラー・強調表示色）に従わせることにした（editor.md の「色」）。変えたら開き直さずに 1 秒以内に変わる必要がある
- 受け入れテストの画面は Chromium（Playwright）で動き、`-apple-system-*` を受け付けない。Chromium では今の色（リンク `#2563eb` など）のまま出ることを EDIT-035・PREVIEW-001・表の枠の条件が確かめている
- 色はこれまで style.css の変数、CodeMirror のテーマ（theme.ts）の固定の値、`LINK_COLOR` などの定数、規則ごとの `color: var(..); color: -apple-system-..;` の 2 行書きに散らばっていた

## 決定
- 色は style.css の `:root` の変数（`--fg`・`--bg`・`--secondary-label`・`--link`・`--accent`・`--border`・`--system-red`・`--selection` など）にまとめる。ほかの CSS の規則、theme.ts、markdown.ts は変数だけを使う
- 変数の既定の値（と `prefers-color-scheme: dark` の値）はシステムの色を使えないときの色にする
- `@supports (color: -apple-system-label)` の中でだけ、変数を `-apple-system-*` に差し替える。外観での切り替えは WebKit がシステムの色を変えるのに任せ、この中では外観で分けない。薄い背景（`--accent-highlight` など）は `color-mix()` でシステムの色から作る
- 選択の背景は、システムの色を使えないときは変数を定めず、theme.ts の `var(--selection, <CodeMirror の既定の色>)` で既定の色にする。ウィンドウが前面にないときは、画面が `<html>` に `data-window-inactive` を付け（window-active.ts）、CSS が `--selection` を前面にないときの選択の色にする
- CodeMirror の明暗の印（`dark`）は、CodeMirror の部品の色のために外観に合わせて切り替え続ける

## 却下した案
- 変数に直接 `-apple-system-*` を書く（`--fg: -apple-system-label` を `@supports` なしで書く）: Chromium では使う場所で値が無効になり、既定の色ではなく `initial`（透明・黒）になる。受け入れテストの色がすべて崩れる
- 規則ごとに `color: var(--x); color: -apple-system-x;` と 2 行書く（チャットなどでしていた形）: 色が規則ごとに散らばり、CodeMirror のテーマ（JS の文字列）では 2 行書きができない
- Tauri（本体）から NSColor の値を取って画面に渡す: 外観・アクセントカラーの変化を本体で見張って IPC で送る仕組みが要り、1 秒以内の切り替えと前面かどうかの選択の色を自前で作ることになる。WebKit はシステムの色を自分で変えるので要らない

## 影響
- EDIT-036〜039、PREVIEW-001、APP-043（タブの親フォルダの名前は不透明度ではなく薄い文字の色）、表の選んでいるセルの枠
- 新しい色は `:root` に変数を足し、システムの色があれば `@supports` の中で差し替える。src/app/style.test.ts が、`@supports` の外に `-apple-system-` がないこと・強調の色を規則に直接書いていないことを確かめる
- 変えない色: エージェントの 8 色とアプリの外の灰色（src/agent-edits/colors.ts）、コメントの system yellow、コードの薄い背景、Mermaid のテーマ、印刷の黒と白
