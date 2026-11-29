---
status: accepted
domain: preview
summary: プレビューの手元の画像は本体の IPC が拡張子と大きさを確かめてから読んで返し、画面は Blob の URL で出す（CSP は img-src 'self' blob: data: だけを足す）。外部の画像は読み込まず、既定のアプリで開くリンクは http・https・mailto に限って opener の capability の scope でも絞る
related: [docs/spec/preview.md, crates/with-editor-core/src/preview.rs, src-tauri/src/commands/preview.rs, src-tauri/capabilities/document.json, src-tauri/tauri.conf.json, src/preview/]
---

# プレビューの手元の画像は本体が確かめて読み、画面は Blob の URL で出す

## 背景
プレビューのリンクを開き、文書のフォルダの画像を出す（#81、`docs/spec/preview.md` の「リンクと画像」）。`2026-11-29-markdown-preview-markdown-it-escaped-html` は画像を読み込まず、CSP を `default-src 'self'; style-src 'self' 'unsafe-inline'` のままにすると決めていた。文書はエージェントも書くので、`![](../.ssh/id_rsa)` のような行き先で手元の秘密のファイルを読ませる・外へ通信させる余地を作らないことが要る。CSP の `default-src 'self'` は広げない。

## 決定
- 手元の画像は、画面が書いたままの行き先を本体のコマンド `preview_image` に渡し、本体（`with_editor_core::preview`）が文書のフォルダから解いて、書いたパスとシンボリックリンクをたどった先の両方が画像の拡張子（png・jpg・jpeg・gif・webp・svg）で、20 MB までのときだけ読んでバイト列で返す。それ以外は中身を読まずに理由だけを返す
- 画面はバイト列を Blob の URL にして `img` で出す。CSP に足すのは `img-src 'self' blob: data:` だけで、`script-src` と `default-src` は変えない。画面にファイルを読む権限（fs のプラグイン・asset protocol）は与えない
- 外部の画像（`http:`・`https:`）は読み込まず、枠に行き先を出す
- 既定のアプリで開くリンクのスキームは `http`・`https`・`mailto` だけにする。画面で分けたうえで、opener のプラグイン（`tauri-plugin-opener` 2.7 系）の `opener:allow-open-url` を文書のウィンドウ（`window-*`）だけに、scope を `http://*`・`https://*`・`mailto:*` に絞って与える（`src-tauri/capabilities/document.json`）。開く前に確かめない（VS Code・Obsidian などのエディタのプレビューの定番にならう）
- ファイルへのパスのリンクは、本体が解いてバイナリでないファイルなら、押したウィンドウのタブで開く（Cmd+O と同じ）。`file:` のリンクはリンクにしない

## 却下した案
- asset protocol（`convertFileSrc`）の scope を `$HOME/**` にする: 画面から家のフォルダのどのファイルでも読めるようになり、拡張子と大きさの確かめを本体で強制できない。CSP にも `asset:` を足す必要がある
- 外部の画像を読み込む: 文書を開くだけで外へ通信し、エージェントが書いた URL で見たことを外に知らせられる（追跡の画像）。CSP の `img-src` に `https:` を足すことになる
- 画像以外のファイル（PDF・バイナリなど）へのリンクを既定のアプリで開く: 文書に書いたリンクで任意のファイル・アプリを開けてしまう（実行のファイルを含む）。`open_path` の権限を与えない
- 画像を base64 の文字列で IPC に載せて `data:` の URL で出す: 20 MB の画像で 27 MB の JSON になり遅い

## 影響
- SPEC: `docs/spec/preview.md` の「安全」「リンクと画像」、PREVIEW-006・PREVIEW-008・PREVIEW-025〜PREVIEW-032
- パス: `crates/with-editor-core/src/preview.rs`・`src-tauri/src/commands/preview.rs`・`src-tauri/capabilities/document.json`・`src-tauri/tauri.conf.json`（CSP）・`src-tauri/Cargo.toml`（opener）・`src/preview/`
- `2026-11-29-markdown-preview-markdown-it-escaped-html` のうち「画像は読み込まず枠に置き換える」「CSP は今のまま」の 2 点だけをこの ADR で変える（markdown-it・`html: false`・`validateLink`・スクリプトを動かさないことはそのまま）
