# MCP サーバ

## 概要
アプリは MCP サーバを内蔵し、起動している間 `http://127.0.0.1:{ポート}/mcp` で Streamable HTTP の接続を待ち受ける（内蔵・Streamable HTTP。stdio は扱わない。[ADR](../adr/2026-11-28-mcp-builtin-streamable-http.md)）。位置はテキストのアンカーと見出しのパスで指定する（[ADR](../adr/2026-11-28-mcp-text-anchor-positioning.md)）。エージェントは、アプリで開いている文書の一覧・読み取り・目次と、テキストの置き換え・挿入・節の置き換えができる。この領域は、接続の規則・セッションとエージェントの名前・ツールの入出力とエラーを扱う。

ポートとトークンの設定は [app.md](app.md)、編集が同時の変更とどう収束するかは [sync.md](sync.md)、編集が人間にどう見えるかは [agent-edits.md](agent-edits.md) で扱う。

## 用語
| 用語 | 意味 |
|---|---|
| セッション | 1 つのエージェントの MCP の接続。初期化（`initialize`）で始まり、エージェントが終了を送るか、10 分リクエストがないと終わる（仮定） |
| エージェントの名前 | 初期化で送られた `clientInfo.name`。同じ名前のセッションが同時にあるときは、後から始まった方に ` #2`・` #3` … を付ける。`clientInfo.name` が空なら `agent` |
| `path` | 文書を指すファイルの絶対パス（[files.md](files.md) の「パス」）。シンボリックリンクや `..` を含んでも、解決した先が開いている文書なら同じ文書を指す |
| 見出し | Markdown の ATX 見出し（行頭の `#`〜`######` と空白に続く文）。フェンス（```` ``` ````・`~~~`）で囲んだコードの中の行は見出しにしない。Setext 見出し（下線の `===`・`---`）は扱わない（仮定） |
| 見出しのパス | 見出しを上位の見出しから ` > ` でつないだもの（例 `企画 > リスク`） |
| 節の本文 | 見出しの次の行から、次の同じかより上のレベルの見出しの手前（なければ文書の末尾）まで |

## 振る舞い

### 接続
- 待ち受けるのは 127.0.0.1 だけ。ほかのマシンからは接続できない
- すべてのリクエストに `Authorization: Bearer {トークン}`（[app.md](app.md)）が要る。ない・違うときは HTTP 401 を返す
- `Origin` ヘッダがあり、それが `http://127.0.0.1:{ポート}`・`http://localhost:{ポート}` のどちらでもないときは、HTTP 403 を返す（ブラウザのページからの接続を防ぐ）。`Origin` がないリクエストは受け付ける
- `Host` ヘッダが `127.0.0.1:{ポート}`・`localhost:{ポート}` のどちらでもないときは、HTTP 403 を返す
- 複数のセッションが同時に接続できる

### 文書の範囲
- ツールで扱えるのは、アプリで開いている文書だけ。開いていないパスを指したら `NOT_OPEN` のエラーにする。エージェントがファイルを開く・作るツールはない（[ADR](../adr/2026-11-28-single-human-local-agents.md)）

### ツール
ツールの結果は JSON を 1 つの text の内容として返し、同じものを `structuredContent` にも入れる。行番号は 1 から数える。

| ツール | 入力 | 成功の結果 |
|---|---|---|
| `list_documents` | なし | `{"documents": [{"path", "name", "lineCount"}]}`。`name` はファイル名。開いた順 |
| `read_document` | `path`、任意で `startLine`・`endLine`（両端を含む） | `{"path", "lineCount", "content"}`。`content` は各行を `{行番号}\t{行の内容}` にして改行でつないだもの。範囲の指定がなければ全体 |
| `get_outline` | `path` | `{"headings": [{"level", "text", "line", "path"}]}`。文書の中の順 |
| `replace_text` | `path`・`oldText`・`newText` | `{"editId", "startLine", "endLine"}`。編集後に `newText` が入った範囲の行（`newText` が空なら、消した位置の行を `startLine`・`endLine` の両方に） |
| `insert_text` | `path`・`text`・位置（下の 5 つのうちちょうど 1 つ） | 同上（`text` が入った範囲） |
| `replace_section` | `path`・`heading`・`content` | 同上（`content` が入った範囲） |

- `replace_text`: 今の本文で `oldText` に完全に一致する箇所を探す。ちょうど 1 か所なら `newText` に置き換える。`oldText` は空にできない
- `insert_text` の位置: `before`（アンカーのテキスト。その直前に入れる）・`after`（その直後に入れる）・`at`（`"start"` で文書の先頭、`"end"` で末尾）・`sectionEnd`（見出しのパス。その節の本文の末尾に入れる）。アンカーはちょうど 1 か所に一致しなければならない
- `replace_section`: `heading` は見出しのパスの全体か、末尾の部分（例 `リスク` は `企画 > リスク` に当たる）。ちょうど 1 つの見出しに当たったら、その節の本文を `content` に置き換える。見出しの行は残す。`content` が改行で終わらず、後ろに見出しが続くときは、改行を 1 つ足す
- `sectionEnd` の見出しの指定は `replace_section` の `heading` と同じ規則
- 入力のテキストの CRLF は LF にしてから扱う
- 成功した編集は、エージェントの編集として記録する（[agent-edits.md](agent-edits.md)）。読み取りのツールは記録しない

