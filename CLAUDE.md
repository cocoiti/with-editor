# with-editor

人間がデスクトップアプリで編集している Markdown／テキストの文書を、AI エージェントが MCP のツール経由で同時に読み書きできるエディタ。アプリは Tauri で、画面は TypeScript（CodeMirror 6・Yjs）、本体は Rust（yrs・rmcp）。企画と方式の比較は `docs/design/concept.md`、使い方の入口は `README.md`（英語が正、日本語は `README.ja.md`）、開発の入口は `docs/development.md`。

## 仕様と設計判断

- 今どう振る舞うかは `docs/spec/`（領域ごとの SPEC）に書く。目次と受け入れ条件の ID の付け方は `docs/spec/README.md`
- Issue は SPEC の変更の依頼。振る舞いを変える PR では、SPEC と実装・テストを一緒に更新する
- 企画の未決の点（`docs/design/concept.md` の 9 章）は 2026-11-28 に人間がすべて決めた（ADR は `docs/adr/`）。SPEC に残る「仮定」は人間の確認が済んでいない細部。仮定を変える・確定させるときは、人間の確認を取ってから SPEC と ADR を直す
- 同時編集の仕組みはこのプロジェクト単独で持つ。兄弟プロジェクト（incident-management）とコードを共有しない（人間の決定）

### ADR（`docs/adr/`）

- 「なぜそうしたか」は `docs/adr/` の ADR に書く
- 読むときは `docs/adr/README.md` のドメインの一覧だけを見て、対象の SPEC の領域に当たるドメインと `cross` の目次（`docs/adr/index/<ドメイン>.md`）だけを開く。目次で「関連」（SPEC・パス）がいまの作業に合う行の ADR だけを開き、frontmatter と「決定」の節を先に読む。`index/inactive.md`（置き換え済み・廃止・取り下げ）は普段は読まない
- 書くのは、決定が済んでいて、半年後にその決定を変える人が当時の制約と却下した案を知る必要があるものだけ。書き方（frontmatter の `status`・`domain`・`summary`・`related`、ファイル名、本文の節）は `docs/adr/README.md`
- 承認済みの ADR に反する実装はしない。決定を変えるときは既存の ADR の本文を書き換えず、置き換える ADR を書き、古い ADR を `status: superseded` にして `superseded_by` を書く
- 目次は手で書かない。ADR を足す・`status` を変えたら `python3 ~/dotfiles/scripts/adr-index.py` を実行し、作り直した目次を同じ PR でコミットする（`--check` で目次が古いかを確かめられる）

## テスト

コマンドの一覧と受け入れテストの層の詳細は `docs/development.md` の「テスト」と「CI」。

- 入口: `make check`（手元の macOS で全部。最後の段で起動のテスト `make check-launch` がウィンドウを出す）
- Rust（本体）: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`
- TypeScript（画面）: `npm run check`（Prettier・`tsc --noEmit`・Vitest・ビルド）。単体テストは `src/**/*.test.ts` に、対象のファイルの隣に置く
- 画面の受け入れテスト: `make e2e`（Playwright。ポートは `E2E_PORT`、既定 3100）。CI の `check` のジョブでも流れる
- 本物のアプリの E2E: `make e2e-app`（macOS）・`make e2e-app-linux`（Docker）。配るビルドに開発用の口がないことは `make check-release-app`
- Tauri に依存しない判断のロジック（開き直す計画・起動の順・言語の選び方など）は `crates/with-editor-core/` に置き、受け入れテストは本番と同じ関数を呼ぶ。`src-tauri/` には Tauri に依存する部分だけを置き、macOS の部品を使うコードは `#[cfg(target_os = "macos")]` で分ける（Linux の CI でもビルドする）

CI（`.github/workflows/ci.yml`）のジョブ:

| ジョブ | runner | 流すもの |
|--------|--------|----------|
| `check` | `ubuntu-latest` | `make check-ci`（Tauri のクレートを除く）・`make e2e` |
| `linux-app` | `ubuntu-latest`（Docker） | `make check-linux`・`make e2e-app-linux` |
| `launch` | `macos-15`（GUI のセッション） | `make check-launch`・`make e2e-app`・`make check-release-app` |

