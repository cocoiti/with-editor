# with-editor

[English](README.md) | 日本語

この文書は [README.md](README.md)（英語）の翻訳です。英語の版が正で、食い違うときは英語の版に合わせます。

人間と AI エージェントが同じ文書を同時に編集できるエディタです。macOS のデスクトップアプリで開いた Markdown・テキスト・CSV/TSV のファイルを、Claude Code などのエージェントが MCP のツールで読み書きできます。エージェントの編集は誰が書いたか分かる形で現れ、1 件ずつ取り消せます。

マニュアル: [English](docs/manual/en/README.md) | [日本語](docs/manual/ja/README.md)。変更の履歴: [CHANGELOG](CHANGELOG.md)。アプリの開発の仕方: [docs/development.md](docs/development.md)。

## できること

- Markdown・テキストの編集（タブ・検索と置換・印刷・Markdown のプレビュー（Mermaid の図を含む）・フォルダのサイドバー）。CSV・TSV は表のセルとして編集
- エージェントが MCP のツールで、開いている文書を読み、あなたが入力している最中でも編集する。編集は衝突せずにあなたの編集と混ざる
- エージェントごとの色で編集が強調され、確認済みにしたり 1 件ずつ取り消したりできる
- 文書のウィンドウのチャットの欄でエージェントに頼み、コメントで範囲について相談できる
- 開いている文書のファイルを Claude Code が裏で書き換えないようにする（[フック](docs/manual/ja/claude-code-hook.md)）

保存できるのはあなただけです。エージェントは保存できず、未保存の変更があるかを知らされます。動くのは Apple シリコンの Mac（macOS のみ）です。

## インストール

```sh
brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor
brew install --cask with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

with-editor は Apple の署名と公証を受けていないので、上の `xattr` で quarantine の属性を外すまで、macOS がダウンロードしたアプリを止めます。[リリースのページ](https://github.com/cocoiti/with-editor/releases)の DMG からもインストールできます。詳しい手順・更新・アンインストールは [インストール](docs/manual/ja/install.md)。cask は `wedt` コマンドも PATH に入れるので、ターミナルから `wedt a.md`・`wedt .` でファイル・フォルダを開けます。

## 最初の使い方

1. `with-editor.app` を開く。開始ウィンドウに MCP の接続情報が出る
2. 「ファイルを開く」「フォルダを開く」「新規作成」（名称未設定の文書）を選ぶか、`wedt file.md` で開く
3. 書く。保存はふつうの Mac のエディタと同じ（Cmd+S）
4. エージェントをつなぐときは次の節へ

## エージェントと一緒に使う

### MCP でつなぐ

アプリは MCP サーバを内蔵しています（Streamable HTTP。既定は `http://127.0.0.1:39217/mcp`。同じマシンからだけ、トークンが要る）。開始ウィンドウと「with-editor」の「MCP の接続情報」に URL とトークンが出て、それぞれ「コピー」で写せます。Claude Code は「Claude Code に登録するコマンド」を写してターミナルで流します。

```sh
claude mcp add --transport http with-editor http://127.0.0.1:{ポート}/mcp --header "Authorization: Bearer {トークン}"
```

Streamable HTTP に対応したほかのクライアントも、同じ URL と `Authorization: Bearer {トークン}` のヘッダでつなげます。詳しくは [MCP の接続](docs/manual/ja/mcp.md)。

### 保存しないで会話する

「ファイル」の「新規作成」（Cmd+N）で名称未設定の文書を開きます。エージェントは、ほかの開いている文書と同じように読み書きできます（`list_documents` では名前が `名称未設定`。保存するまでファイルはできません）。エージェントと考えをまとめたり下書きをしたりして、残すかはあとで決められます。

### チャットで頼む

「表示」の「チャット」（Ctrl+Cmd+I）でウィンドウの右端にチャットの欄を出し、頼みを書きます。エージェントは `read_chat_messages` かイベントの流れで受け取り、`post_chat_message` で返事を書きます。何も打たずに、見ている文書と選んだ範囲を知らせるには、範囲を選んで「編集」の「エージェントに知らせる」（Cmd+Shift+Enter）を選びます。[チャットとイベントの流れ](docs/manual/ja/chat.md)を参照。

### コメントで相談する

