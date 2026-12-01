# インストール

> これは英語の版 [install.md](../en/install.md) の翻訳です。英語の版が正で、食い違うときは英語の版に合わせます。

with-editor は、macOS 11（Big Sur）以降が動く Apple シリコン（M1 以降）の Mac で動きます。Intel の Mac 向けの版はありません。macOS 11 はアプリに設定した最低の版（`minimumSystemVersion`）で、確かめたのは macOS 15 と 26 です。

with-editor は Apple の署名・公証をしていません。そのままでは、ダウンロードしたアプリを開くと macOS（Gatekeeper）に止められます。インストールしたあと、初めて開く前に、ターミナルで次を実行して quarantine の属性（ダウンロードしたファイルに macOS が付ける印）を外してください。外すと、Gatekeeper に止められずに開けます（どちらのインストール方法でも同じです）。

```sh
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

## Homebrew cask

[Homebrew](https://brew.sh/ja/) を使っているときは、こちらが簡単です。

```sh
brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor
brew trust --cask cocoiti/with-editor/with-editor
brew install --cask with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

新しい Homebrew は、Homebrew 自身のものではない tap の cask を読み込む前に、その tap を信頼しているかを確かめます。`brew trust` を実行しないと、`brew install` が `Refusing to load cask ... from untrusted tap` で止まります。上の行は、この cask だけを信頼します。tap の cask をすべて信頼するときは、代わりに `brew trust cocoiti/with-editor` を実行します。古い Homebrew で `brew trust` コマンドがないときは、その行は飛ばしてかまいません。確かめた Homebrew は 7.0.18 です。

インストールが終わると、quarantine を外す手順が `brew` の出力にも出ます。新しい版にするときは `brew upgrade --cask with-editor` を実行し、もう一度 `xattr` の行を実行してください。

cask で入れると、ターミナルから開くコマンド `wedt`（[はじめに](introduction.md)）も PATH（Homebrew の `bin`）に入ります。新しいターミナルで `wedt --version` を実行して確かめられます。

### リリース候補を試す

リリース候補（`v0.1.0-rc.1` などのタグ）はプレリリースとして公開し、別の cask `with-editor@rc` で入れます。既定の cask `with-editor` は最新の正式の版のままです。どちらの cask も同じアプリと `wedt` を入れるので、同時には 1 つだけ入れられます。

```sh
brew uninstall --cask with-editor   # 正式の版を入れているときだけ
brew trust --cask cocoiti/with-editor/with-editor@rc   # `brew trust cocoiti/with-editor` を実行済みなら不要
brew install --cask with-editor@rc
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

正式の版に戻すとき:

```sh
brew uninstall --cask with-editor@rc
brew install --cask with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

## GitHub Releases

1. [リリースのページ](https://github.com/cocoiti/with-editor/releases) で使う版を開き、`with-editor_{版}_aarch64.dmg` をダウンロードする
2. ダウンロードした DMG を開き、`with-editor.app` を隣の `Applications` のフォルダにドラッグする
3. DMG を取り出す（Finder のサイドバーの取り出しボタン）
4. ターミナルで `xattr -dr com.apple.quarantine /Applications/with-editor.app` を実行する
5. `/Applications/with-editor.app` を開く。開始ウィンドウが出て、MCP の接続情報（URL とトークン）が出ればインストールできています

ダウンロードしたファイルが壊れていないかを確かめるときは、同じリリースの `with-editor_{版}_aarch64.dmg.sha256` の値と、`shasum -a 256 with-editor_{版}_aarch64.dmg` の結果を比べてください。

新しい版にするときは、アプリを終了してから同じ手順で再インストールします（設定とデータはそのまま引き継がれます）。

### `wedt` を PATH に入れる

DMG で入れたときは、ターミナルから開くコマンド `wedt`（[はじめに](introduction.md)）は PATH に入りません。使うときは、アプリに同梱している `wedt` へのシンボリックリンクを PATH の中のフォルダに作ってください（`<PATH の中のフォルダ>` は `/usr/local/bin` や `~/.local/bin` など、`echo $PATH` に出るフォルダ）。

```sh
ln -s /Applications/with-editor.app/Contents/Resources/bin/wedt <PATH の中のフォルダ>/wedt
```

新しいターミナルで `wedt --version` を実行して確かめられます。リンクなので、アプリを新しい版にしても作り直す必要はありません。アプリのメニューからコマンドを入れる手段はありません。

どちらの場合も、アプリは `/Applications/with-editor.app` に置いてください。[Claude Code のフック](claude-code-hook.md)の設定例はこの場所を前提にしています。

## アンインストール

1. アプリを終了する
2. `/Applications/with-editor.app` をゴミ箱に移動する
3. 設定とデータも消すときは、`~/Library/Application Support/local.with-editor.desktop/`（前の版を使っていたときは `~/Library/Application Support/local.with-editor.app/` も）を消す
4. DMG で入れて `wedt` のシンボリックリンクを作ったときは、そのリンクを消す（Homebrew の cask で入れたときは `brew uninstall --cask with-editor`、リリース候補は `brew uninstall --cask with-editor@rc` で消える）
5. Claude Code の登録とフックを外す: `claude mcp remove with-editor` を流し、`.claude/settings.json` に書いたフックの設定を消す

---

[マニュアルの目次](README.md)
