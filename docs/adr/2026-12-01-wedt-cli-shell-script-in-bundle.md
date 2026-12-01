---
status: accepted
domain: app
summary: ターミナルから開くコマンドは名前を wedt にし、POSIX sh のスクリプト scripts/cli/wedt をバンドルの Contents/Resources/bin/wedt に同梱して、自分の実体の場所から決めたバンドルへ open -a でパスを渡すだけにする。PATH へは Homebrew の cask の binary で入れ、DMG のときは利用者がシンボリックリンクを作る（アプリのメニューからの入れ方・Rust の実行ファイル・本体への独自の IPC は作らない）
related: [docs/spec/app.md, scripts/cli/wedt, src-tauri/tauri.conf.json, crates/with-editor-core/src/release.rs, crates/with-editor-core/tests/acceptance/wedt.rs, scripts/release/check-dist.sh, docs/manual/ja/install.md, docs/manual/en/install.md]
---

# ターミナルのコマンド wedt はバンドルに同梱したシェルスクリプトで open -a に渡す

## 背景
#184 で、ターミナルから VS Code の `code` のようにファイル・フォルダを開くコマンドを足す。コマンドの名前は `wedt`（`with-editor` の名前のコマンドは作らない）で、アプリに同梱して cask の `binary` で PATH に入れることは人間が決めた（Issue のコメント、2026-12-01）。アプリはすでに `open -a` で渡したファイル・フォルダを開ける（files.md・folders.md）。フックのスクリプト（MCP-096）を `bundle.resources` で同梱する前例がある。

## 決定
- 中身は POSIX sh のスクリプト `scripts/cli/wedt` で、`bundle.resources` で `Contents/Resources/bin/wedt` にそのまま写す（実行の権限はリポジトリのファイルのものを引き継ぐ）
- スクリプトはシンボリックリンクを解いた自分の場所が `{名前}.app/Contents/Resources/bin` ならそのバンドルを、そうでなければ `with-editor` の名前を `open -a` に渡す。パスは字面で絶対パスにして 1 回の `open` に渡し、開けたかは待たない
- PATH へは cask の `binary "#{appdir}/with-editor.app/Contents/Resources/bin/wedt"` で入れる。DMG で入れた人にはマニュアルで `ln -s` の手順を示す
- 版は同梱しているバンドルの `Info.plist` を sed で読む（`plutil` に頼らず Linux の CI でも同じテストを流す）
- テストは PATH の先頭に引数を記録するだけの `open` を置いて、スクリプトが渡す引数と終了コードを確かめる（本物のアプリを起動しない）

## 却下した案
- Rust の実行ファイル（with-editor-core の bin）: ビルドと同梱の手間が増え、`open -a` に渡すだけの処理に見合わない。Tauri の `externalBin` はターゲットの名前付きのファイルを要する
- 本体の MCP のポートなどへ独自の要求を送って開かせる: 起動していないときの扱いと認証が要り、`open -a` で開く既存の経路（Apple Event）と振る舞いが分かれる
- アプリのメニューに「コマンドを PATH に入れる」を足す（VS Code の方式）: `/usr/local/bin` への書き込みに管理者の権限が要り、cask と入れ方が 2 つになる
- 実行ファイルの場所を固定（`/Applications/with-editor.app`）にする: アプリを別の場所に置いたときや複数の版を並べたときに、違うアプリを開く

## 影響
- APP-149〜APP-156、APP-128・APP-132（DMG と cask）
- `scripts/release/check-dist.sh` が DMG の中の `wedt`（APP-154）も確かめる