### エラー
エラーは `isError: true` のツールの結果で返し、文書は変えない。text の内容は `{コード}: {説明と、次にどうすればよいか}` の形にする。

| コード | いつ | 説明に入れること |
|---|---|---|
| `NOT_OPEN` | `path` が開いている文書でない | `list_documents` で開いている文書を確かめること |
| `NOT_FOUND` | `oldText`・アンカーがどこにも一致しない | `read_document` で読み直すこと |
| `AMBIGUOUS` | `oldText`・アンカーが 2 か所以上に一致する | 一致した数と、前後の文を足して 1 か所にすること |
| `HEADING_NOT_FOUND` | 見出しが見つからない | `get_outline` で見出しを確かめること |
| `HEADING_AMBIGUOUS` | 見出しが 2 つ以上に当たる | 当たった見出しのパスの一覧と、親の見出しを足すこと |
| `INVALID_ARGUMENT` | 入力が足りない・形が違う（`oldText` が空、位置が 0 個か 2 個以上、行の範囲が逆、など） | どの入力がどう違うか |

## 受け入れ条件
- **MCP-001**: 正しいトークンで初期化したとき成功し、`tools/list` に `list_documents`・`read_document`・`get_outline`・`replace_text`・`insert_text`・`replace_section` の 6 つが出る
- **MCP-002**: `Authorization` がない、または違うトークンのリクエストは HTTP 401 になる
- **MCP-003**: 正しいトークンでも `Origin: https://example.com` を付けたリクエストは HTTP 403 になる。`Origin` を付けないリクエストは成功する
- **MCP-004**: `/Users/u/a.md` と `/Users/u/b.md` をこの順に開いているとき、`list_documents` が `a.md`・`b.md` の順に `path`・`name`・`lineCount` を返す
- **MCP-005**: 中身が `一\n二\n三\n` の文書に `read_document` を `startLine: 2`・`endLine: 3` で呼んだとき、`content` が `2\t二\n3\t三`、`lineCount` が 3 になる
- **MCP-006**: `# 企画\n## 目的\n本文\n## リスク\n\`\`\`\n# コード\n\`\`\`\n` に `get_outline` を呼んだとき、見出しが `企画`（level 1・line 1・path `企画`）・`目的`（2・2・`企画 > 目的`）・`リスク`（2・4・`企画 > リスク`）の 3 つになり、コードの中の `# コード` は入らない
- **MCP-007**: `replace_text` で 1 か所だけにある `古い文` を `新しい文` にしたとき、文書とウィンドウの該当箇所が `新しい文` になり、`editId` と入った行の `startLine`・`endLine` が返る
- **MCP-008**: `replace_text` の `oldText` が文書にないとき `NOT_FOUND`、3 か所にあるとき説明に `3` を含む `AMBIGUOUS` のエラーになり、どちらも文書は変わらない
- **MCP-009**: `insert_text` を `after: "## 目的\n"`・`text: "追加\n"` で呼んだとき、`## 目的` の次の行に `追加` が入る。`at: "end"` では文書の末尾に入る
- **MCP-010**: `insert_text` に `before` と `at` を両方渡したとき、`INVALID_ARGUMENT` のエラーになり文書は変わらない
- **MCP-011**: MCP-006 の文書に `replace_section` を `heading: "目的"`・`content: "新しい目的\n"` で呼んだとき、2 行目の `## 目的` は残り、その下の `本文` だけが `新しい目的` になり、`## リスク` 以降は変わらない
- **MCP-012**: `# A\n## まとめ\nx\n# B\n## まとめ\ny\n` に `heading: "まとめ"` で `replace_section` を呼んだとき、`A > まとめ` と `B > まとめ` を挙げた `HEADING_AMBIGUOUS` のエラーになる。`heading: "B > まとめ"` なら `y` だけが置き換わる
- **MCP-013**: `insert_text` を `sectionEnd: "企画 > 目的"` で呼んだとき、`本文` の行の次（`## リスク` の手前）に入る
- **MCP-014**: 開いていない `/Users/u/c.md` を `read_document` で指したとき、`NOT_OPEN` のエラーになる
- **MCP-015**: `/Users/u/link.md` が開いている `/Users/u/a.md` へのシンボリックリンクのとき、`read_document` を `path: "/Users/u/link.md"` で呼ぶと `a.md` の内容が返る
- **MCP-016**: `clientInfo.name` が `claude-code` のセッションが 2 つ同時にあるとき、エージェントの名前が `claude-code` と `claude-code #2` になる（[agent-edits.md](agent-edits.md) の接続中の一覧で確かめる）
- **MCP-017**: `newText` に `a\r\nb` を渡した `replace_text` の結果、文書には `a\nb` が入る（CRLF のファイルでは保存のときに CRLF になる。[files.md](files.md)）
