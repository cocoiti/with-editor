# 開発のコマンドの入口。`make check` で、手元（macOS）のテスト・lint・フォーマットの確かめを全部流す。
# CI（Linux）は Tauri のクレートを除いた `make check-ci` を流し、別のジョブで Tauri のクレートを含めた確かめと本物のアプリの
# E2E を Docker のイメージ（Dockerfile）の中で流す（`make check-linux`・`make e2e-app-linux`。
# docs/adr/2026-12-01-ci-on-github-hosted-runners.md）。

CARGO_EXCLUDE_TAURI := --workspace --exclude with-editor
# アプリの版（package.json。Cargo.toml・src-tauri/tauri.conf.json とそろえる。docs/release.md）
VERSION = $(shell node -p "require('./package.json').version")
DMG = target/release/bundle/dmg/with-editor_$(VERSION)_aarch64.dmg

.PHONY: check check-ci check-web check-rust check-rust-ci check-launch check-release-app check-linux dev dist check-dist e2e e2e-app e2e-app-required e2e-app-open-panel e2e-app-linux fmt install proptest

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

## 本体: フォーマット・lint・テスト（単体テストと MCP の受け入れテスト）。開発用のビルドの WebDriver の口
## （webdriver の feature）を付けたときのコードと E2E のテストも lint し、その単体テストを流す
check-rust:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo clippy -p with-editor --all-targets --features webdriver -- -D warnings
	cargo test --workspace
	cargo test -p with-editor --features webdriver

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

## 配る物（アプリのバンドルと DMG）をビルドする（docs/release.md）。CI=true で、DMG の
## アイコンの並びを Finder の AppleScript で決める段を飛ばす（リリースのワークフローと同じ）
dist:
	CI=true npx tauri build --bundles app,dmg

## ビルドした DMG を確かめる（APP-128・MCP-096・APP-127 を DMG の中のアプリで。ウィンドウを出す）
check-dist:
	scripts/release/check-dist.sh $(DMG)

## 開発用のビルドの E2E（src-tauri/tests/webdriver.rs・native_ui.rs）。本物のアプリを一時の HOME で起動し、開発用のビルド
## だけが持つ WebDriver の口（127.0.0.1:4445。テストが WITH_EDITOR_WEBDRIVER=1 を付けて起動する）とアクセシビリティの API のツール（src-tauri/tests/ax/）で操作する。
## アクセシビリティの許可がなければ native_ui.rs のテストは ::warning:: を出して飛ばす（WITH_EDITOR_REQUIRE_AX=1 なら失敗）。
## 4445 を使い、ウィンドウを前に出すので 1 つずつ流す。画面のビルド（dist/）を埋め込むため check-web のあとに流す
## （docs/adr/2026-11-30-macos-e2e-embedded-webdriver-and-ax.md）
E2E_APP_TEST = cargo test -p with-editor --features webdriver,tauri/custom-protocol
E2E_APP_ARGS = --ignored --test-threads=1 --nocapture
## 開く画面（NSOpenPanel）を使う native_ui.rs のテスト（APP-037・APP-072）。macOS 15 のホストの runner で「フォルダへ移動」の
## シートが閉じず揺れるので、CI では別の段で流して失敗を許す（Issue #172 で安定させ、3 回続けて通ったら外す）
OPEN_PANEL_TESTS = app_037_cmd_o_opens_b_md_as_tab_in_same_window app_072_cmd_q_with_keep_windows_writes_session_json_and_relaunch_restores

e2e-app:
	$(E2E_APP_TEST) --test webdriver --test native_ui --test dev_build -- $(E2E_APP_ARGS)

## CI の launch のジョブの必須の段: e2e-app から開く画面を使う 2 件を外したもの
e2e-app-required:
	$(E2E_APP_TEST) --test webdriver --test native_ui --test dev_build -- $(E2E_APP_ARGS) $(addprefix --skip ,$(OPEN_PANEL_TESTS))

## CI の launch のジョブの任意の段: 開く画面を使う 2 件だけ（--exact で名前が同じものだけ）
e2e-app-open-panel:
	$(E2E_APP_TEST) --test native_ui -- $(E2E_APP_ARGS) --exact $(OPEN_PANEL_TESTS)

## Linux の Docker のイメージ（Dockerfile。初回に docker build する）の中で、Tauri のクレートを含めて lint と単体テストを流す
## （macOS の部品を #[cfg(target_os = "macos")] で分けたことを確かめる。`cargo clippy --workspace --all-targets -- -D warnings`
## と webdriver の feature を付けたもの・`cargo test -p with-editor --features webdriver`）。ビルドの置き場は target/linux-e2e/
## （WITH_EDITOR_LINUX_CACHE で変えられる。scripts/e2e-linux/run.sh）
check-linux:
	scripts/e2e-linux/run.sh check

## Linux の開発用のビルドの E2E（src-tauri/tests/webdriver.rs。APP-143 ほか）。Docker のイメージの中で画面をビルドし、
## 開発用のビルドを xvfb の仮想の画面（ウィンドウマネージャは openbox）の中で一時の HOME で起動して、macOS の make e2e-app
## と同じ WebDriver の口（127.0.0.1:4445。コンテナの中）と MCP のクライアントで操作する。メニューのショートカットは xdotool で
## 送る。メニュー・シート・開く画面を使う tests/native_ui.rs は流さない（docs/adr/2026-11-30-linux-e2e-docker-embedded-webdriver.md）
e2e-app-linux:
	scripts/e2e-linux/run.sh e2e

## 配るビルドに WebDriver の口がないこと（APP-141。src-tauri/tests/release_build.rs）。npx tauri build で with-editor.app を
## 作り、依存に tauri-plugin-webdriver が入っていないことを cargo tree で確かめてから、その .app を起動して確かめる
## （APP-168・APP-169 はどちらも配るビルドを 39217 で起動するので、1 本ずつ流す）
check-release-app:
	npx tauri build --bundles app
	@if cargo tree -p with-editor -e normal,build --features tauri/custom-protocol --prefix none | grep -q '^tauri-plugin-webdriver '; then \
		echo "配るビルドの依存に tauri-plugin-webdriver が入っている"; exit 1; fi
	cargo test -p with-editor --test release_build -- --ignored --test-threads=1 --nocapture

## アプリを開発用のビルドで起動する（画面の開発サーバーは 1420 番）。WebDriver の口は WITH_EDITOR_WEBDRIVER=1 を
## 付けたときだけ開く（WITH_EDITOR_WEBDRIVER=1 make dev。docs/adr/2026-11-30-webdriver-port-opt-in-env.md）
dev:
	npx tauri dev --features webdriver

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
