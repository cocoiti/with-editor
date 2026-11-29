---
status: accepted
domain: app
summary: 下端の欄の文字コードの要素のポップアップは、画面（WebView）が HTML の menu（項目は menuitemradio）で要素の上に描き、選んだ文字コードはコマンド document_reopen で本体に頼む。アプリのメニューの「文字コードを指定して開き直す」は本体のチェックの項目のサブメニューにする
related: [docs/spec/app.md, docs/spec/files.md, src/document/encoding.ts, src/document/tab.ts, src/document/backend.ts, src-tauri/src/commands/document.rs, src-tauri/src/menu.rs, src-tauri/src/tabs.rs]
---

# 下端の欄の文字コードのポップアップは画面が HTML で描く

## 背景
- 下端の欄の右端の文字コードの要素を押すと、メニューの「文字コードを指定して開き直す」と同じ一覧を「要素の上に」出す（APP-070）。下端の欄はウィンドウの最下段にある
- 表の行・列のメニューは、SPEC が macOS の標準のコンテキストメニューを求めるので、本体の `popup_menu` で出している（2026-11-29-table-context-menu-native）
- 一覧の順・区切り・✓ は E2E（Playwright。IPC を模す）で確かめたい

## 決定
- 画面の `src/document/encoding.ts` が、要素の上に右端をそろえて `role="menu"` のポップアップを描く。項目は `menuitemradio`（今の文字コードに `aria-checked=true` と ✓）、区切りは `separator`。上下の矢印・Home・End で選び直し、Return・Space で選び、Esc・Tab・ほかの場所を押すと選ばずに閉じる
- 選んだら画面はコマンド `document_reopen`（`documentId`・`encoding` は文字コードの名前）を呼ぶだけで、確かめのシート・読み直し・知らせは本体が決める（メニューから選んだときと同じ手順）
- アプリのメニューの「文字コードを指定して開き直す」は、本体のサブメニュー（項目は `CheckMenuItem`、ID は `reopen-encoding:{名前}`）にし、前にある文書のウィンドウの選んでいるタブの文書の保存の状態から ✓ と押せるかを決める
- 一覧は本体（`Charset::REOPEN_CHOICES`）と画面（`REOPEN_ENCODINGS`）の両方に持ち、それぞれの単体テストで SPEC の順を確かめる

## 却下した案
- 本体の `popup_menu_at` で NSMenu を出す: NSMenu は指した点を左上にして下に開くので、ウィンドウが画面の中ほどにあると要素の下（ウィンドウの外）に出る。上に出すにはメニューの高さを見積もる必要がある。SPEC は標準のメニューを求めていない
- 一覧を本体からコマンドで受け取る: ✓ の付け方は画面が持つ文書の文字コードで決まり、往復が 1 つ増えるだけ

## 影響
- SPEC: `docs/spec/app.md` の「ウィンドウ」の下端の欄・APP-070・APP-071、`docs/spec/files.md` の「開き直す」の「入口と一覧」・FILE-148
- パス: `src/document/encoding.ts`・`src/document/tab.ts`・`src/document/backend.ts`・`src/app/style.css`・`src-tauri/src/commands/document.rs`・`src-tauri/src/menu.rs`・`src-tauri/src/tabs.rs`
- E2E ではポップアップを DOM で、選んだことを `document_reopen` の呼び出しで確かめる。アプリのメニューのサブメニューは `docs/manual-tests/files.md` で確かめる
