# 開発の仕方

with-editor を開発する人向けの手順（ビルド・テスト・CI・リリース）。使う人は [README](../README.md)（[日本語](../README.ja.md)）とマニュアル（[English](manual/en/README.md)・[日本語](manual/ja/README.md)）を読む。

- 構成: Tauri。画面は TypeScript（CodeMirror 6・Yjs）、本体は Rust（yrs・rmcp）
- 企画: [`design/concept.md`](design/concept.md)
- 仕様: [`spec/`](spec/README.md)（領域ごとの今の仕様）。設計判断の記録: [`adr/`](adr/README.md)
- 英語が正で日本語は翻訳になるのは、README とマニュアルだけ。SPEC・ADR・この文書は日本語だけ

## 構成

| パス | 中身 |
|---|---|
| `src/` | 画面（素の TypeScript。枠組みは使わない）。Vite でビルドする |
| `src-tauri/` | デスクトップアプリ（Tauri 2）。ウィンドウ・IPC など Tauri に依存する部分だけ |
| `crates/with-editor-core/` | 本体のうち Tauri に依存しない部分（文書の操作・MCP サーバ）。Tauri なしでビルドとテストができる |
| `locales/` | 人に見せる文言の表（`ja.json`・`en.json`。同じキーを持つ）。画面（`src/i18n.ts`）と本体（`with_editor_core::i18n`）が同じキーで引く |
| `e2e/` | 画面の受け入れテスト（Playwright） |
| `docs/manual-tests/` | 自動化できない受け入れ条件を手で確かめる手順 |

人に見せる文言（メニュー・ダイアログ・帯・通知・画面の欄とボタン）はコードに直接書かず、`locales/` の表にキーを足して引く（`docs/spec/app.md` の「表示の言語」）。MCP がエージェントに返す文・ツールの説明・フックの応答とログは表に入れず、日本語のまま書く。

画面の枠組みは使わない（素の TypeScript）。画面はエディタ（CodeMirror 6）と小さな一覧だけなので、枠組みが要るほどの状態の管理がない（`docs/design/concept.md` の 7 章）。

## 開発

必要なもの: Node.js 22 以上、Rust（stable。`rust-toolchain.toml` が rustfmt と clippy を入れる）。

```sh
npm ci              # 依存をインストールする（make install でも同じ）
npm run tauri dev   # アプリを起動する（画面の開発サーバーは 1420 番）
make dev            # 開発用のビルド（WebDriver の口を持つ）で起動する
npm run tauri build # アプリ（配るビルド）をビルドする
```

### 開発用のビルドと配るビルドの分け方

デバッグのビルド（`make dev`・`npx tauri dev`・`make e2e-app`・`make e2e-app-linux`・`cargo build`。feature の有無に依らない）は開発用のビルドで、配るビルド（`npx tauri build`）と同じマシンで同時に動かしてもぶつからないよう、次の値だけが違う（`docs/spec/app.md` の「開発用のビルドと配るビルドの分け方」、`docs/adr/2026-12-01-dev-build-separate-identifier.md`）。

| 値 | 配るビルド | 開発用のビルド |
|---|---|---|
| アプリの ID | `local.with-editor.desktop` | `local.with-editor.desktop.dev` |
| アプリのデータのフォルダ（macOS） | `~/Library/Application Support/local.with-editor.desktop/` | `~/Library/Application Support/local.with-editor.desktop.dev/` |
| ポートの既定値 | `39217` | `39218` |
| アプリの名前 | `with-editor` | `with-editor Dev` |
| Claude Code に登録する名前 | `with-editor` | `with-editor-dev` |

- アプリの ID と名前は `src-tauri/tauri.dev.conf.json` にあり、デバッグのビルドのときだけ `src-tauri/build.rs` が `tauri.conf.json` に重ねる（`TAURI_CONFIG`）。`tauri.conf.json` は配るビルドの値のまま
- 開発用のビルドは、以前のデータのフォルダ（`local.with-editor.app`）からの引き継ぎをせず、配るビルドのフォルダも読まない。初めて起動するとポート `39218` と新しいトークンで設定ファイルを作るので、開始ウィンドウに出るコマンド（`claude mcp add --transport http with-editor-dev ...`）で Claude Code に別に登録する
- フックのスクリプト（`scripts/claude-code/pre-tool-use.sh`）は、環境変数がなければ配るビルドの設定ファイルを読む。開発用のビルドに問い合わせるときは、フックの `command` に `WITH_EDITOR_SETTINGS` を付ける:

  ```sh
  WITH_EDITOR_SETTINGS="$HOME/Library/Application Support/local.with-editor.desktop.dev/settings.json" /path/to/with-editor/scripts/claude-code/pre-tool-use.sh
  ```

