# インストール

with-editor は Apple シリコン（M1 以降）の Mac で動きます。Intel の Mac 向けの版はありません。

with-editor は Apple の署名・公証をしていません。そのままでは、ダウンロードしたアプリを開くと macOS（Gatekeeper）に止められます。インストールしたあと、初めて開く前に、ターミナルで次を実行して quarantine の属性（ダウンロードしたファイルに macOS が付ける印）を外してください。外すと、Gatekeeper に止められずに開けます（どちらのインストール方法でも同じです）。

```sh
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

## Homebrew cask

[Homebrew](https://brew.sh/ja/) を使っているときは、こちらが簡単です。

```sh
brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor
brew install --cask with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

インストールが終わると、quarantine を外す手順が `brew` の出力にも出ます。新しい版にするときは `brew upgrade --cask with-editor` を実行し、もう一度 `xattr` の行を実行してください。

## GitHub Releases

1. [リリースのページ](https://github.com/cocoiti/with-editor/releases) で使う版を開き、`with-editor_{版}_aarch64.dmg` をダウンロードする
2. ダウンロードした DMG を開き、`with-editor.app` を隣の `Applications` のフォルダにドラッグする
3. DMG を取り出す（Finder のサイドバーの取り出しボタン）
4. ターミナルで `xattr -dr com.apple.quarantine /Applications/with-editor.app` を実行する
5. `/Applications/with-editor.app` を開く。開始ウィンドウが出て、MCP の接続情報（URL とトークン）が出ればインストールできています

ダウンロードしたファイルが壊れていないかを確かめるときは、同じリリースの `with-editor_{版}_aarch64.dmg.sha256` の値と、`shasum -a 256 with-editor_{版}_aarch64.dmg` の結果を比べてください。

新しい版にするときは、アプリを終了してから同じ手順で再インストールします（設定とデータはそのまま引き継がれます）。

どちらの場合も、アプリは `/Applications/with-editor.app` に置いてください。[Claude Code のフック](claude-code-hook.md)の設定例はこの場所を前提にしています。

## アンインストール

1. アプリを終了する
2. `/Applications/with-editor.app` をゴミ箱に移動する
3. 設定とデータも消すときは、`~/Library/Application Support/local.with-editor.desktop/`（前の版を使っていたときは `~/Library/Application Support/local.with-editor.app/` も）を消す
4. Claude Code の登録とフックを外す: `claude mcp remove with-editor` を流し、`.claude/settings.json` に書いたフックの設定を消す

---

[マニュアルの目次](README.md)
