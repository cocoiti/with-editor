---
status: accepted
domain: app
summary: エージェント向けのスキルは 1 つの SKILL.md（英語）をバンドルの Contents/Resources/skills/with-editor/ に同梱し、wedt の最初の引数がちょうど skill のときだけサブコマンドとして扱って Claude Code のスキルのフォルダに写す（リンクにしない）。skill という名前のファイルは wedt -- skill か 2 つ目以降で開く。オプション・別のコマンド・プラグイン・アプリが自動で置く案は却下
related: [docs/spec/app.md, scripts/cli/wedt, scripts/skills/with-editor/SKILL.md, src-tauri/tauri.conf.json, crates/with-editor-core/tests/acceptance/wedt.rs, crates/with-editor-core/tests/acceptance/distribution.rs, scripts/release/check-dist.sh, docs/agents.md, docs/agents.ja.md]
---

# スキルはバンドルに同梱し、wedt の最初の引数 skill のサブコマンドで写して置く

## 背景
#210 で、Claude Code のエージェントが with-editor と一緒に作業するときの使い分け（チャット・名称未設定の文書・`wedt` で開いたファイル）を書いたスキルを配り、置く手段を用意する。人間の要望は「同梱して `wedt skill install`/`uninstall` で置く」。`wedt` は `-` で始まらない引数をすべてパスとして扱う（APP-149〜153、[2026-12-01-wedt-cli-shell-script-in-bundle](2026-12-01-wedt-cli-shell-script-in-bundle.md)）ので、`skill` という名前のファイルとぶつかる。置き先はユーザーの `~/.claude` で、アプリの外の設定に書く操作になる。

## 決定
- スキルはリポジトリの `scripts/skills/with-editor/SKILL.md`（英語の 1 ファイル）で、`bundle.resources` で `Contents/Resources/skills/with-editor/SKILL.md` に写す。`wedt` は自分の実体のフォルダから見た `../skills/with-editor/SKILL.md` を使うので、バンドルの中でもリポジトリから直に動かしても同じ規則で見つかる。同梱のスキルが見つからないとき（バンドル外にコピーした `wedt` など）は、置かずに理由を出して終了コード 1 で止める
- 最初の引数がちょうど `skill` のときだけサブコマンドにする。2 つ目以降と `--` のあとの `skill` はパス。`skill` という名前のファイルは `wedt -- skill`・`wedt ./skill` で開き、使い方（`--help`）にそれを書く
- 置くときはファイルを写す（シンボリックリンクにしない）。同じ中身なら何もせず成功、違う中身なら端末では y/N で聞き、端末でなければ `--force` がない限り終了コード 1 で止める。消すときは `with-editor` のフォルダだけを消す
- `--project` の置き先は git の作業ツリーのいちばん上（`git rev-parse --show-toplevel`）、外なら今のフォルダ
- アプリは `~/.claude` に自分からは書かない。置くのは利用者が `wedt skill install` を実行したときだけ

## 却下した案
- `wedt --install-skill` のようなオプション: パスとぶつからないが、置く・消すの 2 つと `--project`・`--force` を組み合わせるとオプションが増え、`code --install-extension` よりも読みにくい。人間が `wedt skill install` の形を挙げた
- 別のコマンド（`wedt-skill` など）: cask の `binary` と DMG の `ln -s` の手順が 2 つに増える
- 同名のファイル・フォルダがあればパスとして開く: 作業フォルダの中身で振る舞いが変わり、スクリプトから使うと結果を読めない
- シンボリックリンクでバンドルの SKILL.md を指す: アプリを動かす・消すと切れたリンクが残り、`--project` ではマシンに固有のパスをリポジトリにコミットすることになる。アプリを更新したら `wedt skill install` をもう一度実行する（同じ中身なら何もしない）
- Claude Code のプラグイン・マーケットプレイスで配る: アプリと別に版を管理して公開する手間が増え、アプリの版とスキルの中身がずれる
- アプリのメニューから入れる: 画面と IPC の経路が増え、ターミナルだけで使う人・CI から置く人が使えない。`wedt` に集めるほうが受け入れテストも `HOME` を差し替えるだけで書ける
- Rust の実行ファイルにする: `wedt` を shell スクリプトにした決定（[2026-12-01-wedt-cli-shell-script-in-bundle](2026-12-01-wedt-cli-shell-script-in-bundle.md)）を変えることになり、ファイルを写して比べるだけの処理にはビルドと署名の対象が増えるだけ。この ADR は置き換えずその決定に足す
- アプリの起動時に `~/.claude/skills/` へ自動で置く: 利用者が頼んでいないのに利用者の設定のフォルダへ書くことになる

## 影響
- APP-173〜APP-182（置く・`--project`・上書きの確かめ・消す・使い方・`skill` という名前のファイル・同梱のスキルがないとき・DMG・中身のツール名）、APP-153（使い方）
- `scripts/release/check-dist.sh` が DMG の中のスキル（APP-181）も確かめる
- スキルの本文のツール名は `docs/spec/mcp.md` のツールの表と突き合わせる（APP-182）。ツールの名前を変えたらスキルも直す
