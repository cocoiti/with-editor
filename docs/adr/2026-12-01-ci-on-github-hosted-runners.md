---
status: accepted
domain: cross
summary: CI は GitHub がホストする runner だけで動かし（check・linux-app は ubuntu-latest、launch は macos-15。file-drop-replace-webview-methods が決めた launch の self-hosted runner もこれで変える）、Tauri のクレートを除く check と Docker のイメージの中で Tauri のクレートを確かめる linux-app の分け方は引き継ぎ、キャッシュは Rust（rust-cache）・npm（setup-node）と linux-app の Cargo・npm の取り置きだけにする
related: [docs/adr/2026-11-30-file-drop-replace-webview-methods.md, docs/adr/2026-11-30-macos-e2e-embedded-webdriver-and-ax.md, docs/spec/app.md, .github/workflows/ci.yml, scripts/e2e-linux/run.sh, Makefile, Dockerfile, crates/with-editor-core, src-tauri, README.md, CLAUDE.md]
---

# CI を GitHub がホストする runner に移す

## 背景
[2026-11-30-ci-builds-tauri-crate-in-linux-docker](2026-11-30-ci-builds-tauri-crate-in-linux-docker.md) は、private のリポジトリのため Mac mini の self-hosted runner（Lima の VM と macOS 本体）で CI を流す前提で、Linux の VM を変えずに Tauri のクレートを Docker の中で確かめると決めた。#170 で、リポジトリを public にしてほかの人が CI の結果を見て PR を出せるようにし、Mac mini を空けることにした（人間の決定、2026-12-01）。public のリポジトリでは GitHub がホストする標準の runner は課金されない。`launch` のジョブの runner は、[2026-11-30-file-drop-replace-webview-methods](2026-11-30-file-drop-replace-webview-methods.md) の「決定」が Mac mini の macOS 本体の self-hosted runner（`[self-hosted, with-editor-macos]`）と決めていた。その ADR のドロップの決定は変わらないので、ADR 全体を置き換えず（`superseded` にするとドロップの決定まで無効になる）、runner の部分だけをこの ADR の「決定」で変える。

## 決定
- `.github/workflows/ci.yml` のどのジョブも、GitHub がホストする runner で動かす。`check`・`linux-app` は `ubuntu-latest`、`launch` は `macos-15`（Apple シリコン、GUI のセッション）。self-hosted のラベルは使わない（APP-144）
- [2026-11-30-file-drop-replace-webview-methods](2026-11-30-file-drop-replace-webview-methods.md) の「決定」の、起動のテスト（`src-tauri/tests/launch.rs`）を CI の `launch` のジョブで流すことは引き継ぎ、そのジョブの runner を Mac mini の macOS 本体の self-hosted runner（`[self-hosted, with-editor-macos]`）から `macos-15` に変える。[2026-11-30-macos-e2e-embedded-webdriver-and-ax](2026-11-30-macos-e2e-embedded-webdriver-and-ax.md) の本物のアプリの E2E を流す `launch` のジョブも同じく `macos-15` で動かす。両 ADR のほかの決定は変えない
- 引き継ぐ: Tauri に依存しないロジックを `with-editor-core` に分けること、`check` の `make check-ci` で Tauri のクレートを除くこと、`linux-app` でリポジトリの `Dockerfile` のイメージの中で `make check-linux`・`make e2e-app-linux` を流し、落ちたら CI 全体を失敗にすること、macOS の部品を `#[cfg(target_os = "macos")]` で分けること。runner には Tauri の開発用のライブラリを入れない
- `check` は Playwright のブラウザを `--with-deps` で依存ライブラリと一緒に入れる
- キャッシュ: Rust は `Swatinem/rust-cache`、npm は `actions/setup-node` の `cache: npm`（`check`・`launch`）。`linux-app` はビルドの置き場（`target/linux-e2e/`）のうち、Cargo の registry・git と npm の取り置き（ダウンロードしたもの）だけを `actions/cache` に `Cargo.lock`・`package-lock.json` の hash で置く
- `scripts/e2e-linux/run.sh` から、rootless の Docker のソケットを探す処理（self-hosted の VM のため）を外す
- `timeout-minutes` は、ホストの runner（Linux 4 コア、macOS 3 コア）で Tauri のビルドを最初から作る時間を見込み、`check` 40・`linux-app` 90・`launch` 75 にする（CI で測って詰める）

## 却下した案
- self-hosted の runner のまま public にする: fork の PR が自前のマシンでコードを動かせる。Mac mini を空けられない
- `linux-app` の `target/linux-e2e/` 全体（target・node_modules）をキャッシュする: Tauri のデバッグのビルドが 2 通りあって大きく、リポジトリのキャッシュの上限（10GB）でほかのジョブの取り置きを押し出す。まず取り置きだけにし、時間を測ってから決める
- Docker のイメージを buildx の GitHub Actions のキャッシュに置く: apt の入れ直しの数分のために仕組みが増える。時間を測ってから決める
- `macos-latest`: 版が勝手に変わり、ウィンドウ・アクセシビリティの振る舞いが黙って変わる。SPEC で `macos-15` に固定した

## 影響
- APP-144・APP-127・APP-141・APP-143。`.github/workflows/ci.yml`・`scripts/e2e-linux/run.sh`・`README.md` の「CI」・`CLAUDE.md` の CI のジョブの表
- ホストの macOS の runner でウィンドウの一覧・アクセシビリティの許可が使えるかは、CI で確かめる。使えなければ [2026-11-30-launch-test-skips-window-check](2026-11-30-launch-test-skips-window-check.md) のとおり `::warning::` で飛ばす。使えれば変数 `WITH_EDITOR_REQUIRE_AX` を `1` にする
- リポジトリが private の間は、ホストの runner のジョブは予算の上限で始まらない
