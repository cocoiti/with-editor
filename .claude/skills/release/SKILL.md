---
name: release
description: with-editor のリリースを出す。試しのリリース（rc。タグ v{版}-rc.{N}）、正式の版（タグ v{版}）、次の版に上げる PR のときに使う。手順は docs/release.md が正で、このスキルは実行の順番と確かめる点だけを持つ。
---

# リリース

手順・コマンド・失敗したときの戻し方は [`docs/release.md`](../../../docs/release.md) が正。ここには順番と確かめる点だけを書く。同じ内容は写さず、詳しくは docs/release.md の節を読む。

最初に、rc か正式の版かを決める（人の指示がなければ聞く）。

## 人に確かめてから行うこと

次の操作は戻せない、または外に公開するので、実行の前に人に確かめる（人の許可を得る前に実行しない）。

- タグの push（`git push origin <タグ>`）。タグ・版・打つコミットを示して確かめる
- 失敗したときの戻し（リリース・タグの削除、cask の push）

## 1. 事前の確かめ（rc・正式の版とも）

- main の CI が緑（`gh run list --branch main --limit 3`）
- 開いている PR を確かめ、リリースに入れたいものがマージ済みか人に確かめる（`gh pr list`）
- 版が `package.json`・`Cargo.toml` の `[workspace.package]`・`src-tauri/tauri.conf.json` でそろっている。`cargo run -q -p with-editor-core --bin with-editor-release -- check <タグ>` で確かめる
- 作業ツリーが main の最新で、打つコミットが main の先頭（`git switch main && git pull`）
- 正式の版だけ: `CHANGELOG.md`（英語）の `[Unreleased]` を `[{版}] - {日付}` の節にし、末尾のリンクを直す PR をマージしておく（docs/release.md の「正式の版を出す」の 1〜4）。rc は `[Unreleased]` のままでよい

## 2. タグを打つ

- rc: `v{版}-rc.{N}`（`{N}` は前のタグの次。`git tag -l 'v*'` で確かめる）
- 正式: `v{版}`
- 打つ前に人に確かめる。確かめたら注釈付きタグを作って push する（コマンドは docs/release.md）

## 3. ワークフローの結果を待つ

- `gh run list --workflow release.yml --limit 1` で run を見つけ、`gh run watch <run-id> --exit-status` で終わりを待つ（実時間の sleep で待たない）
- 確かめる点
  - リリースが公開のリリース（rc は公開のプレリリース。下書きではない）で、添付に `with-editor_{アプリの版}_aarch64.dmg` と `.sha256` がある（`gh release view <タグ> --json isDraft,isPrerelease,assets`）
  - main に cask のコミットが入った（rc は `Casks/with-editor@rc.rb`、正式は `Casks/with-editor.rb`。もう一方は変わらない）。`git pull` して差分を見る
- 失敗したら、ログで原因を確かめてから docs/release.md の「どこかで失敗したら」と「cask を手で更新する」に従う。テストを飛ばしたり `continue-on-error` にしたりしない

## 4. 入れて確かめる

手元のアプリを先に終了する。開発中のアプリ（`~/Applications` など）が動いていると、同じアプリの ID・設定のフォルダ・MCP のポートでぶつかる。動いているか分からなければ人に確かめる。

```sh
brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor
brew trust --cask cocoiti/with-editor/with-editor@rc   # 正式の版は with-editor。新しい Homebrew は自前の tap の cask を trust するまで読まない
brew install --cask with-editor@rc                     # 正式の版は with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
wedt --version
open /Applications/with-editor.app
```

- `wedt --version` が、タグの版（rc は `{版}`）と一致する
- アプリが開く
- 正式の版を入れていると rc の cask は `conflicts_with` で断られる。入れ替えるときは先に `brew uninstall --cask` で外す
- 手で確かめる条件を人に案内する（[`docs/manual-tests/app.md`](../../../docs/manual-tests/app.md)）: APP-133（cask で入れて開く）・APP-156（入れた `wedt` でファイル・フォルダを開く）・APP-163（rc の cask で入れ、正式の版に戻す）。rc は APP-163 が中心、正式の版は APP-133・APP-156
- 必要なら `brew audit --cask --strict cocoiti/with-editor/<cask>`（docs/release.md の「tap を確かめる」）

## 5. 失敗したときの戻し

docs/release.md のとおり。ここに手順を写さない。人に確かめてから行う。

- 下書き・プレリリースを消す: `gh release delete <タグ> --cleanup-tag`（rc の節、「前のワークフローが作った下書きを消す」）
- タグを消す・付け直す: 「正式の版を出す」の最後
- cask を戻す・手で更新する: 「cask を手で更新する」。もう一方の cask は変えない

## 次の版に上げる

リリースのあとに、次の開発の版へ上げる PR を作る（docs/release.md の「正式の版を出す」の 1）。

1. `package.json` の `version`（`npm install --package-lock-only` で `package-lock.json` も直す）・`Cargo.toml` の `[workspace.package]` の `version`（`cargo check` で `Cargo.lock` も直す）・`src-tauri/tauri.conf.json` の `version` の 3 か所を同じ版にする
2. `cargo run -q -p with-editor-core --bin with-editor-release -- check v{版}` でそろっていることを確かめる（タグを打つ前の手元の確かめ。docs/release.md の手順 3）
3. 版の文字列を決め打ちしている受け入れ条件・テストがないか、旧版の文字列を grep する（版は例で、処理とテストはタグ・設定から読む）
4. PR にして、テストを通してからマージする（Issue の PR と同じ流れ）
