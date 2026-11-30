# 開発のコマンドの入口。`make check` で、手元（macOS）のテスト・lint・フォーマットの確かめを全部流す。
# CI（Linux）は Tauri のクレートを除いた `make check-ci` を流す（docs/adr/2026-11-28-ci-excludes-tauri-crate.md）。

CARGO_EXCLUDE_TAURI := --workspace --exclude with-editor
# アプリの版（package.json。Cargo.toml・src-tauri/tauri.conf.json とそろえる。docs/release.md）
VERSION = $(shell node -p "require('./package.json').version")
DMG = target/release/bundle/dmg/with-editor_$(VERSION)_aarch64.dmg

.PHONY: check check-ci check-web check-rust check-rust-ci check-launch dist check-dist e2e fmt install proptest

## 依存を入れる
install:
	npm ci

## 手元で全部を確かめる（画面 → 本体 → 起動の順。Tauri のクレートは画面のビルド dist/ を埋め込む）
check: check-web check-rust check-launch

## CI で全部を確かめる（Tauri のクレートを除く）
check-ci: check-web check-rust-ci

## 画面: フォーマット・型チェック・単体テスト・ビルド
check-web:
	npm run check

## 本体: フォーマット・lint・テスト（単体テストと MCP の受け入れテスト）
check-rust:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace

check-rust-ci:
	cargo fmt --all --check
	cargo clippy $(CARGO_EXCLUDE_TAURI) --all-targets -- -D warnings
	cargo test $(CARGO_EXCLUDE_TAURI)

## 起動のテスト（APP-127。src-tauri/tests/launch.rs）。手元の macOS だけで流す（ウィンドウを出してキーにする）。
## アプリを 2 回起動して 10 秒ずつ待つ。画面のビルド（dist/）を埋め込むため tauri/custom-protocol を付け、check-web のあとに流す。
## ウィンドウの確かめを飛ばしたときの ::warning:: を CI のログに出すため --nocapture で流す
## （WITH_EDITOR_LAUNCH_NO_WINDOW_LIST=1 で、ウィンドウの一覧が取れない環境の経路を手元で通せる）
check-launch:
	cargo test -p with-editor --features tauri/custom-protocol --test launch -- --ignored --test-threads=1 --nocapture

## 配る物（アプリのバンドルとディスクイメージ）をビルドする（docs/release.md）。CI=true で、ディスクイメージの
## アイコンの並びを Finder の AppleScript で決める段を飛ばす（リリースのワークフローと同じ）
dist:
	CI=true npx tauri build --bundles app,dmg

## ビルドしたディスクイメージを確かめる（APP-128・MCP-096・APP-127 をディスクイメージの中のアプリで。ウィンドウを出す）
check-dist:
	scripts/release/check-dist.sh $(DMG)

## 画面の受け入れテスト（Playwright。E2E_PORT で待ち受けのポートを変えられる。既定 3100）
e2e:
	npm run test:e2e

## 同期の乱数のテスト（SYNC-016）を手元で多く回す（CI の `cargo test` は各 64 回）。種は PROPTEST_RNG_SEED で決められる
proptest:
	PROPTEST_CASES=5000 cargo test -p with-editor-core --test acceptance sync_016

## フォーマットを直す
fmt:
	npm run format
	cargo fmt --all
