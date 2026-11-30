# with-editor

MCP サーバと人間が同時編集できるエディタ。人間がデスクトップアプリ（macOS）で開いている Markdown／テキスト／CSV・TSV のファイルを、AI エージェント（Claude Code など）が MCP のツールで同時に読み書きできる。エージェントの編集は誰が書いたか分かる形で現れ、1 件ずつ取り消せる。

- 構成: Tauri。画面は TypeScript（CodeMirror 6・Yjs）、本体は Rust（yrs・rmcp）
- 企画: `docs/design/concept.md`
- 仕様: `docs/spec/`（領域ごとの今の仕様）。設計判断の記録: `docs/adr/`

## 構成

| パス | 中身 |
|---|---|
| `src/` | 画面（素の TypeScript。枠組みは使わない）。Vite でビルドする |
| `src-tauri/` | デスクトップアプリ（Tauri 2）。ウィンドウ・IPC など Tauri に依存する部分だけ |
| `crates/with-editor-core/` | 本体のうち Tauri に依存しない部分（文書の操作・MCP サーバ）。Tauri なしでビルドとテストができる |
| `e2e/` | 画面の受け入れテスト（Playwright） |
| `docs/manual-tests/` | 自動化できない受け入れ条件を手で確かめる手順 |

画面の枠組みは使わない（素の TypeScript）。画面はエディタ（CodeMirror 6）と小さな一覧だけなので、枠組みが要るほどの状態の管理がない（`docs/design/concept.md` の 7 章）。

## 開発

必要なもの: Node.js 22 以上、Rust（stable。`rust-toolchain.toml` が rustfmt と clippy を入れる）。

```sh
npm ci              # 依存を入れる（make install でも同じ）
npm run tauri dev   # アプリを起動する（画面の開発サーバーは 1420 番）
npm run tauri build # アプリをビルドする
```

ファイルはメニューの「ファイル」の「開く…」（Cmd+O）・「新規作成」（Cmd+N）か開始ウィンドウのボタンで開く。手の確かめでは、デバッグのビルドで `WITH_EDITOR_OPEN=<絶対パス> npm run tauri dev` とすると、起動のときにそのファイルの文書のウィンドウを開く。

Yjs と yrs の更新の互換のテストのデータ（`crates/with-editor-core/tests/fixtures/yjs-compat/`）は、`WITH_EDITOR_UPDATE_FIXTURES=1` を付けて `cargo test -p with-editor-core compat` と `npx vitest run src/document/compat.test.ts` を流すと書き直す。

## Claude Code のフック

Claude Code は MCP の with-editor のツールがあっても、`Edit`・`Write` でディスクのファイルを直接書き換えることがある。PreToolUse のフックに `scripts/claude-code/pre-tool-use.sh` を入れると、アプリで開いている文書への `Edit`・`Write`・`MultiEdit`・`NotebookEdit` を止め、MCP のツール（`read_document`・`replace_text` など）を使うよう理由を返す（`docs/spec/mcp.md` の「Claude Code のフック」）。

