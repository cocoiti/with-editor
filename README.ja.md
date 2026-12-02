# with-editor

[English](README.md) | 日本語

この文書は [README.md](README.md)（英語）の翻訳です。英語の版が正で、食い違うときは英語の版に合わせます。

人間と AI エージェントが同じ文書を同時に編集できるエディタです。macOS のデスクトップアプリで開いた Markdown・テキスト・CSV/TSV のファイルを、Claude Code などのエージェントが MCP のツールで読み書きできます。エージェントの編集は誰が書いたか分かる形で現れ、1 件ずつ取り消せます。

マニュアル: [English](docs/manual/en/README.md) | [日本語](docs/manual/ja/README.md)。変更の履歴: [CHANGELOG](CHANGELOG.md)。アプリの開発の仕方: [docs/development.md](docs/development.md)。AI エージェントは [docs/agents.ja.md](docs/agents.ja.md)（英語が正: [docs/agents.md](docs/agents.md)）を読んでください。

## できること

- Markdown・テキストの編集（タブ・検索と置換・印刷・Markdown のプレビュー（Mermaid の図を含む）・フォルダのサイドバー）。CSV・TSV は表のセルとして編集
- エージェントが MCP のツールで、開いている文書を読み、あなたが入力している最中でも編集する。編集は衝突せずにあなたの編集と混ざる
- エージェントごとの色で編集が強調され、確認済みにしたり 1 件ずつ取り消したりできる
- 文書のウィンドウのチャットの欄でエージェントに頼み、コメントで範囲について相談できる
- 開いている文書のファイルを Claude Code が裏で書き換えないようにする（[フック](docs/manual/ja/claude-code-hook.md)）

保存できるのはあなただけです。エージェントは保存できず、未保存の変更があるかを知らされます。動くのは Apple シリコンの Mac（macOS のみ）の macOS 11（Big Sur）以降です。確かめたのは macOS 15 と 26 です。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/agent-edits-dark.png">
  <img alt="with-editor のウィンドウ。エージェント claude-code の編集が強調された Markdown の文書と、右のサイドバーの「エージェントの編集」の一覧（取り消しのボタン付き。画面の表示は英語）" src="docs/images/agent-edits-light.png">
</picture>

## インストール

```sh
brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor
brew trust --cask cocoiti/with-editor/with-editor
brew install --cask with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

新しい Homebrew は、信頼していない tap の cask を読み込まないので、先に `brew trust` を実行します（`brew trust` がない Homebrew では、その行は飛ばしてください）。with-editor は Apple の署名と公証を受けていないので、上の `xattr` で quarantine の属性を外すまで、macOS がダウンロードしたアプリを止めます。[リリースのページ](https://github.com/cocoiti/with-editor/releases)の DMG からもインストールできます。詳しい手順・更新・アンインストールは [インストール](docs/manual/ja/install.md)。cask は `wedt` コマンドも PATH に入れるので、ターミナルから `wedt a.md`・`wedt .` でファイル・フォルダを開けます。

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

### Claude Code に with-editor のスキルを入れる

アプリには、チャットを使うとき・新しい名称未設定の文書で下書きするとき・ファイルを一緒に直すとき（`wedt {ファイル}` で開き、ファイルを書き換えずに MCP のツールで編集する）の使い分けをエージェントに伝える Claude Code のスキルを同梱しています。`wedt skill install`（すべてのプロジェクト。`~/.claude/skills/with-editor/`）か `wedt skill install --project`（今の git のリポジトリの `.claude/skills/with-editor/`）で入れ、`wedt skill uninstall` で消します。詳しくは [MCP の接続](docs/manual/ja/mcp.md#claude-code-の-with-editor-のスキル)。

### 保存しないで会話する

「ファイル」の「新規作成」（Cmd+N）で名称未設定の文書を開きます。エージェントは、ほかの開いている文書と同じように読み書きできます（`list_documents` では名前が `名称未設定`。保存するまでファイルはできません）。エージェントと考えをまとめたり下書きをしたりして、残すかはあとで決められます。

### チャットで頼む

「表示」の「チャット」（Ctrl+Cmd+I）でウィンドウの右端にチャットの欄を出し、頼みを書きます。エージェントは `read_chat_messages` かイベントの流れで受け取り、`post_chat_message` で返事を書きます。何も打たずに、見ている文書と選んだ範囲を知らせるには、範囲を選んで「編集」の「エージェントに知らせる」（Cmd+Shift+Enter）を選びます。[チャットとイベントの流れ](docs/manual/ja/chat.md)を参照。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/chat-dark.png">
  <img alt="ウィンドウの右端のチャットの欄。あなたの頼みと claude-code の返事が、エージェントが編集した文書の隣に並ぶ（画面の表示は英語）" src="docs/images/chat-light.png">
</picture>

### コメントで相談する

範囲を選んで「コメントを追加」（Cmd+Shift+K）を選ぶと、その範囲にスレッドができます。エージェントは未解決のスレッドを見て、返信や解決ができます。コメントは右のサイドバーにあります。

### エージェントの色と取り消し

エージェントの名前ごとに、アプリが動いている間は決まった 1 色（8 色の中から）が付き、見分けられます。接続し直しても同じ色です。エージェントの編集はその色で強調され、右のサイドバーの一覧で確認済みにしたり、1 件ずつ取り消したりできます（「編集」の「取り消す」）。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/table-dark.png">
  <img alt="表として開いた TSV。claude-code が変えた 2 つのセルが強調され、右のサイドバーの一覧に出る（画面の表示は英語）" src="docs/images/table-light.png">
</picture>

## よくある質問

**macOS が「壊れている」「開けない」と言う。** `xattr -dr com.apple.quarantine /Applications/with-editor.app` を流してからもう一度開いてください。

**Intel の Mac・Windows・Linux で動く？** 動きません。macOS 11 以降の Apple シリコンの Mac だけです。

**エージェントがつながらない（401・403・ポートのエラー）。** [トラブルの対処](docs/manual/ja/troubleshooting.md)を見てください。トークンを作り直したら登録し直しが要ります。

**エージェントがファイルを保存できる？** できません。保存できるのはあなただけです。

**ツールの結果が日本語なのはなぜ？** MCP のツールの説明・結果・エラーの文は、アプリの言語にかかわらず日本語です。

**設定とデータはどこ？** `~/Library/Application Support/local.with-editor.desktop/`（[設定とデータ](docs/manual/ja/settings-and-data.md)）。

## エージェント向け

with-editor の MCP サーバを使う AI エージェントは、まず [docs/agents.ja.md](docs/agents.ja.md)（英語が正: [docs/agents.md](docs/agents.md)）を読んでください。要点: これらの文書は人間が開いていて、今も入力している最中かもしれません。1 つの MCP のセッションを使い回し、終わったら `DELETE /mcp` で終える。まず `list_documents` を呼ぶ。`read_document` で読み、編集のときはその `version` を `baseVersion` に渡す。`CONFLICT` なら読み直す。保存はできず、開いている文書のファイルを直接書き換えない。

Claude Code では、同じ内容をスキルとして `wedt skill install` で入れられます（1 つのリポジトリだけなら `--project`。消すときは `wedt skill uninstall`）。短いやり取りはチャット、下書きは `create_untitled_document`、ファイルは `wedt {ファイル}` で開いて MCP のツールで直す、と作業の場所を選びます。

## フィードバック

初めての版なので、粗いところがあるはずです。不具合や要望は [GitHub の Issues](https://github.com/cocoiti/with-editor/issues) へお寄せください。

## ライセンス

[MIT](LICENSE)
