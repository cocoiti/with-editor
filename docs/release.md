# リリースの手順

アプリの配り方は [SPEC の「配布」](spec/app.md)（APP-128〜APP-133）、なぜこの形にしたかは
[ADR（署名なしで配る）](adr/2026-11-30-distribute-to-others-unsigned.md) と
[ADR（リリースのワークフロー）](adr/2026-11-30-release-workflow-self-hosted-macos.md)。利用者向けの入れ方は
[マニュアルの「入れ方」](manual/ja/install.md)。

リリースのワークフローは [`.github/workflows/release.yml`](../.github/workflows/release.yml)。Mac mini の macOS 本体の
self-hosted runner（`runs-on: [self-hosted, with-editor-macos]`。ログインしたユーザーの GUI のセッションで動く）で流れる。
ビルドしたアプリを起動して確かめる（APP-127。`make check-launch` と同じテストを、ディスクイメージの中のアプリで流す）
ので、runner の GUI のセッションが使える（自動ログイン・画面のロックとスリープを止める）ことが前提。起動のテストが
通らなければ、リリースは作られない。

runner でウィンドウの一覧が取れない（`CGWindowListCopyWindowInfo` が null）ときは、CI の `launch` のジョブと同じく
ウィンドウの確かめだけを飛ばして `::warning::` を出し、プロセスの生死と MCP の応答で判定する
（[ADR](adr/2026-11-30-launch-test-skips-window-check.md)）。それ以外で起動のテストが落ちたときも、テストを飛ばしたり
`continue-on-error` にしたりはしない（確かめていない物を配らない）。Mac mini の GUI のセッションに入れ直してから、
ワークフローを手で流し直す（下の「正式の版を出す」の最後）。

## 前提

- `cocoiti/with-editor` のリポジトリを、ダウンロードできる人に見えるようにしておく（GitHub Releases の
  ディスクイメージの URL を cask が読む。private のリポジトリのリリースは、権限のない人はダウンロードできない）
- Homebrew の tap のリポジトリ `cocoiti/homebrew-tap` がある（下の「tap のリポジトリを作る」）

## 正式の版を出す

1. 版を上げる。次の 3 か所を同じ版にする（`with-editor-release check` がそろっているかを確かめる）
   - `package.json` の `version`（`npm install --package-lock-only` で `package-lock.json` も直す）
   - `Cargo.toml` の `[workspace.package]` の `version`（`cargo check` で `Cargo.lock` も直す）
   - `src-tauri/tauri.conf.json` の `version`
2. `CHANGELOG.md` の `## [Unreleased]` の中身を `## [{版}] - YYYY-MM-DD` の節に移し、`## [Unreleased]` は空の見出しだけ
   残す。末尾のリンクの定義に `[{版}]: https://github.com/cocoiti/with-editor/releases/tag/v{版}` を足し、
   `[Unreleased]` を `https://github.com/cocoiti/with-editor/compare/v{版}...HEAD` にする
3. 手元で確かめる: `cargo run -q -p with-editor-core --bin with-editor-release -- check v{版}`（本文が標準エラーに、
   `version=`・`prerelease=false` などが標準出力に出る）。配る物も確かめるときは `make dist check-dist`
   （ウィンドウを出す）
4. 1〜2 を PR にしてマージし、main のそのコミットにタグを付けて push する

   ```sh
   git switch main && git pull
   git tag -a v{版} -m "v{版}"
   git push origin v{版}
   ```

5. ワークフロー（Actions の「Release」）が流れる。タグの確かめ → ビルド → ディスクイメージの確かめ（APP-128・
   MCP-096・APP-127）→ GitHub Releases の公開のリリース（`with-editor_{版}_aarch64.dmg` と `.sha256`）→ cask の更新の順
6. cask を確かめる。`HOMEBREW_TAP_TOKEN` があるときは `cocoiti/homebrew-tap` に PR ができるので、中身を見てマージする。
   ないときはジョブの概要（Summary）に cask の中身が出るので、下の「cask を手で更新する」で更新する
7. 入れて確かめる（[docs/manual-tests/app.md](manual-tests/app.md) の APP-133）

どこかで失敗したら、リリースは作られない（cask の更新だけが失敗したときは、リリースは残り cask は前の版のまま）。
直したら、同じタグのリリースがないことを確かめてワークフローを手で流し直す（Actions の「Release」の「Run workflow」で
タグを入れる）。タグそのものを直すときは `git push --delete origin v{版}` で消してから付け直す。

## 試しのリリース

