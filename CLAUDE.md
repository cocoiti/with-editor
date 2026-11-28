# with-editor

人間がデスクトップアプリで編集している Markdown／テキストの文書を、AI エージェントが MCP のツール経由で同時に読み書きできるエディタ。アプリは Tauri で、画面は TypeScript（CodeMirror 6・Yjs）、本体は Rust（yrs・rmcp）。企画と方式の比較は `docs/design/concept.md`、開発の入口は `README.md`。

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

コマンドの一覧と受け入れテストの方法の詳細は `README.md` の「テスト」。

- 入口: `make check`（手元の macOS で全部）。CI は `make check-ci`（Tauri のクレートを除く）
- Rust（本体）: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`
- TypeScript（画面）: `npm run check`（Prettier・`tsc --noEmit`・Vitest・ビルド）。単体テストは `src/**/*.test.ts` に、対象のファイルの隣に置く
- 画面の受け入れテスト: `make e2e`（Playwright。ポートは `E2E_PORT`、既定 3100）
- Tauri に依存しないロジックは `crates/with-editor-core/` に置き、`src-tauri/` には Tauri に依存する部分だけを置く（CI は Linux で Tauri のクレートをビルドしない）

受け入れテスト:

- 受け入れテストは SPEC の受け入れ条件だけを根拠に書き、テストの名前に条件の ID を付ける
- macOS では tauri-driver（WebDriver）が使えないため、受け入れテストは本体を MCP のクライアントから操作する形を中心にする（`crates/with-editor-core/tests/acceptance/`、`cargo test` で流れる）。画面は Vite で起動して IPC を模し、Playwright で確かめる（`e2e/`）
- 自動化できない条件（IME など）は `docs/manual-tests/` に手で確かめる手順を残す
- CI は Mac mini の self-hosted runner（private リポジトリ、`.github/workflows/ci.yml`）

## マージ

設定は `.claude/workflow.json`（`phase: "mvp"`、`autoMerge: true`）。

- 初期開発中（未リリース）なので、Issue の PR はテスト・レビューを通ったら自動でマージしてよい
