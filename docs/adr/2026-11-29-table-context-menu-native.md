---
status: accepted
domain: table
summary: 表の行の番号・列の見出しのメニューは、画面が項目（ID・名前・押せるか・前の区切り）を決めてコマンド table_context_menu で本体に渡し、本体が macOS の標準のコンテキストメニューを出して、選ばれた項目の ID を前にある文書のウィンドウにイベント table-context-menu で送り返す（HTML で描くメニューと、@tauri-apps/api/menu を画面から使うことは却下）
related: [docs/spec/table.md, src/table/context-menu.ts, src/table/grid.ts, src/document/tab.ts, src/document/window.ts, src-tauri/src/commands/table.rs, src-tauri/src/menu.rs]
---

# 表の行・列のメニューは本体が OS のコンテキストメニューで出し、選ばれた項目をイベントで返す

## 背景
表の行の番号・列の見出しを右クリック（Control+クリック）したら、macOS の標準のコンテキストメニューに行・列の挿入と削除を出す（`docs/spec/table.md` の「行・列の挿入と削除」）。項目の並び・押せるか・選んだあとの操作は、画面が持つ表（テキストから読んだもの）と選んでいるセルで決まる。メニューを閉じただけ（Esc・外を押す）なら何もしない。画面の受け入れテストは Vite で起動して IPC を模した Playwright で行うので（`docs/adr/2026-11-28-acceptance-test-layers.md`）、メニューの境目は模しやすい形にしたい。

## 決定
- 画面（`src/table/context-menu.ts`）が項目を決め、コマンド `table_context_menu`（引数 `items`: `{ id, label, enabled, separatorBefore }` の配列）で本体に渡す。項目の ID は、メニューを出すたびに増やす番号と操作の名前（`3:insert-row-below` など）にする
- 本体（`src-tauri/src/commands/table.rs`）はその項目で `Menu` を作り、呼んだウィンドウのポインタの位置に出す。項目の ID にはアプリのメニューと区別する頭 `table-context:` を付ける
- 選ばれたら、アプリのメニューの処理（`src-tauri/src/menu.rs` の `handle_menu_event`）が頭を外し、前にある文書のウィンドウにイベント `table-context-menu`（`{ id }`）を送る。画面は選んでいるタブの表に渡し、最後に出したメニューの番号と合うときだけ操作する
- 閉じただけのときは何も送らない。画面も待たない

## 却下した案
- HTML でメニューを描く: SPEC の「macOS の標準のコンテキストメニュー」にならず、キーの操作・見た目・画面の外へのはみ出しを自前で合わせる必要がある
- 画面から `@tauri-apps/api/menu` でメニューを作って出す: 権限（`core:menu`）を足す必要があり、項目ごとのリソースと Channel のやりとりを Playwright で模すのが難しい。コマンド 1 つとイベント 1 つなら、模すのは応答 1 つとイベントの送り直しで済む
- コマンドの戻り値で選ばれた項目を返す: メニューの選択のイベントは、メニューを閉じたあとに本体のイベントループで届くため、閉じただけかを戻り値で決めるには順序の仮定が要る。閉じただけなら何もしないので、イベントで返せば待つ必要がない

## 影響
- SPEC: `docs/spec/table.md` の「行・列の挿入と削除」、TABLE-031〜TABLE-035
- パス: `src/table/context-menu.ts`・`src/table/grid.ts`・`src/document/tab.ts`・`src/document/window.ts`・`src-tauri/src/commands/table.rs`・`src-tauri/src/menu.rs`
- E2E では `table_context_menu` の呼び出し（`window.__IPC_CALLS__`）で項目を確かめ、イベント `table-context-menu` を送って選んだことにする。OS のメニューそのものは `docs/manual-tests/table.md` で確かめる