### 開発用のビルドのテストの口

開発用のビルド（`webdriver` の feature を付けたデバッグのビルド。`make dev`・`make e2e-app`）は、環境変数 `WITH_EDITOR_WEBDRIVER=1` を付けて起動したときだけ、起動している間 `127.0.0.1:4445` で W3C WebDriver の口を持つ（`make e2e-app` のテストは付けて起動する。`make dev` では開かないので、手で使うときは `WITH_EDITOR_WEBDRIVER=1 make dev`。口には認証も Host・Origin の検査もなく、ブラウザの Web のページから DNS の rebinding で届きうるので、使い終わったら止める。`docs/spec/app.md` の「開発用のビルドのテストの口」）。feature を付けないデバッグのビルドと、配るビルド（`npx tauri build`）は持たない。リリースのビルドに feature を付けると `compile_error!` で止まる。

アプリのアイコンの元は `src-tauri/icons/icon.svg`。直したら `npx tauri icon src-tauri/icons/icon.svg` で各サイズの PNG と `icon.icns` を作り直し、`src-tauri/tauri.conf.json` の `bundle.icon` に挙げたものと `icon.png` をコミットする（macOS で使わない Windows・Android・iOS 向けのものは `src-tauri/icons/.gitignore` で外す。`docs/spec/app.md` の「アプリのアイコン」）。

ファイルはメニューの「ファイル」の「開く…」（Cmd+O）・「新規作成」（Cmd+N）か開始ウィンドウのボタンで開く。手の確かめでは、デバッグのビルドで `WITH_EDITOR_OPEN=<絶対パス> npm run tauri dev` とすると、起動のときにそのファイルの文書のウィンドウを開く。

Yjs と yrs の更新の互換のテストのデータ（`crates/with-editor-core/tests/fixtures/yjs-compat/`）は、`WITH_EDITOR_UPDATE_FIXTURES=1` を付けて `cargo test -p with-editor-core compat` と `npx vitest run src/document/compat.test.ts` を流すと書き直す。

## README の画像を撮り直す

README.md・README.ja.md の画像（`docs/images/` の `agent-edits`・`chat`・`table` のライトとダーク各 1 枚、計 6 枚）は、開発用のビルドの本物のアプリを `scripts/screenshots/capture.py` で撮ったものです。画面を変えて README の見た目と食い違ったら撮り直します。

```sh
npm run build
cargo build -p with-editor --features webdriver,tauri/custom-protocol
python3 scripts/screenshots/capture.py
```

- アプリは一時の `HOME`・見本の文書（`scripts/screenshots/notes.md`・`metrics.tsv`。個人の情報を入れない）・空いているポートで起動する。ウィンドウの大きさ・右の欄・チャットの欄は、`session.json` を書いて開き直す形で決める（`docs/spec/app.md` の「ウィンドウの復元」）。エージェントの操作は MCP の HTTP、撮影は WebDriver の口（`WITH_EDITOR_WEBDRIVER=1`、`127.0.0.1:4445`）の Take Screenshot で WebView の中身だけを撮り、`sips` で幅 1100px に縮める（1 枚 300KB 以内）
- ライトとダークは、起動の引数（ライトは `-NSRequiresAquaSystemAppearance YES`、ダークは `-AppleInterfaceStyle Dark`）でそのプロセスだけ外観を変える。macOS の外観の設定は変えないので、手元の作業を邪魔しない。言語は `-AppleLanguages (en-US)` で英語にする（日本語の README も同じ画像を使う）
- `4445` を別のアプリが使っているときは失敗する。macOS 専用（`sips` を使う）。画像は都度、撮り直した差分をそのままコミットする
- 開始ウィンドウの MCP の接続情報は、トークンが出るので撮らない

