---
status: accepted
domain: app
summary: MCP サーバは SO_REUSEADDR を付けずに 127.0.0.1 のポートへ bind し、ほかのプログラムが同じポートを 0.0.0.0 などで使っているときも「使われている」と判定する（TIME_WAIT で戻せないことがあるのは受け入れる）
related: [docs/spec/app.md, crates/with-editor-core/src/server.rs]
---

# MCP サーバは SO_REUSEADDR を付けずに bind する

## 背景
SPEC（`docs/spec/app.md`）は、ポートがほかのプログラムに使われているときに「ポート {ポート} はほかのプログラムが使っています」と出し、
起動のときは待ち受けずに、ポートの変更のときは元のポートのまま続けることを求める（APP-006・APP-016・APP-019）。

tokio の `TcpListener::bind` と Rust の標準の `TcpListener::bind` は、Unix では `SO_REUSEADDR` を付ける。
macOS（BSD）では、`SO_REUSEADDR` を付けたソケットは、ほかのプログラムが `0.0.0.0:{ポート}` で待ち受けていても
`127.0.0.1:{ポート}` に bind できてしまう。このときアプリは「待ち受け中」と出し、127.0.0.1 への接続はアプリに届き、
ほかのプログラムは 127.0.0.1 から届かなくなる。使われていることに気づけず、ほかのプログラムも壊す。

## 決定
- `tokio::net::TcpSocket` で `set_reuseaddr(false)` にしてから `127.0.0.1:{ポート}` に bind し、listen する
- bind のエラーが `AddrInUse` なら「ほかのプログラムが使っています」、それ以外は OS のエラーの文を理由にする

## 却下した案
- `SO_REUSEADDR` を付ける（tokio の既定）: 上のとおり、0.0.0.0 で待ち受けているほかのプログラムを見落とす
- bind のあとに 0.0.0.0 へも試しに bind して確かめる: 手順が増え、IPv6 の `[::]` など漏れが残る

## 影響
- `APP-006`・`APP-016`・`APP-017`・`APP-019`、`crates/with-editor-core/src/server.rs` の `bind`
- 閉じたばかりの接続が TIME_WAIT で残っているポートには、しばらく bind できないことがある（例: ポートを変えてすぐ元に戻す）。
  そのときも「ほかのプログラムが使っています」と出る。時間をおけば戻せる
