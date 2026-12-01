# 設定とデータ

> これは英語の版 [settings-and-data.md](../en/settings-and-data.md) の翻訳です。英語の版が正で、食い違うときは英語の版に合わせます。

## データのフォルダ

アプリのデータは `~/Library/Application Support/local.with-editor.desktop/` にあります。

| ファイル | 中身 |
|---|---|
| `settings.json` | ポート・トークン・エディタのフォント・文字の大きさ・行の折り返し。トークンを平文で持つので、ほかの人に渡さないでください |
| `session.json` | 終了したときのウィンドウとタブ（次の起動で開き直すため）。文書の中身は持たない |
| `recent.json` | 「最近使った項目を開く」の一覧 |
| `recovery/` | 未保存の変更の控え。正しく終わらなかったあとの起動で復元を尋ねるのに使う |

前の版（アプリの ID が `local.with-editor.app`）を使っていたときは、初めての起動で `~/Library/Application Support/local.with-editor.app/` の中身をこのフォルダに写して引き継ぎます。元のフォルダは消さず、書き換えません。

## ログ

アプリの記録は標準エラー出力に出ます。Finder や Dock から起動したときは残らないので、確かめたいときはターミナルから起動します。

```sh
/Applications/with-editor.app/Contents/MacOS/with-editor
```

---

[マニュアルの目次](README.md)
