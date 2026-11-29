---
status: superseded
superseded_by: 2026-11-29-preview-local-images-via-backend
domain: preview
summary: Markdown のプレビューは画面（TypeScript）で markdown-it を使って描き、HTML のタグは解釈せず文字として出し（html false）、プレビューの中ではスクリプトを動かさず外部の資源も読み込まない（CSP は default-src 'self' のまま広げない）
related: [docs/spec/preview.md, src/preview/, src-tauri/tauri.conf.json, package.json]
---

# Markdown のプレビューは画面で markdown-it を使い、HTML を解釈せずに描く

## 背景
Markdown の文書の横（または切り替え）にプレビューを出し、人・エージェント・アプリの外での変更をそのまま反映する（`docs/spec/preview.md`）。描く仕組みは、打つたびに 0.5 秒以内に描き直せる速さ、後で足すエディタとのスクロールの連動のための「描いた要素と元の行の対応」、エージェントが書いた文書をそのまま描いても安全であることを満たす必要がある。画面は TypeScript（`docs/adr/2026-11-28-tauri-desktop-app.md`）で、ウィンドウの CSP は `default-src 'self'; style-src 'self' 'unsafe-inline'`。

## 決定
- プレビューは画面（`src/preview/`）で markdown-it（14 系。`package.json` に版を固定）を使って描く。トークンの `map` で元の行が分かるので、描き直したときのスクロールの位置とエディタとの連動に使う
- 設定は `html: false`（HTML のタグを解釈せず文字として出す）、`linkify: true`、`typographer: false`、`breaks: false`。GitHub の表・取り消し線は markdown-it の既定の規則、タスクリストと見出しの id は自前の小さな規則で足す
- リンクの許可は markdown-it の既定の `validateLink`（`javascript:`・`vbscript:`・`file:`・画像でない `data:` を拒む）に任せる。画像は読み込まず、代替の文字の枠に置き換える
- プレビューの中ではスクリプトを動かさず、外部の資源を読み込まない。CSP は今のままにし、`script-src` に `'unsafe-inline'`・`'unsafe-eval'` を足さない。リンクを押したときの既定の動き（ページの移動）は画面で止める

## 却下した案
- marked: 描いた要素と元の行の対応が取れず、スクロールの位置を保てない
- unified / remark・rehype: 依存が多く重い。いま要る機能に対して大きすぎる
- HTML を許し DOMPurify で消毒する: 攻撃面が広がり、エージェントが書いた HTML がそのまま働く余地を作る。必要になれば、後から許す形に広げられる（逆は戻しにくい）
- 本体（Rust）の pulldown-cmark で描く: 打つたびに IPC の往復が要り、描き直しの間隔を守りにくい
- iframe の sandbox の中に描く: HTML を解釈しないので隔離の利点が小さく、スクロールの位置・連動・見出しへの移動が複雑になる

## 影響
- SPEC: `docs/spec/preview.md` の「描き方」「安全」「リンクと画像」、PREVIEW-006・PREVIEW-009・PREVIEW-010・PREVIEW-016
- パス: `src/preview/`・`package.json`・`src-tauri/tauri.conf.json`（CSP は変えない）
- HTML の埋め込み・数式・図（Mermaid など）を足すときは、この決定（HTML を解釈しない・スクリプトを動かさない）との関係を新しい ADR で決める
