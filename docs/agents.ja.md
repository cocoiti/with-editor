# エージェント向けの with-editor

[English](agents.md) | 日本語

この文書は [agents.md](agents.md)（英語）の翻訳です。英語の版が正で、食い違うときは英語の版に合わせます。

with-editor の MCP サーバを使う AI エージェント向けのページです。正確な振る舞いは SPEC にあります: [mcp.md](spec/mcp.md)・[chat.md](spec/chat.md)・[table.md](spec/table.md)・[comments.md](spec/comments.md)・[agent-edits.md](spec/agent-edits.md)。

これらの文書は人間が with-editor のアプリで開いていて、今も入力している最中かもしれません。あなたの編集はすぐ文書に入り、人間の画面に出ます。

## 接続

アプリは MCP サーバ（Streamable HTTP）を `http://127.0.0.1:{ポート}/mcp`（既定のポートは `39217`）で持ちます。待ち受けは 127.0.0.1 だけで、すべてのリクエストに `Authorization: Bearer {トークン}` が要ります。URL・トークン・Claude Code の登録のコマンドは、人間が開始ウィンドウか「with-editor」の「MCP の接続情報」からコピーできます。ポートとトークンは `~/Library/Application Support/local.with-editor.desktop/settings.json` にもあります。

Claude Code では 1 回だけ登録します:

```sh
claude mcp add --transport http with-editor http://127.0.0.1:{ポート}/mcp --header "Authorization: Bearer {トークン}"
```

401 はトークンが違うか作り直されたということです。新しいトークンで登録し直します。ブラウザのページからのリクエスト（`Origin` が `http://127.0.0.1:{ポート}`・`http://localhost:{ポート}` でないもの）は 403 になります。

## セッションと名前

- 1 つの MCP のセッションを使い回す。`initialize` は 1 回だけ呼んで `Mcp-Session-Id` を保ち、呼ぶたびに初期化しない。リクエストが 10 分ないとセッションは終わり、トークンを作り直したときとアプリを終了したときはすべてのセッションが終わる
- 終わるときは、`Mcp-Session-Id` を付けた HTTP の `DELETE /mcp` でセッションを終える
- 名前は `clientInfo.name` の前後の空白を除いたもの（空なら `agent`）。役が分かるもの（`claude-code`・`reviewer` など）にする。カーソル・編集・チャットのメッセージ・コメントに出る
- 色は名前ごとに 1 つ決まり、接続し直してもアプリを終了するまで変わらない。同じ名前のセッションが同時にあるときは同じ色で、`名前 #2`・`名前 #3` と出る

## 最初に呼ぶもの

1. `list_documents` はアプリで開いている文書を開いた順に返す: `documentId`・`path`・`name`・`lineCount`・`kind`（`"text"` か `"table"`）・`unsaved`・`version`・`active`・`focused`。`focused: true` は人間が最後に見ていた文書
2. `read_document`（`documentId` か `path`、任意で `startLine`・`endLine`）で読む。`content` は 1 行ずつ `{行番号}\t{行の内容}`。見出しは `get_outline`、CSV/TSV は `read_table`
3. 結果の `version` を控える。編集のときに `baseVersion` として渡す

文書は `documentId`（`doc-1` など）か絶対パスの `path` の、どちらか 1 つで指します。`documentId` はファイルの名前の変更・移動では変わりませんが、アプリを起動し直すと意味を失います。触れるのは開いている文書だけで（ほかは `NOT_OPEN`）、MCP のツールではファイルを開く・作ることはできません（人間か、あなたが `wedt` のコマンドでアプリに開けます）。

## テキストの編集

