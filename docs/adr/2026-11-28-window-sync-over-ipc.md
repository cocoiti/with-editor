---
status: superseded
superseded_by: 2026-11-29-tabs-address-documents-by-id
domain: sync
summary: ウィンドウと正本は y-protocols の sync のメッセージを 1 つずつ、画面→本体は IPC のコマンドの生のバイト列、本体→画面は Tauri の Channel で運び、送れなかったら SyncStep1 からつなぎ直す（送り直しの列は持たない）
related: [docs/spec/sync.md, crates/with-editor-core/src/sync.rs, src-tauri/src/commands/document.rs, src/document/sync.ts, src/document/backend.ts, package.json]
---

# ウィンドウと正本の同期は y-sync のメッセージを IPC のバイト列で運ぶ

## 背景
正本は本体の yrs、画面は Yjs の複製（[ADR](2026-11-28-crdt-yjs-yrs.md)）。両者を Tauri の IPC の上でつなぐ運び方と、送れなかったときの戻り方を決める必要があった。エージェントの編集はツールの結果を返す前に画面へ出したい（SYNC-008 の 0.5 秒）。人間の取り消しは出どころで分けるので、画面から届いた更新と本体の更新を出どころで見分けられる必要がある。

## 決定
- メッセージは y-protocols の sync の形（外側の種別のない SyncStep1・SyncStep2・Update）を 1 つの IPC に 1 つずつ。画面は `y-protocols`（と `lib0`）を依存に足して使い、本体は `yrs::sync::SyncMessage` を使う
- 画面→本体は IPC のコマンド `document_sync` の本文に生のバイト列（`InvokeBody::Raw`）、本体→画面は `document_sync_connect` で渡した Tauri の Channel に生のバイト列（`InvokeResponseBody::Raw`）。どの文書かはコマンドを呼んだウィンドウのラベルで決める
- 本体は画面から届いた更新を出どころ `human:{ラベル}` で入れ、`observe_update_v1` でそれ以外の更新をトランザクションの終わりに送る（送り返さない）。画面は本体からの更新を出どころ `with-editor:backend` で入れる
- 送れなかったときは、送れなかった更新の列を持たない。1 秒後に Channel を渡し直して SyncStep1 から同期をやり直し、差分は互いの状態ベクトルから出す。本体が読めないメッセージは文書に入れる前に捨て、画面に SyncStep1 を送る
- 同期のロジックは `with-editor-core`（`sync.rs`）に置き、Tauri のクレートは橋渡しだけにする

## 却下した案
- Tauri のイベント（`emit`）に数の配列の JSON で載せる: 全ウィンドウに配られ、バイト列が数倍の大きさの JSON になる。Channel は呼んだウィンドウだけに順を保って届く
- 本体にローカルの WebSocket を立てて y-websocket でつなぐ: ポートとトークンをもう 1 つ持つことになり、MCP の口とは別の外への境界が増える（複数台に広げるときに考える）
- 内容の全文を送り合う: 同時の変更が上書きされ、CRDT の収束と相対位置が使えない
- 送れなかった更新を画面で列にして送り直す: Yjs の `Doc` がすでに持っているものを二重に持つことになり、つなぎ直しの SyncStep2 で足りる
- y-sync の形を自前の lib0 の符号化で書く: y-protocols と同じものを書き直すだけで、yrs との互換を自分で保つことになる

## 影響
- `SYNC-001`〜`SYNC-011`、`EDIT-004`、`MCP-007` のウィンドウの側
- 互換は `crates/with-editor-core/tests/fixtures/yjs-compat/` の更新のバイト列を本体と画面の単体テストが読み合って確かめる
- awareness（エージェントのカーソル）を足すときは、同じ口に別の種類のメッセージを足す形になる
