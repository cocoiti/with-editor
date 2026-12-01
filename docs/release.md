# リリースの手順

アプリの配り方は [SPEC の「配布」](spec/app.md)（APP-128〜APP-133）、なぜこの形にしたかは
[ADR（署名なしで配る）](adr/2026-11-30-distribute-to-others-unsigned.md) と
[ADR（リリースのワークフロー）](adr/2026-12-01-release-on-github-hosted-macos-with-repo-tap.md)。利用者向けのインストールの手順は
[マニュアルの「インストール」](manual/ja/install.md)。

リリースのワークフローは [`.github/workflows/release.yml`](../.github/workflows/release.yml)。GitHub がホストする
macOS（Apple シリコン）の runner（`runs-on: macos-15`。GUI のセッションで動く）で流れる。配る物は Actions のキャッシュを
使わずに最初からビルドする。ビルドしたアプリを起動して確かめる（APP-127。`make check-launch` と同じテストを、
DMG の中のアプリで流す）。起動のテストが通らなければ、リリースは作られない。

runner でウィンドウの一覧が取れない（`CGWindowListCopyWindowInfo` が null）ときは、CI の `launch` のジョブと同じく
ウィンドウの確かめだけを飛ばして `::warning::` を出し、プロセスの生死と MCP の応答で判定する
（[ADR](adr/2026-11-30-launch-test-skips-window-check.md)）。それ以外で起動のテストが落ちたときも、テストを飛ばしたり
`continue-on-error` にしたりはしない（確かめていない物を配らない）。ログで原因を確かめてから、ワークフローを手で
流し直す（下の「正式の版を出す」の最後）。

## 前提

- `cocoiti/with-editor` のリポジトリを、ダウンロードできる人に見えるようにしておく（GitHub Releases の
  DMG の URL を cask が読む。private のリポジトリのリリースは、権限のない人はダウンロードできない）
- Homebrew の tap はこのリポジトリ自体（`brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor`）。cask は
  `Casks/with-editor.rb` で、正式の版のリリースのたびにワークフローが main に push する（最初の正式の版のリリースまではない）。
  別の tap のリポジトリと token は使わない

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

5. ワークフロー（Actions の「Release」）が流れる。タグの確かめ → ビルド → DMG の確かめ（APP-128・
   APP-154・APP-158・MCP-096・APP-127）→ GitHub Releases の公開のリリース（`with-editor_{版}_aarch64.dmg` と `.sha256`）→ cask の更新の順
6. cask を確かめる。ワークフローが main に「chore: with-editor の cask を {版} にする」のコミットを push する
   （`GITHUB_TOKEN`。先に進んだ main とぶつかったら取り込み直して 1 回だけやり直す）。push できなかったときはステップが
   失敗し、ジョブの概要（Summary）に cask の中身が出るので、下の「cask を手で更新する」で更新する
7. インストールして確かめる（[docs/manual-tests/app.md](manual-tests/app.md) の APP-133）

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

移ったら、cask の `caveats` の quarantine を外す手順と、マニュアルの「インストール」を見直す。

## tap を確かめる

cask が main に入ったあとに、利用者と同じ経路で確かめる。

```sh
brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor
brew audit --cask --strict cocoiti/with-editor/with-editor
brew install --cask with-editor
```

## cask の雛形

ワークフローが作る中身と同じ（`with-editor-release cask {版} {sha256}` で作れる。APP-132・APP-155）。

```ruby
cask "with-editor" do
  version "0.1.0"
  sha256 "{DMG の sha256}"

  url "https://github.com/cocoiti/with-editor/releases/download/v#{version}/with-editor_#{version}_aarch64.dmg"
  name "with-editor"
  desc "Markdown and text editor that AI agents can edit at the same time over MCP"
  homepage "https://github.com/cocoiti/with-editor"

  depends_on arch: :arm64

  app "with-editor.app"
  binary "#{appdir}/with-editor.app/Contents/Resources/bin/wedt"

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

ワークフローの cask の更新（main への push）が失敗したときに行う。

```sh
version=0.1.0
# リリースに付けた sha256 を使う（ジョブの概要にも cask の中身が出る）
sha256=$(gh release download "v$version" --repo cocoiti/with-editor --pattern "*.sha256" --output - | cut -d ' ' -f 1)
git switch main && git pull
mkdir -p Casks
cargo run -q -p with-editor-core --bin with-editor-release -- cask "$version" "$sha256" > Casks/with-editor.rb
git add Casks/with-editor.rb
git commit -m "chore: with-editor の cask を $version にする"
git push origin main
```

push したら `brew update && brew upgrade --cask with-editor` で新しい版になることを確かめる。