## Claude Code のフック

PreToolUse のフックのスクリプトは `scripts/claude-code/pre-tool-use.sh`。アプリのバンドルの `Contents/Resources/scripts/claude-code/pre-tool-use.sh` に同じものを同梱する（`src-tauri/tauri.conf.json` の `bundle.resources`）。利用者向けの設定の手順は マニュアルの [「Claude Code のフック」（`docs/manual/ja/claude-code-hook.md`）](manual/ja/claude-code-hook.md)、振る舞いは `docs/spec/mcp.md` の「Claude Code のフック」。

- ソースから動かすとき（`npm run tauri dev`）は、設定例の `command` をこのリポジトリの `scripts/claude-code/pre-tool-use.sh` の絶対パスに読み替え、`WITH_EDITOR_SETTINGS` に開発用のビルドの設定ファイルを渡す（上の「開発用のビルドと配るビルドの分け方」。渡さなければ配るビルドに問い合わせる）
- ビルドしたバンドルに同梱できているかは、`npx tauri build --debug --bundles app` のあとに `WITH_EDITOR_APP_BUNDLE="$PWD/target/debug/bundle/macos/with-editor.app" cargo test -p with-editor-core --test acceptance mcp_096` で確かめる（MCP-096。環境変数がなければバンドルの確かめは飛ばし、設定とマニュアルのフックのページだけを確かめる）

ターミナルから開くコマンド `wedt` は `scripts/cli/wedt`（POSIX sh）。アプリのバンドルの `Contents/Resources/bin/wedt` に同じものを同梱し（`bundle.resources`）、Homebrew の cask の `binary` で PATH に入れる。振る舞いは `docs/spec/app.md` の「コマンド（wedt）」、受け入れテストは `crates/with-editor-core/tests/acceptance/wedt.rs`（`open` を差し替えて引数を確かめる）。

エージェント向けのスキルは `scripts/skills/with-editor/SKILL.md`（英語）。バンドルの `Contents/Resources/skills/with-editor/SKILL.md` に同じものを同梱し、`wedt skill install`・`wedt skill uninstall` で Claude Code のスキルのフォルダに置く・消す。振る舞いは `docs/spec/app.md` の「エージェント向けのスキル」、受け入れテストは同じ `wedt.rs`（`HOME` を一時のフォルダにする）。本文に書くツール名は `docs/spec/mcp.md` のツールの表と突き合わせる（APP-182）ので、ツールの名前を変えたらスキルも直す。

## 版と CHANGELOG

