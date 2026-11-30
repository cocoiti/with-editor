---
status: accepted
domain: cross
summary: 開発用のビルドの WebDriver の口（127.0.0.1:4445）は、環境変数 WITH_EDITOR_WEBDRIVER=1 で起動したときだけ開く。口に認証も Host・Origin の検査もなく DNS の rebinding で Web のページから届くため、make dev の既定では開かず、E2E のテストが起動するときだけ付ける
related: [docs/spec/app.md, src-tauri/src/webdriver.rs, src-tauri/tests/support, src-tauri/tests/webdriver.rs, Makefile, README.md]
---

# 開発用のビルドの WebDriver の口を環境変数で開く

## 背景
- [2026-11-30-macos-e2e-embedded-webdriver-and-ax](2026-11-30-macos-e2e-embedded-webdriver-and-ax.md) は、`webdriver` の feature を付けたデバッグのビルドにだけ `tauri-plugin-webdriver`（`=0.2.4`）を入れ、`127.0.0.1:4445` で待ち受けると決めた。`make dev` も feature を付ける
- プラグインは axum のサーバを中で立て、認証も Host・Origin の検査もしない。外から層を足す口もない。開発者のマシンで開発用のビルドが動いている間、どのブラウザで開いた Web のページも、DNS の rebinding で `127.0.0.1:4445` を同じ origin として呼べ、`/session` と `/execute/sync` で WebView の中で任意のスクリプトを動かせる。そのスクリプトは Tauri の IPC で開いている文書を読み書きし、保存し、チャットを送れる
- MCP の待ち受けはこの攻撃を止めるためにトークンと Origin の規則を持つ（`docs/spec/mcp.md`）。WebDriver の口はその規則の外にある
- 配るビルドには口がない（APP-141）ので、影響を受けるのは開発者だけ

## 決定
- 開発用のビルドは、環境変数 `WITH_EDITOR_WEBDRIVER` が `1` のときだけプラグインを登録する。ないとき・`1` 以外のときは、feature を付けないデバッグのビルドと同じく口を持たない
- E2E のテストの補助（`src-tauri/tests/support/` の `App::start_binary`）が、起動するアプリにいつも `WITH_EDITOR_WEBDRIVER=1` を付ける。`make dev` は付けない。手で口を使うときは `WITH_EDITOR_WEBDRIVER=1 make dev` とし、開いている間は上のリスクがあることを README に書く
- 配るビルドの確かめ（APP-141）は、この環境変数を付けて起動しても口がないことを確かめる
- 口を開いたときのリスク（DNS の rebinding）は、テストが動く間と、開発者が明示して開いた間だけ受け入れる

## 却下した案
- 口の前に Host の検査（`127.0.0.1:<port>`・`localhost:<port>` だけ）を置く: プラグインは自分でポートを開くので、検査を挟むには別のポートで待ち受けさせて前に中継のサーバを立てることになる。プラグインの版を上げるたびに中継の作りを確かめる手間が増え、テストの補助のためにアプリに入る処理も大きくなる
- リスクを受け入れて既定で開いたままにする: `make dev` で毎日アプリを動かす開発者が、知らないうちにブラウザから文書を読み書きされうる。MCP の口だけを守っても意味が薄い
- feature を `make dev` から外す: 手で WebDriver を使って確かめたいときに別のビルドが要る。環境変数なら同じビルドのまま切り替えられる

## 影響
- `src-tauri/src/webdriver.rs` の `register`。`docs/spec/app.md` の「開発用のビルドのテストの口」と APP-142（環境変数なしで起動したときは 4445 が拒まれる）
- `make dev` で起動したアプリは 4445 を開かない。`make e2e-app` は変わらない（テストが付けて起動する）