- `replace_text`: `oldText` を `newText` にする。`oldText` はちょうど 1 か所に一致しなければならない（大文字・小文字と空白も区別する）。`newText` が空なら消す
- `insert_text`: `text` と、位置をちょうど 1 つ: `before`・`after`（ちょうど 1 か所に一致するアンカーのテキスト）、`at`（`"start"` か `"end"`）、`sectionEnd`（見出し。その節の本文の末尾に入れる）
- `replace_section`: `heading` の下の本文を置き換え、見出しの行は残す。見出しはパスの末尾の部分でよい（`リスク`・`企画 > リスク` など）

編集のたびに `baseVersion`（読んだ `version`）を渡します。その版のあとにほかの人が書く範囲を変えていると `CONFLICT` が返り、何も書かれません。読み直してやり直します。版が古いだけでは断られず、人間が別の所を打ち続けていても書けます。成功した編集は新しい `version` を返すので、次の `baseVersion` に使えます。

ほかのエラーは次にどうするかを書いて返します: `NOT_FOUND`・`AMBIGUOUS`（0 か所・2 か所以上に一致した。読み直すか前後の文を足す）、`HEADING_NOT_FOUND`・`HEADING_AMBIGUOUS`（`get_outline` で確かめる）、`INVALID_ARGUMENT`、`UNSUPPORTED_DOCUMENT`（テキストに表のツール、表に見出しのツールを使った）。

## 表の編集（CSV/TSV）

`kind: "table"` の文書もテキストとして読み書きできますが、表のツールのほうが安全です:

- `read_table` は 1 から数える行・列の番号の `rows` と、`rowCount`・`columnCount`・`version` を返す
- `set_cells`: `cells: [{"row", "column", "oldValue", "value"}]`。各セルは、今の値が `oldValue` と同じときだけ書く
- `insert_rows`・`delete_rows` と `insert_columns`・`delete_columns` は、行を今の値の並び（`values`）で、列を 1 行目の値（`firstRowValue`）で照合する

照合した値が 1 つでも違えば何も書かれず `VALUE_MISMATCH` が返ります。`read_table` で読み直します。`baseVersion` はテキストと同じに働きます。

## チャット

人間は文書のウィンドウのチャットの欄からあなたに書きます。

- `read_chat_messages` は、まだ受け取られていない（どのエージェントにも）人のメッセージを古い順に最大 100 件返す（続きがあれば `hasMore`）。`includeReceived: true` なら、エージェントのメッセージも含めた履歴の最新の 100 件
- `post_chat_message` に `text`（1〜10000 文字）を渡して返事を書く。文書は変えない
- メッセージには送った時点の `openDocuments`・`focusedDocumentId` が付く。`version` はないので、編集の前に文書を読み直す

問い合わせを繰り返さずに新しいメッセージを待つには、イベントの流れをつないでおきます:

```sh
curl -N -H "Authorization: Bearer {トークン}" http://127.0.0.1:{ポート}/events | grep --line-buffered "^data: "
```

Claude Code では Monitor で流します。`data:` の行が 1 つのイベントの JSON で、`type` は `chat.message`（`message` 付き）か、`comment.added`・`comment.replied`・`comment.resolved`・`comment.reopened`（`thread` 付き）です。届くのは人間の操作だけで、エージェントの操作は届きません。

人間がメニューの「編集」の「エージェントに知らせる」（Cmd+Shift+Enter）を選ぶと、`message.text` が空の `chat.message` が届きます。「これを見て」の合図です。`message.focusedDocumentId` の文書を読み、`message.selection` が `null` でなければ、その範囲（`startLine`・`startColumn`・`endLine`・`endColumn` と選んだ `text`）を見ます。

## コメント

- `list_comments`（任意で 1 つの文書に絞る。解決済みも含めるなら `includeResolved: true`）は、付けたときの文・今の文・行の範囲・コメントを持つスレッドを返す
- `add_comment` に `anchorText`（ちょうど 1 か所に一致）と `text` を渡すと、その範囲にスレッドを作る。本文は変えない
- `reply_comment` に `threadId` と `text` を渡して返信する（解決済みなら開き直す）。`resolve_comment` で解決する

