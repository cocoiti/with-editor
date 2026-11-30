---
status: superseded
superseded_by: 2026-11-30-ci-builds-tauri-crate-in-linux-docker
domain: cross
summary: 本体のうち Tauri に依存しないロジックを with-editor-core のクレートに分け、Linux の CI では Tauri のクレートを除いてビルド・テストする（Tauri のクレートは手元の macOS で確かめる）
related: [Cargo.toml, crates/with-editor-core, src-tauri, Makefile, .github/workflows/ci.yml]
---

# Tauri に依存しないロジックを別のクレートに分け、CI では Tauri のクレートを除く

## 背景
CI は private リポジトリのため Mac mini の self-hosted runner で動かすが、runner は Mac mini の上の Lima の VM（Ubuntu・arm64）で、macOS ではない。対象 OS は macOS だけ（`docs/spec/app.md`）。Linux で Tauri のクレートをビルドするには webkit2gtk・libsoup などの開発用ライブラリが要る。runner の VM は複数のリポジトリと共有する前提で、入れるものは手順書（`~/dotfiles/docs/runbooks/mac-mini-test-runner.md`）で決まっている。

## 決定
- Cargo のワークスペースを 2 つのクレートにする: `crates/with-editor-core`（Tauri に依存しない本体: 文書の操作・MCP サーバなど）と `src-tauri`（パッケージ名 `with-editor`。ウィンドウ・IPC など Tauri に依存する部分だけ）
- CI（`make check-ci`）は `--workspace --exclude with-editor` で fmt・clippy・test を流す。Tauri のクレートは手元（macOS）の `make check` で確かめる
- 受け入れテストの中心（MCP のクライアントからの操作）は `with-editor-core` に置くので、CI で流れる

## 却下した案
- ワークフローで webkit2gtk などを `apt-get install` して全部を CI でビルドする: self-hosted runner で毎回 sudo を使い共有の VM を変えることになり、手順書の外の変更になる。しかも Linux の WebKitGTK でのビルドは対象の macOS（WKWebView）のビルドの確かめにならない
- runner の VM に Tauri の開発用ライブラリを常に入れておく: 手順書と人間の作業を増やす割に、上と同じく macOS の確かめにならない
- クレートを分けずに 1 つの Tauri のクレートにする: CI で本体のロジックを一切テストできなくなる

## 影響
- Tauri に依存するコードは `src-tauri/` に閉じ、ロジックは `crates/with-editor-core/` に置く。`src-tauri/` のコードは CI でビルドされないので、PR の前に手元で `make check` を流す
- macOS の runner を用意したら、CI で `make check` を流す形に戻せる（このとき ADR を置き換える）