- アプリの MCP サーバの登録（接続情報のウィンドウに出る `claude mcp add --transport http with-editor ...` のコマンド）と合わせて使う。フックだけ入れても、Claude Code は止められたあとに使う MCP のツールを持たない
- 設定はプロジェクトの `.claude/settings.json` か `~/.claude/settings.json`（すべてのプロジェクト）に書く。`/path/to/with-editor` は、このリポジトリを置いた場所の絶対パスに読み替える

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Edit|Write|MultiEdit|NotebookEdit",
        "hooks": [
          {
            "type": "command",
            "command": "/path/to/with-editor/scripts/claude-code/pre-tool-use.sh",
            "timeout": 5
          }
        ]
      }
    ]
  }
}
```

- スクリプトは設定ファイル（`~/Library/Application Support/local.with-editor.desktop/settings.json`。そこになく以前の版の `local.with-editor.app/settings.json` があればそちら。環境変数 `WITH_EDITOR_SETTINGS` で替えられる）からポートとトークンを読み、本体の `POST /hooks/claude-code/pre-tool-use` に問い合わせる。POSIX sh と macOS に標準で入っている `cat`・`curl`・`sed` だけを使う。問い合わせずに終わるときも、標準入力を最後まで読んでから終了コード 0 で終わる
- アプリが起動していない・つながらない・設定ファイルが読めないときは止めない（何も出さずに終了コード 0）。トークンを作り直しても、スクリプトは毎回設定ファイルを読むので設定し直さなくてよい

## テスト

| コマンド | 中身 |
|---|---|
| `make check` | 下の全部（画面 → 本体 → 起動）。手元（macOS）で PR の前に流す |
| `make check-ci` | `make check` から Tauri のクレートを除いたもの。CI（Linux）が流す |
| `npm run check` | 画面: Prettier（`format:check`）・型チェック（`tsc --noEmit`）・単体テスト（Vitest）・ビルド |
| `cargo fmt --all --check` | 本体: フォーマット |
| `cargo clippy --workspace --all-targets -- -D warnings` | 本体: lint |
| `cargo test --workspace` | 本体: 単体テストと MCP の受け入れテスト。SPEC の受け入れ条件の ID が領域の中で重ならず、テスト・手順・ADR が SPEC にある ID だけを指すことも確かめる（`crates/with-editor-core/tests/spec_ids.rs`） |
| `make check-launch` | 起動のテスト（APP-127、`src-tauri/tests/launch.rs`）。画面のビルド（`dist/`）を埋め込んだアプリを一時の `HOME` で 2 回起動し（ファイルなしと、`WITH_EDITOR_OPEN` で Markdown を開くとき）、10 秒たってもプロセスが動いていること・ウィンドウが出ていること・MCP の `list_documents` が成功することを確かめる（`cargo test -p with-editor --features tauri/custom-protocol --test launch -- --ignored`）。ウィンドウが前に出てキーを取るので `#[ignore]` にし、手元では `make check` の最後の段で流す。CI では Mac mini の macOS 本体の runner の `launch` のジョブで流す（下の「CI」。`docs/adr/2026-11-30-file-drop-replace-webview-methods.md`） |
| `make proptest` | 同期の乱数のテスト（SYNC-016、`crates/with-editor-core/tests/acceptance/sync_property.rs`）を 5000 回ずつ回す（`PROPTEST_CASES=5000 cargo test -p with-editor-core --test acceptance sync_016`）。`cargo test` では各 64 回。回数は `PROPTEST_CASES` で変えられる。失敗の出力に出る種で `PROPTEST_RNG_SEED={種} PROPTEST_CASES={回数} cargo test -p with-editor-core --test acceptance sync_016` と流すと同じ場合を再現できる。失敗した入力は `tests/acceptance/proptest-regressions/sync_property.txt` に書かれ、次から先に流れる（コミットする） |
| `make e2e`（`npm run test:e2e`） | 画面の受け入れテスト（Playwright・Chromium）。ポートは `E2E_PORT`（既定 3100） |
| `make fmt` | フォーマットを直す（Prettier と `cargo fmt`） |

Playwright のブラウザは初回に `npx playwright install chromium` で入れる。

### 受け入れテスト

SPEC の受け入れ条件（`docs/spec/`）だけを根拠に書き、テストの名前に条件の ID を付ける。macOS では tauri-driver（WebDriver）が使えないので、アプリを起動して操作する E2E は書かない。

1. **本体を MCP のクライアントから操作する**（中心）: `crates/with-editor-core/tests/acceptance/`。本体を 127.0.0.1 の空いているポートで起動し、rmcp のクライアントをエージェントの代わりにしてツールを呼び、結果を確かめる。領域ごとに 1 モジュールにし、関数の名前は ID で始める（例 `mcp_045_...`）。`cargo test` で流れる
2. **画面を Vite で起動し、IPC を模して確かめる**: `e2e/`。本体との IPC は `e2e/support/mock-ipc.ts` で模す。エディタだけを確かめるときは、IPC を使わない入口 `/e2e/fixtures/editor.html?name=a.md&content=...` を開く（`window.__editor` で文書の内容を読める。本番のビルドには入らない）。テストの名前は ID で始める（例 `APP-003: ...`）。`make e2e` で流れる
3. **アプリを起動して、落ちないことだけを確かめる**: `src-tauri/tests/launch.rs`（APP-127）。操作はせず、プロセスが動き続けることとウィンドウ・MCP の応答を見る。`make check-launch`（`make check` の段と、CI の `launch` のジョブ）で流れる
4. **手で確かめる**: 日本語の IME・WKWebView に固有の表示など自動化できないものは `docs/manual-tests/` に手順を書く（書き方は `docs/manual-tests/README.md`）

## CI

`.github/workflows/ci.yml`。PR と main への push で、Mac mini の self-hosted runner（`[self-hosted, linux, mac-mini]`、Lima の VM の Ubuntu・arm64）で `make check-ci` と `make e2e` を流す。Linux なので、このジョブ（`check`）では Tauri のクレート（`src-tauri/`）をビルドしない。Tauri のクレートは手元の `make check` で確かめる。

もう 1 つのジョブ（`launch`）は、Mac mini の macOS 本体の self-hosted runner（`[self-hosted, with-editor-macos]`、ログインしたユーザーの GUI のセッションで動く）で、画面をビルドしてから起動のテスト（`make check-launch`、APP-127）を流す。アプリのウィンドウを出すので GUI のセッションが要る。アクセシビリティ・画面収録の許可は使わない（プロセスが動いているか・CoreGraphics のウィンドウの一覧の持ち主と層・MCP の応答だけを見る）。当面は `continue-on-error: true` で、落ちても CI 全体は失敗にしない（runner の GUI の設定（自動ログイン・画面のロックとスリープを止める・画面収録の許可）が済むまで。済んで続けて 3 回通ったら外す）。テストが落ちたときは、プロセスが動いているか・CGWindowList の数・セッションのロック・MCP の応答を出すので、アプリのせいか環境のせいかを見分けられる。