- 版は [SemVer](https://semver.org/lang/ja/)。次の場所をそろえる（今は `0.1.0`）
  - `package.json` の `version`（`npm install --package-lock-only` で `package-lock.json` も合わせる）
  - `Cargo.toml` の `[workspace.package]` の `version`（`src-tauri/` と `crates/with-editor-core/` は `version.workspace = true` で引き継ぐ。`Cargo.lock` も合わせて更新する）
  - `src-tauri/tauri.conf.json` の `version`（アプリのバンドルの版。「with-editor について」に出る）
- 上げ方: 0.x の間は、機能を足すたびに minor を上げる（`0.1.0` → `0.2.0`）。直しだけなら patch（`0.1.1`）
- リリースは、`CHANGELOG.md` の `[Unreleased]` を `[0.1.0] - YYYY-MM-DD` の節にし、上の場所の版をそろえてコミットしてから、タグ `v0.1.0` を付ける。タグを push するとリリースのワークフロー（`.github/workflows/release.yml`）が GitHub Releases に上げ、Homebrew の cask を更新する。手順は [release.md](release.md)
- `CHANGELOG.md` は [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) の形。英語だけで書き（翻訳は置かない）、利用者の言葉で書き、PR の番号は書かない。見出しの形（`## [Unreleased]`・`### Added` など）は変えない（リリースの本文に切り出す。APP-129〜131）。利用者に関わる変更の PR では `[Unreleased]` に行を足す

## テスト

| コマンド | 中身 |
|---|---|
| `make check` | 下の全部（画面 → 本体 → 起動）。手元（macOS）で PR の前に流す |
| `make check-ci` | `make check` から Tauri のクレートを除いたもの。CI（Linux）の `check` のジョブが流す |
| `make check-linux` | Tauri のクレートを含めた Linux のビルド・lint・単体テスト（`cargo clippy --workspace --all-targets -- -D warnings`、`webdriver` の feature を付けた clippy、`cargo test -p with-editor --features webdriver`）を、リポジトリの `Dockerfile` のイメージの中で流す（`scripts/e2e-linux/run.sh check`）。macOS の部品を使うコードを `#[cfg(target_os = "macos")]` で分けたことを確かめる。Docker が要る（初回はイメージとビルドに時間がかかる）。ビルドの置き場は `target/linux-e2e/`（`WITH_EDITOR_LINUX_CACHE` で変えられる） |
| `npm run check` | 画面: Prettier（`format:check`）・型チェック（`tsc --noEmit`）・単体テスト（Vitest）・ビルド |
| `cargo fmt --all --check` | 本体: フォーマット |
| `cargo clippy --workspace --all-targets -- -D warnings` | 本体: lint |
| `cargo test --workspace` | 本体: 単体テストと MCP の受け入れテスト。SPEC の受け入れ条件の ID が領域の中で重ならず、テスト・手順・ADR が SPEC にある ID だけを指すことも確かめる（`crates/with-editor-core/tests/spec_ids.rs`） |
| `make check-launch` | 起動のテスト（APP-127、`src-tauri/tests/launch.rs`）。画面のビルド（`dist/`）を埋め込んだアプリを一時の `HOME` で 2 回起動し（ファイルなしと、`WITH_EDITOR_OPEN` で Markdown を開くとき）、10 秒たってもプロセスが動いていること・ウィンドウが出ていること・MCP の `list_documents` が成功することを確かめる（`cargo test -p with-editor --features tauri/custom-protocol --test launch -- --ignored --nocapture`）。ウィンドウの一覧が取れない環境（`CGWindowListCopyWindowInfo` が null）と `WITH_EDITOR_LAUNCH_NO_WINDOW_LIST=1` のときは、ウィンドウの確かめだけを飛ばして `::warning::` を出し、プロセスと MCP の応答で判定する。ウィンドウが前に出てキーを取るので `#[ignore]` にし、手元では `make check` の最後の段で流す。CI では GitHub がホストする macOS の runner（`macos-15`）の `launch` のジョブで流す（下の「CI」。`docs/adr/2026-11-30-file-drop-replace-webview-methods.md`） |
| `make dist` / `make check-dist` | 配る物: `make dist` はアプリのバンドルと DMG（`target/release/bundle/dmg/with-editor_{版}_aarch64.dmg`）をビルドする（`npx tauri build --bundles app,dmg`）。`make check-dist` はその DMG の中身（APP-128・APP-154・アイコンの APP-158・エージェント向けのスキルの APP-181）・同梱したフックのスクリプト（MCP-096）・DMG の中のアプリの起動（APP-127。`WITH_EDITOR_LAUNCH_APP` で `open -a` から起動し、ファイルは `open` の引数で渡す）を確かめる（`scripts/release/check-dist.sh`）。リリースのワークフローも同じものを流す（[release.md](release.md)） |
| `make proptest` | 同期の乱数のテスト（SYNC-016、`crates/with-editor-core/tests/acceptance/sync_property.rs`）を 5000 回ずつ回す（`PROPTEST_CASES=5000 cargo test -p with-editor-core --test acceptance sync_016`）。`cargo test` では各 64 回。回数は `PROPTEST_CASES` で変えられる。失敗の出力に出る種で `PROPTEST_RNG_SEED={種} PROPTEST_CASES={回数} cargo test -p with-editor-core --test acceptance sync_016` と流すと同じ場合を再現できる。失敗した入力は `tests/acceptance/proptest-regressions/sync_property.txt` に書かれ、次から先に流れる（コミットする） |
| `make e2e`（`npm run test:e2e`） | 画面の受け入れテスト（Playwright・Chromium）。ポートは `E2E_PORT`（既定 3100） |
| `make e2e-app` | 開発用のビルドの E2E（`src-tauri/tests/webdriver.rs`・`src-tauri/tests/native_ui.rs`）。画面のビルド（`dist/`）を埋め込んだ開発用のビルドを一時の `HOME` で起動し、WebDriver の口（`127.0.0.1:4445`）で画面を、MCP のクライアントでエージェントを、アクセシビリティの API の小さなツール（`src-tauri/tests/ax/with-editor-ax.swift`。初回に `swiftc` でビルドする）でメニュー・シート・開く画面・キーを操作する。`4445` を使い、ウィンドウを前に出すので 1 つずつ流す。先に `npm run build` を流しておく。`4445` を開発用のビルドのアプリが使っていると失敗する |
| `make e2e-app-linux` | Linux の開発用のビルドの E2E（`src-tauri/tests/webdriver.rs`。APP-143 と、FILE-001・FILE-061・AGENT-001・CHAT-018・APP-038・APP-142）。`Dockerfile` のイメージの中で画面と開発用のビルドを作り、xvfb の仮想の画面（ウィンドウマネージャは openbox）の中で一時の `HOME` で起動して、`make e2e-app` と同じ WebDriver の口（コンテナの中の `127.0.0.1:4445`）と MCP のクライアントで操作する。メニューのショートカット（Ctrl+S など）は `xdotool` で送る。メニュー・シート・開く画面を使う `native_ui.rs` は流さない。コンテナの中なので手元の `4445` とはぶつからない。`scripts/e2e-linux/run.sh shell` でビルドしたあとのコンテナに入れる |
| `make check-release-app` | 配るビルドに WebDriver の口がないこと（APP-141、`src-tauri/tests/release_build.rs`）。`npx tauri build --bundles app` で作った `with-editor.app` の依存（`cargo tree`）と実行ファイルに `tauri-plugin-webdriver` がなく、起動すると `4445` への接続が拒まれ、待ち受けが MCP のポートだけであることを確かめる。ほかの `.app` は `WITH_EDITOR_RELEASE_APP` で渡せる |
| `make fmt` | フォーマットを直す（Prettier と `cargo fmt`） |

Playwright のブラウザは初回に `npx playwright install chromium` でインストールする。

### 受け入れテスト

SPEC の受け入れ条件（`docs/spec/`）だけを根拠に書き、テストの名前に条件の ID を付ける。macOS では tauri-driver（WebDriver）が使えないので、本物のアプリを操作する E2E は、開発用のビルドに入れた WebDriver の口（`tauri-plugin-webdriver`）とアクセシビリティの API の組み合わせで書く（`docs/adr/2026-11-30-macos-e2e-embedded-webdriver-and-ax.md`）。Linux（Docker のイメージの中）でも同じ WebDriver の口と同じテストを流し、tauri-driver は使わない（`docs/adr/2026-11-30-linux-e2e-docker-embedded-webdriver.md`）。

1. **本体を MCP のクライアントから操作する**（中心）: `crates/with-editor-core/tests/acceptance/`。本体を 127.0.0.1 の空いているポートで起動し、rmcp のクライアントをエージェントの代わりにしてツールを呼び、結果を確かめる。領域ごとに 1 モジュールにし、関数の名前は ID で始める（例 `mcp_045_...`）。`cargo test` で流れる
2. **画面を Vite で起動し、IPC を模して確かめる**: `e2e/`。本体との IPC は `e2e/support/mock-ipc.ts` で模す。エディタだけを確かめるときは、IPC を使わない入口 `/e2e/fixtures/editor.html?name=a.md&content=...` を開く（`window.__editor` で文書の内容を読める。本番のビルドには入らない）。テストの名前は ID で始める（例 `APP-003: ...`）。`make e2e` で流れる
3. **アプリを起動して、落ちないことだけを確かめる**: `src-tauri/tests/launch.rs`（APP-127）。操作はせず、プロセスが動き続けることとウィンドウ・MCP の応答を見る。`make check-launch`（`make check` の段と、CI の `launch` のジョブ）で流れる
4. **本物のアプリを開発用のビルドで操作する**: `src-tauri/tests/webdriver.rs`（WebDriver の口だけで確かめられるもの）と `src-tauri/tests/native_ui.rs`（メニュー・メニューのショートカット・シート・開く画面・閉じるボタンを、アクセシビリティの API のツールで操作するもの）。補助は `src-tauri/tests/support/`。1 と 2 で確かめた条件のうち、本物のウィンドウ・WKWebView・ネイティブの部品を通して確かめたいものを選んで書く。アクセシビリティの許可（システム設定の「プライバシーとセキュリティ」の「アクセシビリティ」で、テストを流すターミナル・runner に与える）がないときは、`native_ui.rs` の各テストが理由と `::warning::` を出して飛ばす（`WITH_EDITOR_REQUIRE_AX=1` なら失敗）。`make e2e-app` で流れる。`webdriver.rs` は Linux でも `make e2e-app-linux` で流れる（メニューのショートカットは `xdotool`。`tests/support/xdo.rs`）。配るビルドに WebDriver の口がないことは `src-tauri/tests/release_build.rs`（`make check-release-app`）
5. **手で確かめる**: 日本語の IME・WKWebView に固有の表示など自動化できないものは `docs/manual-tests/` に手順を書く（書き方は `docs/manual-tests/README.md`）

## CI

`.github/workflows/ci.yml`。PR と main への push で流れる。どのジョブも GitHub がホストする runner（Linux は `ubuntu-latest`、macOS は `macos-15`）で動き、自前の runner には頼らない（APP-144、`docs/adr/2026-12-01-ci-on-github-hosted-runners.md`）。リポジトリを見た人が同じ runner で結果を確かめられる。

`check` のジョブ（`ubuntu-latest`）は `make check-ci` と `make e2e` を流す。runner には Tauri の開発用のライブラリを入れないので、このジョブでは Tauri のクレート（`src-tauri/`）をビルドしない。Playwright のブラウザは `--with-deps` で依存ライブラリと一緒に入れる。

別のジョブ（`linux-app`、`ubuntu-latest`）が、リポジトリの `Dockerfile` のイメージの中で Tauri のクレートを含めた Linux のビルド・lint・単体テスト（`make check-linux`）と、開発用のビルドの E2E（`make e2e-app-linux`）を流す。ビルドの置き場は `target/linux-e2e/` のままで、そのうち Cargo と npm の取り置きだけを Actions のキャッシュに置く。このジョブが落ちたら CI 全体を失敗にする。

もう 1 つのジョブ（`launch`）は、GitHub がホストする macOS（Apple シリコン）の runner（`macos-15`。GUI のセッションで動く）で、画面をビルドしてから起動のテスト（`make check-launch`、APP-127）を流す。アプリのウィンドウを出すので GUI のセッションが要る。アクセシビリティ・画面収録の許可は使わない（プロセスが動いているか・CoreGraphics のウィンドウの一覧の持ち主と層・MCP の応答だけを見る）。ウィンドウの一覧が取れない（`CGWindowListCopyWindowInfo` が null）ときは、ウィンドウの確かめだけを飛ばして `::warning::` を出し、プロセスの生死と MCP の応答で判定する（`docs/adr/2026-11-30-launch-test-skips-window-check.md`）。同じジョブで、開発用のビルドの E2E（`make e2e-app` から開く画面を使う APP-037・APP-072 を外した `make e2e-app-required`）と、配るビルドに WebDriver の口がないこと（`make check-release-app`）も流す。`native_ui.rs` のテストはアクセシビリティの許可を使うので、許可がないうちは `::warning::` を出して飛ばす。runner で許可が使えると確かめたら、リポジトリの変数（Actions の Variables）`WITH_EDITOR_REQUIRE_AX` を `1` にして必須にする。このジョブが落ちたら CI 全体を失敗にする。ただし開く画面を使う 2 件（`make e2e-app-open-panel`）は、`macos-15` で「フォルダへ移動」のシートが閉じず揺れるので、別の段で流して失敗を許す（`continue-on-error`）。Issue #172 で安定させ、3 回続けて通ったら必須に戻す。テストが落ちたときは、プロセスが動いているか・CGWindowList の数・セッションのロック・MCP の応答を出すので、アプリのせいか環境のせいかを見分けられる。

リリースは `.github/workflows/release.yml`（タグ `v*` の push か、タグを指定した手での実行）。`macos-15` の runner でアプリと DMG をビルドし、`make check-dist`（APP-128・APP-154・APP-158・APP-181・MCP-096・APP-127）を通してから GitHub Releases に上げる。手順は [release.md](release.md)。
