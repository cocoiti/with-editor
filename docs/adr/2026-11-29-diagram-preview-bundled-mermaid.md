---
status: accepted
domain: preview
summary: プレビューの Mermaid の図は、画面に同梱した mermaid.js（11 系、版を固定）を使うときだけ読み込んで securityLevel strict で描き、外へは通信しない。PlantUML はいまは描かず、後で手元の plantuml コマンドで描く形を足せるよう、図の描き手をコードブロックの言語ごとに差し替えられる形にする
related: [docs/spec/preview.md, src/preview/diagrams/, package.json, src-tauri/tauri.conf.json]
---

# プレビューの Mermaid の図は同梱の mermaid.js で描き、PlantUML はいまは描かない

## 背景
Markdown のプレビュー（`docs/spec/preview.md`）で、Mermaid のコードブロックを図として描くことを人間が決めた。条件は、オフラインで描き文書の内容を外に送らないこと、描けないときはエラーとコードを出すこと。PlantUML は描かず、コードのまま「対応していません」と添える（人間の決定）。プレビューは HTML を解釈せず、スクリプトを動かさず、CSP（`default-src 'self'; style-src 'self' 'unsafe-inline'`）を広げない（`2026-11-29-markdown-preview-markdown-it-escaped-html`）。GitHub・VS Code・Obsidian・Typora は ```` ```mermaid ```` を図にし、描けないときは文法のエラーを出す。

## 決定
- Mermaid は mermaid.js（11 系。`package.json` に版を固定）を画面に同梱し、プレビューに Mermaid のコードブロックが初めて出たときだけ読み込む（Vite のコード分割で別のチャンクにし、動的 import で読む。CDN から読まない）
- 設定は `startOnLoad: false`・`securityLevel: 'strict'`（図の文字の HTML を解釈せず、`click` を働かせない）・`suppressErrorRendering: true`・`maxTextSize: 50000`。テーマは外観に合わせて `default`／`dark`
- 描いた SVG は画面のコードで DOM に入れる。CSP は広げない（`script-src` に `'unsafe-eval'`・`'unsafe-inline'` を足さない。SVG の中の `<style>` は今の `style-src 'unsafe-inline'` の範囲）。広げないと描けないと分かったときは、この ADR を置き換えて決め直す
- 図の描き手はコードブロックの言語ごとに差し替えられる形にする（`src/preview/diagrams/` の `{ languages: string[], render(source, theme): Promise<SVG の文字列 | エラー> }`）。コードとテーマが同じ図は前の結果を使い、1 つの文書で描くのは 50 個まで
- PlantUML はいまは描かない
- 後で足す形（今は作らない）: 設定ファイル（`docs/spec/app.md`「設定ファイル」）の項目 `plantumlCommand`（既定 `null` で無効。値は `plantuml` のコマンドの絶対パス）を有効にしたら、本体が `{コマンド} -tsvg -pipe` をシェルを通さずに起動し、コードを標準入力で渡し、10 秒で打ち切り、出た SVG を描き手の `plantuml`・`puml` の結果として出す（`<img>` と Blob の URL で出すなら CSP の `img-src` に `blob:` を足すかを、そのとき決める）。通信はしない

## 却下した案
- CDN から mermaid を読む: オフラインで描けず、外に通信する
- PlantUML のサーバ・Kroki に送る: 文書を外に送る。人間の決定に反する
- mermaid-cli を本体で動かす: Chromium が要る
- plantuml.jar を同梱する: Java が要り、大きい
- 起動時に mermaid を読み込む: 図のない文書でもエディタの起動が遅くなる

## 影響
- SPEC: `docs/spec/preview.md` の「図」「安全」、PREVIEW-019〜PREVIEW-024
- パス: `src/preview/diagrams/`・`package.json`・`src-tauri/tauri.conf.json`（CSP は変えない）
- 画面のビルドに mermaid の別のチャンクが増える（アプリの大きさが増える）
