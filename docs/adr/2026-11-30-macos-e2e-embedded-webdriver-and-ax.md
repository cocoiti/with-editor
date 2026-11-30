---
status: accepted
domain: cross
summary: 受け入れテストは MCP のクライアントの cargo test・IPC を模した Playwright・手の手順の 3 層を引き継ぎ、本物のアプリの E2E を、webdriver の feature を付けたデバッグのビルドにだけ入れる tauri-plugin-webdriver（127.0.0.1:4445）と、Swift の小さなアクセシビリティの API のツールの組み合わせで足す（Appium Mac2・XCUITest・tauri-driver は使わない）
related: [docs/spec/app.md, crates/with-editor-core/tests/acceptance, e2e, docs/manual-tests, src-tauri/Cargo.toml, src-tauri/src/lib.rs, src-tauri/src/webdriver.rs, src-tauri/tests/webdriver.rs, src-tauri/tests/native_ui.rs, src-tauri/tests/release_build.rs, src-tauri/tests/support, src-tauri/tests/ax/with-editor-ax.swift, Makefile, .github/workflows/ci.yml]
---

# 本物のアプリの E2E を、開発用のビルドの WebDriver の口とアクセシビリティの API で足す

## 背景
`2026-11-28-acceptance-test-layers` は、macOS では tauri-driver が使えないため、アプリを起動した E2E を書かず、本体を MCP のクライアントから・画面を IPC を模した Playwright（Chromium）から確かめると決めた。模した IPC と Chromium では、本物の WKWebView・本体との IPC・ネイティブのメニューとシートを通した不具合（#150 の起動のクラッシュなど）を捕まえられない。Mac mini の macOS 本体の runner（`with-editor-macos`）ができ、GUI のセッションでアプリを動かせるようになった。runner のアクセシビリティ・画面収録の許可は人間の設定待ち。

## 決定
- 前の ADR の 3 層（`crates/with-editor-core/tests/acceptance/` の MCP のクライアントの `cargo test`・`e2e/` の IPC を模した Playwright（Chromium だけ）・`docs/manual-tests/` の手順）とテストの名前に ID を付ける決まりは引き継ぐ
- 4 層目として、本物のアプリを開発用のビルドで起動する E2E を `src-tauri/tests/` の `cargo test`（`#[ignore]`、`make e2e-app`）に書く。画面は `tauri-plugin-webdriver`（W3C WebDriver の口。アプリの中で 127.0.0.1:4445 を待ち受ける）で、エージェントは rmcp のクライアントで、WebDriver の口では触れないメニュー・キーのショートカット・シート・NSOpenPanel・閉じるボタンは Swift の小さなツール（`src-tauri/tests/ax/with-editor-ax.swift`。AXUIElement と CGEvent）で操作する
- プラグインは Cargo の feature `webdriver` の optional の依存にし、コードは `cfg(all(feature = "webdriver", debug_assertions))` でだけ組み込む。リリースのビルドで feature を付けると `compile_error!` で止める。`cfg(debug_assertions)` の target の依存は Cargo が支えない（リリースでも入る）ので使わない。配るビルドに入らないことは `make check-release-app`（`cargo tree` と、`npx tauri build` の .app を起動して 4445 が拒まれ、待ち受けが MCP だけ。APP-134）で確かめる
- 4445 が使えないときはプラグインを登録せずに起動を続ける（プラグインは待ち受けに失敗すると自分のスレッドで panic する）
- アクセシビリティの許可がないときは、ツールを使うテストが理由と `::warning::` を出して飛ばす。許可を与えたら CI の変数 `WITH_EDITOR_REQUIRE_AX=1` で必須にする（`2026-11-30-launch-test-skips-window-check` と同じ考え方）。WebDriver の口だけのテストは許可が要らないので、いつも必須
- 版は `=0.2.4` に固定する。プラグインは WKWebView の UI の delegate を差し替える（JavaScript の alert・confirm と `<input type=file>` の扱いが変わる）ので、上げるときは E2E を流して確かめる。画面はどちらも使わない

## 却下した案
- tauri-driver: macOS の WebDriver の実装（WKWebView 用の driver）がなく動かない
- Appium の Mac2 ドライバ: Appium のサーバ（Node）・ドライバ・WebDriverAgentMac の束を runner に入れて保つ手間が大きく、WebView の中は AX の木でしか見えず CodeMirror の中身・CSS を確かめにくい。アクセシビリティの許可も要る
- XCUITest: Xcode のプロジェクトの UI テストの target が要り、.app をテストの束として作り直すことになる。Rust の `cargo test` と MCP のクライアントから外れ、WebView の中は同じく AX の木だけ
- プラグインを既定の feature にする・`cfg(debug_assertions)` の target の依存にする: 配るビルドの依存に残る
- WebdriverIO（Node）で E2E を書く: WebDriver の口は同じだが、アプリの起動・一時の HOME・エージェントの rmcp のクライアント・アクセシビリティのツールの呼び出しを `cargo test` の補助（`src-tauri/tests/support/`）とまとめられず、Node の側に同じ仕組みを二重に持つことになる。W3C WebDriver の HTTP は数本の呼び出しで足りるので `reqwest` で直に呼ぶ
- アプリに E2E 用の IPC のコマンド（メニューを押す・ファイルを開く）を足す: 配るビルドと振る舞いが分かれ、本物のメニュー・パネルを確かめられない

## 影響
- APP-134・APP-135 と、E2E で確かめる APP-037・APP-038・APP-072・FILE-001・FILE-061・FILE-064・FILE-085・AGENT-001・CHAT-018。APP-127 は同じ macOS のジョブで流す
- `src-tauri` に `tauri-plugin-webdriver`（feature のときだけ）と dev-dependencies の `reqwest` が入る。テストの補助は `src-tauri/tests/support/`
- CI の macOS のジョブ（`launch`）が `make e2e-app` と `make check-release-app` も流す。Linux のジョブは変わらない
