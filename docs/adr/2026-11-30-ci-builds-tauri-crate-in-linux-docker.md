---
status: superseded
superseded_by: 2026-12-01-ci-on-github-hosted-runners
domain: cross
summary: Tauri に依存しないロジックを with-editor-core に分けることと、Linux の CI の check のジョブ（make check-ci）で Tauri のクレートを除くことは引き継ぎ、別のジョブ（linux-app）で Docker のイメージの中に Tauri のクレートを含めた lint・単体テストと本物のアプリの E2E を流し、落ちたら CI 全体を失敗にする
related: [Cargo.toml, crates/with-editor-core, src-tauri, Dockerfile, scripts/e2e-linux, Makefile, .github/workflows/ci.yml, README.md]
---

# Linux の CI で、Tauri のクレートを Docker のイメージの中でビルドして確かめる

## 背景
[2026-11-28-ci-excludes-tauri-crate](2026-11-28-ci-excludes-tauri-crate.md) は、Linux の runner の VM（Mac mini の Lima の VM。複数のリポジトリと共有）に WebKitGTK などの開発用のライブラリを入れないため、CI では Tauri のクレートを除き、Tauri のクレートは手元の macOS で確かめると決めた。その後、macOS 本体の runner の `launch` のジョブができ、#156 で Linux でも本物のアプリの E2E を流すことにした。VM には Docker がある（rootless）。Tauri のクレートは macOS の部品（objc2 など）を使い、Linux ではビルドできなかった。

## 決定
- クレートの分け方（`crates/with-editor-core` と `src-tauri`）と、`check` のジョブの `make check-ci`（`--workspace --exclude with-editor`）は変えない。VM にも Tauri の開発用のライブラリを入れない
- 新しいジョブ `linux-app`（同じ Linux の VM の runner）で、リポジトリの `Dockerfile` のイメージの中で `make check-linux`（Tauri のクレートを含めた `cargo clippy --workspace --all-targets -- -D warnings`、webdriver の feature を付けた clippy、`cargo test -p with-editor --features webdriver`）と `make e2e-app-linux`（[2026-11-30-linux-e2e-docker-embedded-webdriver](2026-11-30-linux-e2e-docker-embedded-webdriver.md)）を流す。`check` のジョブと分けるのは、初回のイメージとビルドに時間がかかり、画面と core の結果を先に出すため。落ちたら CI 全体を失敗にする（`launch` のジョブと同じ）
- そのため、macOS の部品を使うコードを `#[cfg(target_os = "macos")]` で分け、Linux でも Tauri のクレートがビルドでき、lint が通るようにする
- ビルドの置き場は、チェックアウトで消えない runner のホームの下（`WITH_EDITOR_LINUX_CACHE`）に置く

## 却下した案
- `check` のジョブで `apt-get install` するか、VM に Tauri の開発用のライブラリを常に入れて `make check-ci` から除外を外す: 前の ADR と同じ理由（共有の VM を変える・手順書の外）。Docker のイメージなら VM を変えずに済み、手元の macOS でも同じイメージで再現できる
- `check` のジョブ全体を Docker の中に移す: Playwright のブラウザの依存は VM に入っていて、今の `check` は速い。Tauri のクレートを含めた確かめだけを足せば足りる
- 前の ADR のまま Linux で Tauri のクレートをビルドしない: Linux の E2E が流せず、Tauri のクレートの lint が手元の macOS の `make check` だけになる

## 影響
- `.github/workflows/ci.yml` の `linux-app` のジョブ、`Makefile` の `check-linux`・`e2e-app-linux`、`README.md` の「テスト」「CI」
- `src-tauri/` のコードは、手元の `make check` に加えて CI の `linux-app` のジョブで Linux のビルドと lint を通す。macOS だけの部品は `cfg` で分ける
- `CLAUDE.md` の「CI は Linux で Tauri のクレートをビルドしない」は直す（product-owner が直す）
