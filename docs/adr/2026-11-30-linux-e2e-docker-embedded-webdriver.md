---
status: accepted
domain: cross
summary: Linux の本物のアプリの E2E は、Docker のイメージ（xvfb・openbox）の中で、macOS と同じ埋め込みの tauri-plugin-webdriver（127.0.0.1:4445）と同じテスト（src-tauri/tests/webdriver.rs）で流し、メニューのショートカットだけを xdotool で送る（tauri-driver・webkit2gtk-driver は使わない）
related: [docs/spec/app.md, Dockerfile, scripts/e2e-linux, src-tauri/tests/webdriver.rs, src-tauri/tests/support, src-tauri/src/language.rs, crates/with-editor-core/src/i18n.rs, Makefile, .github/workflows/ci.yml, README.md]
---

# Linux の E2E は Docker の中で、macOS と同じ埋め込みの WebDriver の口と同じテストで流す

## 背景
[2026-11-30-macos-e2e-embedded-webdriver-and-ax](2026-11-30-macos-e2e-embedded-webdriver-and-ax.md) は、macOS に WKWebView の WebDriver の実装がなく tauri-driver が使えないため、開発用のビルドに `tauri-plugin-webdriver` を埋め込んで本物のアプリの E2E を書いた。#156 で、Linux の self-hosted runner（Mac mini の Lima の VM。Docker が使える）でも本物のアプリの主な流れを確かめることにした。Linux には tauri-driver と webkit2gtk-driver（WebKitGTK の WebDriver）がある。`tauri-plugin-webdriver` の `=0.2.4` は WebKitGTK にも対応する。runner の VM は共有で、Tauri の開発用のライブラリを VM に入れない（[2026-11-30-ci-builds-tauri-crate-in-linux-docker](2026-11-30-ci-builds-tauri-crate-in-linux-docker.md)）。

## 決定
- Linux でも macOS と同じ埋め込みの WebDriver の口（`webdriver` の feature・デバッグのビルドだけ・`WITH_EDITOR_WEBDRIVER=1` のときだけ `127.0.0.1:4445`）を使う。macOS の ADR の「tauri-driver は使わない」は Linux でも保つ
- テストは `src-tauri/tests/webdriver.rs` を両方の OS で流す（`#![cfg(feature = "webdriver")]`）。OS で分けるのは、メニューのショートカットを送る道具（macOS はアクセシビリティの API のツール、Linux は `xdotool`。`tests/support/xdo.rs`）と、macOS の部品に頼る条件（APP-072）・Linux だけの条件（APP-143）だけ。CHAT-018 は `native_ui.rs` から `webdriver.rs` に移し、両方で流す。`native_ui.rs`（メニュー・シート・開く画面）は macOS だけ
- 道具はリポジトリの `Dockerfile`（Ubuntu 24.04・Rust の stable・Node 24・WebKitGTK 4.1・xvfb・openbox・xdotool・lsof・iproute2・日本語のフォント）に入れ、ソースはイメージに入れない。`scripts/e2e-linux/run.sh` がリポジトリを読み取りだけで渡し、コンテナの中で写してから画面と Tauri のクレートをビルドして流す（`make e2e-app-linux`・`make check-linux`）。ビルドの置き場はホストの `target/linux-e2e/`（CI は `WITH_EDITOR_LINUX_CACHE`）
- ウィンドウマネージャ（openbox）を動かし、出たウィンドウを前面にしてキーを受けさせる。キーは XTEST で送る（GTK は XSendEvent のキーを受けない）。メニューの `Cmd`（muda では GTK の META_MASK）を押せるよう、コンテナの中で `Meta_L` を Alt から外して Mod3 だけに置く
- テストは日本語の文言で要素を探すので、Linux の表示の言語はロケールの環境変数（`LANGUAGE`・`LC_ALL`・`LC_MESSAGES`・`LANG`）で決め、テストは `LANGUAGE=ja` を付けて起動する
- Linux は配らない（配る物は macOS のディスクイメージだけ）。macOS の部品に頼る機能は Linux で何もしないか Tauri の既定の動きにし、確かめない

## 却下した案
- tauri-driver＋webkit2gtk-driver（Issue の題名の案）: tauri-driver はセッションを作るたびにアプリを自分で起動する作りで、テストの補助（一時の `HOME`・設定ファイル・`WITH_EDITOR_OPEN`・ウィンドウの記録を置いてからの起動、4445 を使っているときの起動）を driver の capabilities を通して渡し直すことになる。macOS では使えないので、同じ条件のテストが OS ごとに二重になり、APP-142 の口の規則（環境変数のときだけ開く）も Linux だけ別の仕組みになる
- WebdriverIO（Node）で Linux の E2E を書く: macOS の ADR と同じ理由（補助を Node の側に二重に持つ）
- Linux の AT-SPI（アクセシビリティの API）でメニュー・ダイアログを操作する: GTK のメニューと Tauri の既定のダイアログは macOS の NSAlert・NSOpenPanel の確かめにならない。要るのはショートカットだけなので xdotool で足りる
- ウィンドウマネージャなしの xvfb: ウィンドウがキーのフォーカスを持たず、メニューのショートカットも WebView の入力も届かないことがある
- Linux のためにアプリに E2E 用の IPC のコマンド（チャットを開くなど）を足す: macOS の ADR と同じ理由（配るビルドと振る舞いが分かれる）

## 影響
- APP-143 と、Linux でも確かめる FILE-001・FILE-061（Ctrl+S の保存まで）・AGENT-001・CHAT-018・APP-038・APP-142
- `src-tauri/src/` の macOS の部品を使うコードは `#[cfg(target_os = "macos")]` で分け、macOS からだけ使う関数は Linux で `dead_code` を許す
- `tauri-plugin-webdriver` の版を上げるときは、macOS と Linux の両方で E2E を流して確かめる
