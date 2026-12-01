---
status: accepted
domain: app
summary: 試しのタグ（v{版}-{識別子}）は下書きでなく公開のプレリリースにし、別の cask with-editor@rc（Casks/with-editor@rc.rb）を正式の版の cask と同じ手順（GITHUB_TOKEN で main に直接 push）で更新する。2 つの cask は互いを conflicts_with に書き、with-editor@rc の version はタグの v の後ろ全体、DMG の名前はアプリの版で書き入れる。ほかの決定（GitHub のホストの macos-15 で組む・tap はこのリポジトリ・with-editor-release で確かめと cask を作る）は前の ADR から引き継ぐ
related: [docs/spec/app.md, docs/release.md, .github/workflows/release.yml, crates/with-editor-core/src/release.rs, crates/with-editor-core/src/bin/with-editor-release.rs, scripts/release/check-dist.sh, src-tauri/tests/launch.rs, Makefile, docs/manual/ja/install.md, docs/manual/en/install.md, docs/manual-tests/app.md]
---

# 試しのタグは公開のプレリリースにし、別の cask with-editor@rc を更新する

## 背景
[2026-12-01-release-on-github-hosted-macos-with-repo-tap](2026-12-01-release-on-github-hosted-macos-with-repo-tap.md) は、試しのタグのリリースを下書きのプレリリースにし、cask は正式の版だけ更新すると決めた。下書きの DMG は公開の URL から落とせないので、試しのタグの版を Homebrew で入れて確かめる道がなく、正式の版を出す前に利用者と同じ経路（cask・quarantine・`wedt`）を通せなかった（#197）。

## 決定
- 引き継ぐ: 前の ADR の決定のうち、`macos-15` の runner でキャッシュを使わずにビルドすること、`with-editor-release` でタグ・本文・cask の中身を作ること、DMG の中のアプリの起動を確かめてから上げること、同じタグのリリースは下書きも含めて探して失敗にすること、tap はこのリポジトリ自体であること、cask は `GITHUB_TOKEN` で main に直接 push し、ぶつかったら 1 回だけやり直し、失敗したらジョブの概要に出すこと
- 試しのタグ `v{版}-{識別子}` は、下書きにせず公開のプレリリース（`gh release create --prerelease`）にする。プレリリースは「Latest」にならない
- cask は 2 つ。正式の版のタグは `Casks/with-editor.rb`（`with-editor`）を、試しのタグは `Casks/with-editor@rc.rb`（`with-editor@rc`）を更新し、もう一方は変えない。どちらのタグも同じステップ（同じ関数）を通り、`with-editor-release check` が出す `cask_path`・`cask_name` で書くファイルだけを変える
- `with-editor-release cask` はタグを受け取り、タグから cask の種類を決める。`with-editor@rc` の `version` はタグの `v` の後ろ全体（例 `0.1.0-rc.2`）、URL のファイル名はアプリの版を書き入れる（DMG の名前は Tauri がアプリの版で付けるため）
- 2 つの cask は同じアプリ・同じ `wedt` を入れるので、互いを `conflicts_with cask:` に書く。どちらにも `depends_on macos: ">= :big_sur"` を書く（#195 の最低の版 macOS 11 に合わせる）

## 却下した案
- 正式の版の cask `with-editor` を試しのタグでも更新する: 既定の入れ方の利用者に試しの版が入る
- 別の tap（`cocoiti/homebrew-tap-rc` など）に試しの cask を置く: 前の ADR で別の tap のリポジトリと token を持たないと決めた理由がそのまま当てはまる
- 下書きのままにして、確かめる人が `gh release download` で DMG を落とす: cask・quarantine・`binary` の `wedt` の経路を通せず、利用者の手順の確かめにならない
- `with-editor@rc` の `version` をアプリの版（`0.1.0`）にする: 同じ版の rc.1 と rc.2 で `brew upgrade` が新しい方を入れない
- `conflicts_with` を書かない: 2 つ目を入れると `/Applications/with-editor.app` と `wedt` のリンクを上書きし、外すときに残った方の物を消す

## 影響
- APP-129・APP-130・APP-132・APP-155・APP-161〜APP-163。`docs/release.md`・マニュアルの「インストール」・`docs/manual-tests/app.md`
- 前のワークフローが作った下書き（`v0.1.0-rc.1`）は消してから、次の識別子のタグで出し直す（`docs/release.md`）
- 試しのプレリリースを消すと、`with-editor@rc` は次の試しのタグまで DMG を落とせない
