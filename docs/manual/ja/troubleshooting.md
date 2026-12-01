# トラブルの対処

> これは英語の版 [troubleshooting.md](../en/troubleshooting.md) の翻訳です。英語の版が正で、食い違うときは英語の版に合わせます。

## 「MCP サーバを起動できません: ポート {ポート} はほかのプログラムが使っています」

ほかのプログラムがそのポートを使っています。アプリは起動し、文書の編集はできますが、エージェントはつなげません。

- `lsof -nP -iTCP:{ポート} -sTCP:LISTEN` で使っているプログラムを確かめ、止める
- または「設定…」でポートを 1024〜65535 の空いている番号に変える。変えたら、Claude Code の登録をし直す（`claude mcp remove with-editor` のあと、接続情報のウィンドウの新しいコマンドを流す）

## 401（`Unauthorized`）になる

トークンがない、または違います。トークンを作り直した後に古いトークンのまま使っているとき、よく起きます。接続情報のウィンドウのトークンで登録し直してください（`claude mcp remove with-editor` のあと、新しいコマンドを流す）。

## 403（`Forbidden: Host`・`Forbidden: Origin`）になる

- `Forbidden: Host`: URL のホストが `127.0.0.1` か `localhost` でない（`0.0.0.0` やマシン名など）。`http://127.0.0.1:{ポート}/mcp` を使ってください
- `Forbidden: Origin`: ブラウザやブラウザを使うクライアントからつないでいます。ブラウザのページからの接続は、ほかのサイトからの書き換えを防ぐため断ります。`Origin` を付けないクライアントを使ってください

## 「以前のデータを引き継げません: {理由}」が出る

前の版のデータのフォルダ（`local.with-editor.app`）を新しいフォルダ（`local.with-editor.desktop`）に写せませんでした。その起動の間は前のフォルダのデータ（トークン・ポートなど）でふだんどおり動き、編集と保存もできます。

- 理由（書き込めない・読めないなど）を見て、`~/Library/Application Support/` に書き込めるか、前のフォルダのファイルを読めるかを確かめ、アプリを起動し直す
- 詳しい理由はログ（[設定とデータ](settings-and-data.md#ログ)の「ログ」）に出ます

## フックが止めない

- アプリが起動しているか、接続情報のウィンドウの状態が「待ち受け中」かを確かめる（起動していない・つながらないときは止めません）
- `.claude/settings.json` の `command` のパスにファイルがあり、実行できるかを確かめる（`ls -l /Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh`）
- 止めるのは、アプリで開いている文書のファイルだけです。開いていないファイルや、名称未設定の文書は止めません
- 手で試す: 開いている文書のパスで次を流し、`"permissionDecision": "deny"` が出るかを見る

```sh
echo '{"tool_name": "Edit", "tool_input": {"file_path": "/path/to/a.md"}}' \
  | /Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh
```

- 何も出ないときは、設定ファイル（`~/Library/Application Support/local.with-editor.desktop/settings.json`）の `port` と `token` が接続情報のウィンドウの値と同じかを確かめる

---

[マニュアルの目次](README.md)
