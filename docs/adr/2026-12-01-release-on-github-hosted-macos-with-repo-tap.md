---
status: superseded
superseded_by: 2026-12-01-rc-tags-public-prerelease-with-rc-cask
domain: app
summary: リリースは GitHub がホストする macos-15 の runner でキャッシュを使わずに Tauri の CLI を直に使ってビルドし、タグと CHANGELOG の確かめと cask の中身はリポジトリの Rust のコマンド（with-editor-release）で作り、ディスクイメージの中のアプリを open -a で起動して確かめてから gh で GitHub Releases に上げる。tap は with-editor のリポジトリ自体にし、正式の版の cask（Casks/with-editor.rb）は GITHUB_TOKEN で main に直接コミットして push する
related: [docs/spec/app.md, docs/release.md, .github/workflows/release.yml, crates/with-editor-core/src/release.rs, crates/with-editor-core/src/bin/with-editor-release.rs, scripts/release/check-dist.sh, src-tauri/tests/launch.rs, Makefile, docs/manual/ja/install.md, docs/manual/en/install.md]
---

# リリースは GitHub のホストの macOS の runner で組み、cask はこのリポジトリに置く

## 背景
[2026-11-30-release-workflow-self-hosted-macos](2026-11-30-release-workflow-self-hosted-macos.md) は、private のリポジトリのため Mac mini の macOS 本体の self-hosted runner でリリースし、cask は別の tap のリポジトリ（`cocoiti/homebrew-tap`）に `HOMEBREW_TAP_TOKEN` で PR を出すと決めた。#170 で、リポジトリを public にし、CI とリリースを GitHub がホストする runner に移すことにした。あわせて、別の tap のリポジトリは作らず with-editor のリポジトリ自体を tap にし、cask は `GITHUB_TOKEN` で更新すると決めた（どちらも人間の決定、2026-12-01）。main にブランチの保護はない。

## 決定
- `.github/workflows/release.yml` は、タグ `v*` の push と、タグを入力にした `workflow_dispatch` で動き、`macos-15` の runner で `npx tauri build --bundles app,dmg` を直に流す。配る物は Actions のキャッシュ（ほかのジョブが書いた target などの取り置き）を使わずにビルドする
- 引き継ぐ: タグの確かめ・本文の切り出し・cask の中身は `with-editor-release` のコマンドに置く。リリースを作る前に `scripts/release/check-dist.sh` でディスクイメージの中身・同梱のフック・中のアプリの起動（`open -n -a`）を確かめ、このステップを `continue-on-error` にしない。同じタグのリリースは下書きも含めて探し、あれば失敗にする。署名・公証の値は secrets にあるものだけを渡す
- tap はこのリポジトリ（`brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor`）。cask は `Casks/with-editor.rb` に置く
- 正式の版のときだけ、リリースを作ったあとに、main の最新に `Casks/with-editor.rb` を書いたコミットを作り、`GITHUB_TOKEN`（`permissions: contents: write`）で main に push する。push が先に進んだ main とぶつかったら、取り込み直して 1 回だけやり直す。中身が同じならコミットしない。失敗したらジョブの概要に cask の中身を出して失敗で終える（リリースは残す）

## 却下した案
- 別の tap のリポジトリ（`cocoiti/homebrew-tap`）と `HOMEBREW_TAP_TOKEN`: リポジトリと token を人が作って更新し続ける手間がかかり、token の権限も別に管理することになる
- cask を PR で更新する: 正式の版のリリースのたびに人がマージする手間が増える。cask の中身はリリースのディスクイメージの sha256 から機械的に決まる
- `tauri-apps/tauri-action`: ビルドとリリースの作成を 1 つにまとめるため、作る前に起動の確かめを挟めない
- リリースのビルドで rust-cache を使う: ほかのジョブが書いた取り置きが配る物に混ざる。リリースは時々なので、最初から作る時間（`timeout-minutes` 90）を受け入れる
- `macos-latest`: 版が勝手に変わり、配る物のビルドの環境が黙って変わる

## 影響
- APP-127〜APP-133・APP-144、MCP-096。`docs/release.md`・マニュアルの「入れ方」の `brew` のコマンド
- 起動の確かめ（APP-127）は runner の GUI のセッションで動く。ウィンドウの一覧が取れなければ [2026-11-30-launch-test-skips-window-check](2026-11-30-launch-test-skips-window-check.md) のとおり `::warning::` で飛ばす
- cask の URL のディスクイメージは、リポジトリが public になってからダウンロードできる。最初の正式の版のリリースまで `Casks/with-editor.rb` はない
