---
status: superseded
superseded_by: 2026-12-01-release-on-github-hosted-macos-with-repo-tap
domain: app
summary: リリースは macOS 本体の self-hosted runner で Tauri の CLI を直に使ってビルドし、タグと CHANGELOG の確かめと cask の中身はリポジトリの Rust のコマンド（with-editor-release）で作り、ディスクイメージの中のアプリを open -a で起動して確かめてから gh で GitHub Releases に上げ、cask は tap のリポジトリへの PR で更新する
related: [docs/spec/app.md, docs/release.md, .github/workflows/release.yml, crates/with-editor-core/src/release.rs, crates/with-editor-core/src/bin/with-editor-release.rs, scripts/release/check-dist.sh, src-tauri/tests/launch.rs, Makefile]
---

# リリースは自前の runner で Tauri の CLI と自前のコマンドで組み、確かめてから上げる

## 背景
`2026-11-30-distribute-to-others-unsigned` で、0.1 から GitHub Releases と Homebrew の自前の tap で、署名・公証なしで配ると決めた（人間の決定）。リポジトリは private で、CI は Mac mini の self-hosted runner だけ（GitHub のホストの macOS の runner は使っていない）。リリースの前に、タグ・3 か所の版・`CHANGELOG.md` の節を確かめ（APP-129〜APP-131）、ビルドしたアプリが起動して落ちないこと（APP-127）を確かめる必要がある。tap のリポジトリはまだなく、外に公開する物は人間が決める。

## 決定
- ワークフロー `.github/workflows/release.yml` は、タグ `v*` の push と、タグを入力にした `workflow_dispatch` で動き、macOS 本体の runner（`[self-hosted, with-editor-macos]`）で `npx tauri build --bundles app,dmg` を直に流す
- タグの確かめ・本文の切り出し・cask の中身は、`with-editor-core` の `release` モジュールと `with-editor-release` のコマンドに置く（受け入れテストで差し替えた版と `CHANGELOG.md` で確かめる）。ワークフローは結果の `prerelease=`・`draft=` で `gh release create` の引数を決めるだけにする
- リリースを作る前に、`scripts/release/check-dist.sh` でディスクイメージの中身（APP-128）・同梱のフック（MCP-096）・ディスクイメージの中のアプリの起動（APP-127）を確かめる。起動は `open -n -a {バンドル} --env HOME=...` で LaunchServices から行い、ファイルは `open` の引数で渡す（リリースのビルドには `WITH_EDITOR_OPEN` がない）
- 同じタグのリリースは、下書きも含めて API の一覧で探し、あれば失敗にする（`gh release create` は下書きとはぶつからない）
- 署名・公証の値は secrets にあるものだけを `$GITHUB_ENV` に渡す（空の値を渡さない）
- cask は、正式の版のときだけ、`HOMEBREW_TAP_TOKEN` があれば tap のリポジトリに PR を出し、なければジョブの概要に中身を出す（直に push しない）

## 却下した案
- `tauri-apps/tauri-action`: ビルドとリリースの作成を 1 つにまとめるため、作る前に起動の確かめを挟めない。GitHub のホストの runner を前提にした作りで、self-hosted の手元の toolchain と二重になる
- GitHub のホストの macOS の runner: private のリポジトリでは分単位で課金され、ほかの CI と runner がそろわない
- 確かめをシェル・jq・Python で書く: 受け入れテストを `cargo test` で書くこのリポジトリの形（`2026-11-28-acceptance-test-layers`）から外れ、TOML の版の読み取りや節の切り出しの境目をテストしにくい
- 起動の確かめを `make check-launch`（テスト用のデバッグのビルド）で済ませる: 配る物そのものでなく、`custom-protocol` やバンドルの中身の違いを見逃す
- cask を tap の main に直に push する: 外に公開する物が人の目を通らずに変わる。tap の書き込みの token も広くなる
- Intel の Mac・universal のバイナリも作る: 仮定（SPEC）。runner は Apple シリコンで、確かめられないものを配らない

## 影響
- APP-127〜APP-133、MCP-096。`docs/release.md` の手順
- リリースには runner の GUI のセッションが要る（APP-127）。ウィンドウの一覧が取れない runner では、CI の `launch` のジョブと同じくウィンドウの確かめだけを飛ばし、プロセスの生死と MCP の応答で判定する（`2026-11-30-launch-test-skips-window-check`）。起動の確かめのステップは `continue-on-error` にしない
- tap のリポジトリ `cocoiti/homebrew-tap` と `HOMEBREW_TAP_TOKEN` は人間が作る。リポジトリが private の間は、利用者は cask の URL からダウンロードできない