どのジョブも GitHub がホストする runner で動かし、自前の runner には頼らない（APP-144）。リリースは `.github/workflows/release.yml`（タグの push、`macos-15`、手順は `docs/release.md`）。リリースを出すときは、プロジェクトのスキル `.claude/skills/release`（rc と正式の版の流れ）に従う。

受け入れテスト:

- 受け入れテストは SPEC の受け入れ条件だけを根拠に書き、テストの名前に条件の ID を付ける
- 本体は MCP のクライアントから操作する形（`crates/with-editor-core/tests/acceptance/`、`cargo test` で流れる）、画面は Vite で起動して IPC を模す形（`e2e/`）が中心。本物のウィンドウ・WKWebView・ネイティブの部品を通したいものだけを `src-tauri/tests/`（WebDriver の口とアクセシビリティの API）で書く
- Tauri のネイティブの機能（ドラッグとドロップ・メニュー・シート・WebView のクラスやメソッドの差し替えなど）が WebView と重なる箇所は、SPEC に仮定で残さず、実装の最初に実機で確かめる。IPC を模した e2e では実機の動きが出ない（#54・#150 の起動直後のクラッシュ）
- 自動化できない条件（IME・英語の環境の表示など）は `docs/manual-tests/` に手で確かめる手順を残す
- テスト専用の口（WebDriver の口など）を足すときは、配るビルドに入らないことをテストで確かめ、待ち受けの範囲と安全面（認証・Host の確かめの有無）を ADR に書く。CSP などの設定を変えたら、それを書いている SPEC も grep して直す（#157）
- runner の許可（画面収録・アクセシビリティ）がない間は、確かめを `::warning::` で飛ばし、プロセスと MCP の応答など取れるもので判定する。許可がそろったら必須にする

時間・監視・非同期に頼るテスト:

- 実時間の sleep・固定の timeout・本物の監視に頼らない。Rust は時計（`clock.rs` の `ManualClock`）と監視の通知を差し替え、テストから順番を決める。e2e は `page.clock` か、画面が終えた条件（`expect.poll`・印）を待つ。模した本体（`e2e/support/`）の送りはすべて await する。CodeMirror は `forceParsing` や測り直しの完了を待ってから確かめる
- macOS 専用のショートカットは `Meta+` で押す（`ControlOrMeta` は Linux の CI で Ctrl になる）
- 時機で落ちるテストの再現は、CI の再実行か `~/dotfiles/scripts/with-test-lock.sh 2 --` を付けた少ない回数で行い、手元で負荷をかけない。直しの完了条件は「CI が 3 回続けて通る」
- 共通の時間（通知の表示時間など）を変えるときは、e2e 全体をその値で grep して決め打ちを直す
- 日付・時刻を決め打ちしない（今日から計算するか、時計を固定する）。SPEC の受け入れ条件の具体値（版 `0.1.0` など）は例なので、処理とテストはタグ・設定から読む（#155）
- 仮想画面・テストで立ち上げたウィンドウはキーにならず、`requestAnimationFrame` も動かないことがある。カーソルやスクロールは DOM を直に動かさず、キー操作で動かして確かめる。Linux の Xvfb は `-noreset` を付ける（付けないとキー配置の変更が戻る。#156・#157）

## 参照されるものを変えるとき

ほかの箇所から参照されているものは、変える前に参照を grep で洗い出し、同じ PR で直す。

- ツールの結果の形・共有の型（例: `DocumentSummary` は `list_documents` とチャットの `openDocuments` の両方）は `docs/spec/` 全体を名前で grep し、ほかの領域も直す。画面とエージェントの両方に出る値（無題の文書の表示名など）は、どちらの言語の表に属するかを SPEC で決める
- ADR を置き換えたら、古い ADR のファイル名で `docs/spec/`・`docs/design/`・コードのコメントを grep してリンクを新しい ADR に向け直す（承認済みの ADR の本文の古いリンクは直さない）
- アプリのデータのフォルダなどのパスは、アプリの外で決め打ちしている読み手（`scripts/claude-code/pre-tool-use.sh`・README・`docs/manual/`・`docs/manual-tests/`）も grep する
- Issue の本文とコメントが食い違うときは、新しいコメントの人間の決定を優先する

## マージ

設定は `.claude/workflow.json`（`phase: "mvp"`、`autoMerge: true`）。

- 初期開発中（未リリース）なので、Issue の PR はテスト・レビューを通ったら自動でマージしてよい
