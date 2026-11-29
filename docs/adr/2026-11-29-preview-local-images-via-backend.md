---
status: accepted
domain: preview
summary: Markdown のプレビューは画面で markdown-it を使い HTML を解釈せずに描き（html false・スクリプトを動かさない）、手元の画像は本体の IPC が拡張子と大きさを確かめてから読んで返して画面は Blob の URL で出す（CSP は img-src 'self' blob: data: だけを足す）。外部の画像は読み込まず、既定のアプリで開くリンクは http・https・mailto に限って opener の capability の scope でも絞る
related: [docs/spec/preview.md, src/preview/, package.json, crates/with-editor-core/src/preview.rs, src-tauri/src/commands/preview.rs, src-tauri/capabilities/document.json, src-tauri/tauri.conf.json]
---

# プレビューは markdown-it で HTML を解釈せずに描き、手元の画像は本体が確かめて読んで Blob の URL で出す

## 背景
プレビューのリンクを開き、文書のフォルダの画像を出す（#81、`docs/spec/preview.md` の「リンクと画像」）。これまでの `2026-11-29-markdown-preview-markdown-it-escaped-html` は、画像を読み込まず、CSP を `default-src 'self'; style-src 'self' 'unsafe-inline'` のまま広げないと決めていた。この ADR はそれを置き換え、変わらない決定も引き継ぐ。プレビューは打つたびに 0.5 秒以内に描き直せ、描いた要素と元の行が対応している必要がある。文書はエージェントも書くので、そのまま描いても安全で、`![](../.ssh/id_rsa)` のような行き先で手元の秘密のファイルを読ませる・外へ通信させる余地を作らないことが要る。

## 決定
- 描き方（前の ADR から引き継ぐ）: プレビューは画面（`src/preview/`）で markdown-it（14 系。`package.json` に版を固定）を使って描き、トークンの `map` で元の行を知る。設定は `html: false`・`linkify: true`・`typographer: false`・`breaks: false`。リンクの許可は既定の `validateLink`（`javascript:`・`vbscript:`・`file:`・画像でない `data:` を拒む）に任せる。プレビューの中ではスクリプトを動かさず、`script-src` に `'unsafe-inline'`・`'unsafe-eval'` を足さない。リンクを押したときのページの移動は画面で止める
- 手元の画像: 画面が書いたままの行き先を本体のコマンド `preview_image` に渡し、本体（`with_editor_core::preview`）が文書のフォルダから解いて、普通のファイルで、書いたパスとシンボリックリンクをたどった先の両方が画像の拡張子（png・jpg・jpeg・gif・webp・svg）で、20 MB までのときだけ読んでバイト列で返す。それ以外は中身を読まずに理由だけを返す
- 画面はバイト列を Blob の URL にして `img` で出す。CSP に足すのは `img-src 'self' blob: data:` だけで、`default-src 'self'` と `script-src` は変えない。画面にファイルを読む権限（fs のプラグイン・asset protocol）は与えない
- 外部の画像（`http:`・`https:`）は読み込まず、枠に行き先を出す
- 既定のアプリで開くリンクは `http`・`https`・`mailto` だけ。画面で分けたうえで、opener のプラグイン（`tauri-plugin-opener` 2.7 系）の `opener:allow-open-url` を文書のウィンドウ（`window-*`）だけに、scope を `http://*`・`https://*`・`mailto:*` に絞って与える（`src-tauri/capabilities/document.json`）。開く前に確かめない（VS Code・Obsidian などの定番にならう）
- ファイルへのパスのリンクは、本体が解いて普通のファイル（フォルダ・デバイス・名前付きパイプでない）でバイナリでないときだけ、押したウィンドウのタブで開く（Cmd+O と同じ）。`file:` のリンクはリンクにしない

## 却下した案
- marked・unified（remark・rehype）・本体の pulldown-cmark で描く・iframe の sandbox に描く: 前の ADR のとおり（行の対応が取れない・重い・IPC の往復で間隔を守りにくい・隔離の利点が小さい）
- HTML を許し DOMPurify で消毒する: 攻撃面が広がる。後から広げられる（逆は戻しにくい）
- asset protocol（`convertFileSrc`）の scope を `$HOME/**` にする: 画面から家のフォルダのどのファイルでも読め、拡張子と大きさの確かめを本体で強制できない。CSP に `asset:` も要る
- 外部の画像を読み込む: 開くだけで外へ通信し、エージェントが書いた URL で見たことを外に知らせられる（追跡の画像）。`img-src` に `https:` を足すことになる
- 画像以外のファイル（PDF・実行のファイルなど）へのリンクを既定のアプリで開く: 文書に書いたリンクで任意のファイル・アプリを開けてしまう。`open_path` の権限を与えない
- 画像を base64 で IPC に載せて `data:` の URL で出す: 20 MB の画像で 27 MB の JSON になり遅い

## 影響
- SPEC: `docs/spec/preview.md` の「描き方」「安全」「リンクと画像」、PREVIEW-006・PREVIEW-008〜PREVIEW-010・PREVIEW-016・PREVIEW-025〜PREVIEW-032
- パス: `src/preview/`・`package.json`・`crates/with-editor-core/src/preview.rs`・`src-tauri/src/commands/preview.rs`・`src-tauri/capabilities/document.json`・`src-tauri/tauri.conf.json`（CSP）・`src-tauri/Cargo.toml`（opener）
- `2026-11-29-markdown-preview-markdown-it-escaped-html` を置き換える。HTML の埋め込み・数式などを足すときは、この決定（HTML を解釈しない・スクリプトを動かさない）との関係を新しい ADR で決める