`v{版}-{識別子}`（例 `v0.1.0-rc.1`）のタグは、同じ手順で、下書き（draft）のプレリリースを作る。cask は更新しない。
`CHANGELOG.md` に `## [{版}]` の節がなければ `## [Unreleased]` の中身を本文にする。

```sh
git tag -a v0.1.0-rc.1 -m "v0.1.0-rc.1"
git push origin v0.1.0-rc.1
# すでに push したタグで流し直すとき
gh workflow run release.yml -f tag=v0.1.0-rc.1
```

確かめ終わった下書きは `gh release delete v0.1.0-rc.1 --cleanup-tag` で消す。

## 署名と公証

今は署名・公証をしない（ADR）。Developer ID に移るときは、リポジトリの secrets に Tauri の CLI が読む値を入れる
だけでよい（ワークフローは、secrets にあるものだけをビルドの環境変数に渡す）。`src-tauri/tauri.conf.json` に
`bundle.macOS.signingIdentity` を固定で書かない（書くと secrets のない手元や CI のビルドがその ID を探して落ちる。
ID は環境変数 `APPLE_SIGNING_IDENTITY` で渡す）。

- 署名: `APPLE_SIGNING_IDENTITY`・`APPLE_CERTIFICATE`（.p12 を base64 にしたもの）・`APPLE_CERTIFICATE_PASSWORD`
- 公証: `APPLE_ID`・`APPLE_PASSWORD`（App 用パスワード）・`APPLE_TEAM_ID`、または `APPLE_API_KEY`・`APPLE_API_ISSUER`

移ったら、cask の `caveats` の quarantine を外す手順と、マニュアルの「入れ方」を見直す。

## tap のリポジトリを作る

`cocoiti/homebrew-tap` がまだないときに、1 回だけ行う（外に公開するものなので、作るのは人間が決めてから）。

1. GitHub に公開のリポジトリ `cocoiti/homebrew-tap` を作る（Homebrew は `brew tap cocoiti/tap` でこの名前を読む）

   ```sh
   gh repo create cocoiti/homebrew-tap --public --description "Homebrew tap for cocoiti's apps"
   git clone https://github.com/cocoiti/homebrew-tap.git && cd homebrew-tap
   mkdir Casks
   ```

2. 下の「cask の雛形」を `Casks/with-editor.rb` に置き、版と sha256 を最初のリリースのものにしてコミットし、push する
3. ワークフローから PR を出せるようにするときは、`cocoiti/homebrew-tap` だけに Contents と Pull requests の書き込みを
   許した fine-grained の personal access token を作り、`cocoiti/with-editor` の secrets に `HOMEBREW_TAP_TOKEN` で入れる
4. 確かめる: `brew tap cocoiti/tap && brew audit --cask --strict cocoiti/tap/with-editor && brew install --cask cocoiti/tap/with-editor`

## cask の雛形

ワークフローが作る中身と同じ（`with-editor-release cask {版} {sha256}` で作れる。APP-132）。

```ruby
cask "with-editor" do
  version "0.1.0"
  sha256 "{ディスクイメージの sha256}"

  url "https://github.com/cocoiti/with-editor/releases/download/v#{version}/with-editor_#{version}_aarch64.dmg"
  name "with-editor"
  desc "Markdown and text editor that AI agents can edit at the same time over MCP"
  homepage "https://github.com/cocoiti/with-editor"

  depends_on arch: :arm64

  app "with-editor.app"

  zap trash: [
    "~/Library/Application Support/local.with-editor.app",
    "~/Library/Application Support/local.with-editor.desktop",
  ]

  caveats <<~EOS
    with-editor は Apple の署名・公証をしていません。初めて開く前に、quarantine の属性を外してください:
      xattr -dr com.apple.quarantine /Applications/with-editor.app
  EOS
end
```

## cask を手で更新する

ワークフローの cask の更新が失敗したとき・`HOMEBREW_TAP_TOKEN` がないときに行う。

```sh
version=0.1.0
# リリースに付けた sha256 を使う（ジョブの概要にも cask の中身が出る）
sha256=$(gh release download "v$version" --repo cocoiti/with-editor --pattern "*.sha256" --output - | cut -d ' ' -f 1)
cargo run -q -p with-editor-core --bin with-editor-release -- cask "$version" "$sha256" > ../homebrew-tap/Casks/with-editor.rb
cd ../homebrew-tap
git switch -c "with-editor-$version"
git commit -am "with-editor $version"
git push origin "with-editor-$version"
gh pr create --title "with-editor $version" --body "cocoiti/with-editor の v$version の cask"
```

PR をマージしたら `brew update && brew upgrade --cask with-editor` で新しい版になることを確かめる。