スレッドはメモリにだけあり、文書を閉じると消えます。

## ファイルを作らずに話す

人間はメニューの「ファイル」の「新規作成」（Cmd+N）で名称未設定の文書を開けます。`list_documents` に `path: null`、`名称未設定` などの名前（アプリの表示の言語に依らず日本語）で出ます。その `documentId` で、ほかの文書と同じく読み・編集・コメントができます。人間が保存するまでファイルにならないので、一緒に考えたり下書きしたりする場所に使えます。

エージェントも `create_untitled_document` で作れます。任意の `text` を最初の本文（Markdown）として渡せ、ファイルは作らず、`documentId`・`name`・`version` を返します。`path` はないので、その `documentId` で読み書きし、すぐ編集するなら `version` を `baseVersion` に渡します。新しいタブは人間が最後に使っていたウィンドウに開き、アプリを前面に出さないので、作ったことをチャットで人間に伝えます。最初の `text` は、人間が取り消せるエージェントの編集の 1 つとして出ます。保存はできず、どこに保存するかは人間が決めます。

## やってはいけないこと

- 保存しようとしない。保存のツールはなく、保存するのは人間だけ。あなたの編集は人間が保存したときにファイルに入る
- ディスクのファイルがアプリの内容と同じだと思わない。`unsaved` が `true` のとき、ファイルはアプリの内容より古いので、ファイルを読む・テストを流す・`git diff` を見ても最新の文は見えない。MCP のツールで読む
- 開いている文書のファイルを `Edit`・`Write` などのファイルのツールで書き換えない。人間がフックを設定していれば Claude Code のフックが止める。MCP のツールを使う
- 古いチャットのメッセージやほかの文書の `version` を `baseVersion` に渡さない
- 呼ぶたびに新しいセッションを開かない。終わったセッションを開いたままにしない

## 作業の場所を選ぶ

- 短いやり取り: チャット（`read_chat_messages`・`post_chat_message` とイベントの流れ）を使う。そのためにファイルも文書も作らない
- 一緒に下書きする: `create_untitled_document` で名称未設定の文書を作り、その `documentId` で作業する。ファイルは作らず、保存は人間が行う
- ファイルを一緒に直す: シェルで `wedt {ファイル}` を実行してアプリに開かせ、`list_documents` で見つけて MCP のツールで編集する。`Edit`・`Write` でファイルを書かない

with-editor のツールが見えないときは、アプリを開く（`wedt` を引数なしで実行する）ことと、上の「接続」のコマンドで MCP のサーバを登録することを人間に頼む。

## Claude Code のスキル

アプリは、この内容を Claude Code のスキル `with-editor`（`Contents/Resources/skills/with-editor/SKILL.md`。リポジトリでは `scripts/skills/with-editor/SKILL.md`。英語）として同梱しています。人間がコマンド `wedt` で入れます:

```sh
wedt skill install            # ~/.claude/skills/with-editor/SKILL.md
wedt skill install --project  # 今の git のリポジトリのいちばん上（なければ今のフォルダ）の .claude/skills/with-editor/SKILL.md
wedt skill uninstall          # 消す（リポジトリのものは --project を付ける）
```

違う中身の `SKILL.md` がすでにあるとき、`wedt skill install` は端末なら上書きの前に聞き、端末でなければ `--force` がない限り終了コード 1 で止まります。スキルは MCP のサーバを登録しません。

## Claude Code での最小の流れ

1. `claude mcp add` で 1 回だけ登録する（上）
2. Monitor で `curl -N ... /events` を流し、`chat.message` を待つ
3. `list_documents` を呼び、`message.focusedDocumentId` で `read_document` を呼んで `version` を控える
4. その `documentId`・`at: "end"`・`text`・`baseVersion` を付けて `insert_text` を呼ぶ。`CONFLICT` なら 3 に戻る
5. 何を変えたかを短く書いて `post_chat_message` を呼ぶ