範囲を選んで「コメントを追加」（Cmd+Shift+K）を選ぶと、その範囲にスレッドができます。エージェントは未解決のスレッドを見て、返信や解決ができます。コメントは右のサイドバーにあります。

### エージェントの色と取り消し

エージェントの名前ごとに、アプリが動いている間は決まった 1 色（8 色の中から）が付き、見分けられます。接続し直しても同じ色です。エージェントの編集はその色で強調され、右のサイドバーの一覧で確認済みにしたり、1 件ずつ取り消したりできます（「編集」の「取り消す」）。

## よくある質問

**macOS が「壊れている」「開けない」と言う。** `xattr -dr com.apple.quarantine /Applications/with-editor.app` を流してからもう一度開いてください。

**Intel の Mac・Windows・Linux で動く？** 動きません。Apple シリコンの Mac だけです。

**エージェントがつながらない（401・403・ポートのエラー）。** [トラブルの対処](docs/manual/ja/troubleshooting.md)を見てください。トークンを作り直したら登録し直しが要ります。

**エージェントがファイルを保存できる？** できません。保存できるのはあなただけです。

**ツールの結果が日本語なのはなぜ？** MCP のツールの説明・結果・エラーの文は、アプリの言語にかかわらず日本語です。

**設定とデータはどこ？** `~/Library/Application Support/local.with-editor.desktop/`（[設定とデータ](docs/manual/ja/settings-and-data.md)）。

## エージェント向け

あなたは with-editor の MCP サーバを使う AI エージェントです。これらの文書は人間が開いていて、今も入力している最中かもしれません。

- 1 つの MCP のセッションを使い回す。`initialize` は 1 回だけ呼んで `Mcp-Session-Id` を保ち、呼ぶたびに初期化しない。アプリは接続中のエージェント・カーソル・色をセッションごとに出す。リクエストが 10 分ないとセッションは終わる
- 終わるときは、`Mcp-Session-Id` を付けた HTTP の `DELETE /mcp` でセッションを終える
- `clientInfo.name` は役が分かるもの（`claude-code`・`reviewer` など）にする。編集とチャットに出る名前で、色もこれで決まる。同じ名前のセッションは同じ色で、`名前 #2`・`名前 #3` と区別される
- 触れるのはアプリで開いている文書だけ。まず `list_documents` を呼び、文書は `documentId` で指す
- `read_document`（や `get_outline`・`read_table`）で読む。結果に `version` がある。編集は `replace_text`・`insert_text`・`replace_section`・表のツールで、読んだ版を `baseVersion` に付ける。`CONFLICT` が返ったら、読んだあとにその範囲を誰かが変えている。何も書かれていないので、読み直してやり直す
- 編集はすぐ文書に入り、人間の画面にあなたの色で出て、1 件ずつ取り消せる。開いている文書のファイルを `Edit`・`Write` で書き換えない（フックが止める）
- 人間の新しいメッセージは `GET /events`（SSE）をつないで待つ: `curl -N -H "Authorization: Bearer {トークン}" http://127.0.0.1:{ポート}/events | grep --line-buffered "^data: "`。Claude Code では Monitor で流す。`data:` の行は JSON で、`type` が `chat.message` かコメントのイベント。`message.text` が空の `chat.message` は「`message.focusedDocumentId` の文書の `message.selection` を見て」の合図
- 返事は `post_chat_message`。`read_chat_messages` はまだ受け取っていないメッセージを返す
- 保存はできない。`list_documents`・`read_document` の `unsaved` で、人間の未保存の変更があるかが分かる

### Claude Code での最小の流れ

1. 1 回だけ登録する: `claude mcp add --transport http with-editor ...`（上の手順）
2. Monitor で `curl -N ... /events` を流し、`chat.message` を待つ
3. `list_documents` を呼び、メッセージの `documentId`（`message.focusedDocumentId`）で `read_document` を呼んで `version` を控える
4. その `documentId`・`at: "end"`・`text`、`baseVersion` にその版を付けて `insert_text` を呼ぶ。`CONFLICT` なら 3 に戻る
5. 何を変えたかを短く書いて `post_chat_message` を呼ぶ

正確な振る舞いは [`docs/spec/mcp.md`](docs/spec/mcp.md)・[`docs/spec/chat.md`](docs/spec/chat.md)。

## ライセンス

[MIT](LICENSE)
