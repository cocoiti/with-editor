# 入れ方

## Homebrew cask

（準備中。cask を公開したらここに手順を書きます）

## GitHub Releases

（準備中。リリースのページから `with-editor.app` を入れる手順をここに書きます）

どちらの場合も、アプリは `/Applications/with-editor.app` に置いてください。[Claude Code のフック](claude-code-hook.md)の設定例はこの場所を前提にしています。

## アンインストール

1. アプリを終了する
2. `/Applications/with-editor.app` をゴミ箱に入れる
3. 設定とデータも消すときは、`~/Library/Application Support/local.with-editor.desktop/`（前の版を使っていたときは `~/Library/Application Support/local.with-editor.app/` も）を消す
4. Claude Code の登録とフックを外す: `claude mcp remove with-editor` を流し、`.claude/settings.json` に書いたフックの設定を消す

---

[マニュアルの目次](README.md)
