# 開発のコマンドの入口。`make check` で、手元（macOS）のテスト・lint・フォーマットの確かめを全部流す。
# CI（Linux）は Tauri のクレートを除いた `make check-ci` を流す（docs/adr/2026-11-28-ci-excludes-tauri-crate.md）。

CARGO_EXCLUDE_TAURI := --workspace --exclude with-editor

.PHONY: check check-ci check-web check-rust check-rust-ci check-launch e2e fmt install proptest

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
