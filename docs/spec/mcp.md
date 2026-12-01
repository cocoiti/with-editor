# MCP サーバ

## 概要
アプリは MCP サーバを内蔵し、起動している間 `http://127.0.0.1:{ポート}/mcp` で Streamable HTTP の接続を待ち受ける（内蔵・Streamable HTTP。stdio は扱わない。[ADR](../adr/2026-11-28-mcp-builtin-streamable-http.md)）。文書はファイルのパス（`path`）か、パスが変わっても変わらない文書の ID（`documentId`）で指す（[ADR](../adr/2026-11-29-mcp-address-documents-by-id.md)）。テキストの編集の位置はテキストのアンカーと見出しのパスで指定し（[ADR](../adr/2026-11-30-mcp-text-anchor-positioning.md)）、表のツールは行・列の番号と今の値の照合で指す。読み取りのツールは文書の版（`version`）を返し、テキストの編集のツールに任意の `baseVersion` を渡すと、その版のあとにほかの人が変えた範囲に重なる書き込みを `CONFLICT` で断る（[ADR](../adr/2026-11-29-mcp-edit-base-version-conflict.md)）。エージェントは、アプリで開いている文書の一覧・読み取り・目次と、ファイルを持たない名称未設定の文書の作成（[ADR](../adr/2026-12-02-agent-creates-untitled-document.md)）、テキストの置き換え・挿入・節の置き換え、表の文書（[table.md](table.md)）の表としての読み取りと、セルの書き換え・行と列の挿入と削除、チャットのメッセージの読み取りと返事の書き込み（[chat.md](chat.md)）、本文の範囲に付けるコメントのスレッドの読み取り・作成・返信・解決（[comments.md](comments.md)）ができる。同じ待ち受けで、エージェントへの通知を `http://127.0.0.1:{ポート}/events` の SSE（イベントの流れ。[chat.md](chat.md)）で出す。また同じ待ち受けの `http://127.0.0.1:{ポート}/hooks/claude-code/pre-tool-use` で Claude Code の PreToolUse のフックの問い合わせに答え、開いている文書への `Edit`・`Write` などによるファイルの直接の書き換えを止めて MCP のツールに誘導する（下の「Claude Code のフック」。[ADR](../adr/2026-11-29-claude-code-pre-tool-use-hook.md)）。この領域は、接続の規則・セッションとエージェントの名前・ツールの入出力とエラーを扱う。

ポートとトークンの設定は [app.md](app.md)、編集が同時の変更とどう収束するかは [sync.md](sync.md)、編集が人間にどう見えるかは [agent-edits.md](agent-edits.md) で扱う。

## 用語
| 用語 | 意味 |
|---|---|
| セッション | 1 つのエージェントの MCP の接続（`Mcp-Session-Id` で区別する）。細部は下の「セッション」 |
| エージェントの名前 | 初期化で送られた `clientInfo.name` の前後の空白を除いたもの。空なら `agent`。同じ名前のセッションが同時にあるときは、後から始まった方に ` #2`・` #3` … を付ける。細部は下の「エージェントの名前」 |
| `path` | 文書を指すファイルの絶対パス（[files.md](files.md) の「パス」）。シンボリックリンクや `..` を含んでも、解決した先が開いている文書なら同じ文書を指す。解決は、シンボリックリンクをたどれればたどった先、たどれなければ（ファイルが消えた後など）`.`・`..` を字句的に畳んだパスで、開いている文書のパスと比べる。名称未設定の文書（[files.md](files.md) の「新しく作る」）はパスを持たないので、`path` では指せない |
| 文書の ID（`documentId`） | 本体が開いた文書に振る `doc-{番号}`（例 `doc-1`）。細部は下の「文書の指し方」 |
| 行 | 文書を改行（LF）で区切ったもの。末尾の改行の後の空の部分は行に数えない（`一\n二\n三\n` は 3 行、`a` は 1 行、`a\n\n` は 2 行）。空の文書は 1 行（中身が空の 1 行目）と数える |
| 見出し | Markdown の ATX 見出し（行頭の `#`〜`######` と空白に続く文）。フェンス（```` ``` ````・`~~~`）で囲んだコードの中の行は見出しにしない。Setext 見出し（下線の `===`・`---`）は扱わない。細部は下の「見出しの判定」 |
| 見出しのパス | 見出しを上位の見出しから ` > ` でつないだもの（例 `企画 > リスク`） |
| 節の本文 | 見出しの次の行から、次の同じかより上のレベルの見出しの手前（なければ文書の末尾）まで |
| 版（`version`） | 本文の変更の通し番号（1 以上の整数）。アプリを起動してからのすべての文書の本文の変更で 1 つずつ進む。文書の版は、その文書の最後の変更（なければ開いたとき）の番号。細部は下の「版と重なりの確かめ」 |
| ほかの人の変更 | 編集のツールを呼んだセッションでないもの（人間・ほかのセッション・アプリの外）が入れた本文の変更。細部は下の「版と重なりの確かめ」 |

## 振る舞い

### 接続
- 待ち受けるのは 127.0.0.1 だけ。ほかのマシンからは接続できない
- `/mcp` へのすべてのリクエスト（POST・GET・DELETE）と `/events`（[chat.md](chat.md) の「イベントの流れ」）・`/hooks/claude-code/pre-tool-use`（下の「Claude Code のフック」）へのすべてのリクエストを、MCP・イベントの流れ・フックの問い合わせとして扱う前に `Host` → `Origin` → `Authorization` の順に検査し、最初に外れたもので応答する。`{ポート}` は、そのとき実際に待ち受けているポート
  - `Host` ヘッダが `127.0.0.1:{ポート}`・`localhost:{ポート}` のどちらでもない（ない場合を含む）ときは、HTTP 403、本文 `Forbidden: Host`（`text/plain`）を返す。ホスト名の大文字・小文字は区別しない
  - `Origin` ヘッダがあり、それが `http://127.0.0.1:{ポート}`・`http://localhost:{ポート}` のどちらとも完全に一致しないときは、HTTP 403、本文 `Forbidden: Origin`（`text/plain`）を返す（ブラウザのページからの接続を防ぐ）。`Origin: null` や `https://` で始まるものも拒否する。`Origin` がないリクエストは受け付ける
  - `Authorization: Bearer {トークン}`（[app.md](app.md)）が要る。ない・`Bearer ` の形でない・トークンが違うときは、HTTP 401、ヘッダ `WWW-Authenticate: Bearer`、本文 `Unauthorized`（`text/plain`）を返す。トークンの比較にかかる時間は、トークンのどこが違うかに依らない
- 検査はリクエストのたびに今のトークンで行う。トークンを作り直したら（[app.md](app.md)）、その直後のリクエストから新しいトークンだけを受け付ける
- `/mcp`・`/events`・`/hooks/claude-code/pre-tool-use` 以外のパスは、上の検査を通った後に HTTP 404 を返す
- 複数のセッションが同時に接続できる

### セッション
- セッションは初期化（`initialize`）が成功したときに始まる。セッションの ID（`Mcp-Session-Id`）・エージェントの名前・始まった時刻を持ち、始まった順に並ぶ
- 次のどれかで終わる。どの理由でも、1 つのセッションは 1 回だけ終わる
  - エージェントが終了を送る（`Mcp-Session-Id` を付けた HTTP の DELETE）
  - そのセッションのリクエストが 10 分ない
  - MCP サーバが止まる（アプリの終了・ポートの変更。[app.md](app.md)）
  - トークンを作り直す。その時点で、すべてのセッションが終わる
- セッションが始まった・終わったことは、接続中の一覧とカーソル（[agent-edits.md](agent-edits.md)）に伝わる
- ツールの呼び出しは、呼び出したセッションのエージェントの名前で記録する（[agent-edits.md](agent-edits.md)）

### エージェントの名前
- `clientInfo.name` の前後の空白（スペース・タブ・改行）を除いたものを名前にする。空になるとき（なし・空白だけを含む）は `agent`
- 同じ名前のセッションが同時にあるときは、番号を付けて区別する。番号なしの名前を使うセッションがなければ番号なし、あれば ` #2` 以上で使われていない最小の番号を付ける
- 始まったときに決めた名前は、そのセッションが終わるまで変えない（ほかのセッションが終わって番号が空いても付け直さない）

### 文書の範囲
- ツールで扱えるのは、アプリで開いている文書だけ。開いていないパス・文書の ID を指したら `NOT_OPEN` のエラーにする。エージェントがファイルを開く・作るツールはない（[ADR](../adr/2026-11-30-distribute-to-others-unsigned.md)）。エージェントが作れるのは、ファイルを持たない名称未設定の文書だけ（下の「create_untitled_document」）
- MCP のツールは開いている文書（エディタの中の内容）を操作するもので、ファイルを操作しない。エージェントが文書をファイルに保存するツールはなく、保存は人間が行う（[files.md](files.md) の「保存」、[ADR](../adr/2026-11-29-agent-cannot-save.md)）。エージェントの編集は、人間が保存するまでファイルに書かれない。名称未設定の文書（ファイルを持たない文書）は、エージェントも `create_untitled_document` で作れる（[ADR](../adr/2026-12-02-agent-creates-untitled-document.md)）が、保存はできない。ファイルにするのは人間の最初の保存だけ（[files.md](files.md) の「新しく作る」の「最初の保存」）

### 文書の指し方
文書を受けるツールは、ファイルのパス（`path`）か文書の ID（`documentId`）のどちらかで文書を指す（[ADR](../adr/2026-11-29-mcp-address-documents-by-id.md)）。

- 文書の ID は `doc-{番号}`（例 `doc-1`）。番号はアプリを起動してから文書を開いた（新しく作った・起動のときに控えから復元したを含む）順の通し番号で、1 から振る。画面と本体のやりとりで文書を指す ID と同じ値で、チャットのメッセージの `openDocuments`・`focusedDocumentId`（[chat.md](chat.md)）とコメントのスレッドの `documentId`（[comments.md](comments.md)）も同じ値を使う
- 文書を閉じても、その番号はほかの文書に振り直さない。同じファイルを閉じて開き直すと、新しい番号になる
- 文書のパスが変わっても（メニューの「別名で保存…」・「名称変更…」・「移動…」・`ファイルが見つかりません` の帯の「別の場所に保存」と、アプリの外での名前の変更・移動の追いかけ。[files.md](files.md) の「別名で保存と複製」「名称変更と移動」「名前の変更・移動を追いかける」）、文書の ID は変えない。「複製…」で開いた文書は別の文書で、新しい ID を振る。名称未設定の文書を最初の保存でファイルにしたときも、文書の ID は変えない
- 名称未設定の文書は `documentId` だけで指せる（`path` では指せない）。`documentId` で指せば、ファイルのある文書と同じく読み・編集・コメントのツールが使え、編集はエージェントの編集として記録する（[agent-edits.md](agent-edits.md)）。結果の `path` は `null`
- 文書の ID はアプリを終了したら意味を失う。起動し直したあとに前の起動の ID を渡すと、たまたま同じ番号の別の文書を指すことがある
- 入力に `path` を持つツール（`read_document`・`get_outline`・`replace_text`・`insert_text`・`replace_section`・`read_table`・`set_cells`・`insert_rows`・`delete_rows`・`insert_columns`・`delete_columns`・`add_comment`）は、`path` か `documentId` のちょうど 1 つを受ける。両方を渡したとき・どちらもないときは `INVALID_ARGUMENT`
- 任意で文書を絞るツール（`list_comments`）は、`path` か `documentId` のどちらか 1 つを受けられる。両方を渡したときは `INVALID_ARGUMENT`。どちらもなければ絞らない
- `documentId` は空でない文字列。文字列でない・空のときは `INVALID_ARGUMENT`。文字列なら、形が `doc-{番号}` でないもの・閉じた文書のものも含め、開いている文書の ID でなければ `NOT_OPEN`
- `inputSchema` では `path` と `documentId`（どちらも string）を両方とも必須にせず、それぞれの説明に「`path` か `documentId` のどちらか 1 つを指定する」ことを書く
- 結果の `path` は、`documentId` で指したときも、呼ばれた時点の文書のパス（解決した先）
- 判定の順では、`path` と `documentId` の組み合わせと `documentId` の形の検査は入力の形の `INVALID_ARGUMENT` の段、開いていない ID は `NOT_OPEN` の段で調べる
- エージェントの編集の記録（[agent-edits.md](agent-edits.md)）に残す文書のパスは、`documentId` で指したときも文書のパス（名称未設定の文書ではパスなし）

### ツール
ツールの結果は JSON を 1 つの text の内容として返し、同じものを `structuredContent` にも入れる。各ツールは `tools/list` で、日本語で 1〜2 文の説明（`description`）と、成功の結果の形（`outputSchema`）を示す。行番号は 1 から数える。

| ツール | 入力 | 成功の結果 |
|---|---|---|
| `list_documents` | なし | `{"documents": [{"documentId", "path", "name", "lineCount", "kind", "unsaved", "version", "active", "focused"}]}`。`documentId` は文書の ID（上の「文書の指し方」）。`path` は開いている文書のパス（解決した先）、`name` はファイル名。名称未設定の文書は `path` が `null`、`name` が `名称未設定`・`名称未設定 2` などの名前（[files.md](files.md) の「新しく作る」。表示の言語が英語でも日本語のまま。[app.md](app.md) の「表示の言語」）。`kind` は表の文書（[table.md](table.md)）なら `"table"`、それ以外は `"text"`。`unsaved` は未保存かどうか（下の `unsaved`）。`version` はその文書の版（下の「版と重なりの確かめ」）。`active`・`focused` は人間が選んでいるかどうか（下の「`active` と `focused`」）。開いた順。開いている文書がなければ `documents` は空の配列 |
| `create_untitled_document` | 任意で `text`（最初の本文） | `{"documentId", "name", "version"}`。作った名称未設定の文書の ID・名前（`list_documents` の `name` と同じ。`名称未設定`・`名称未設定 2` など）・版（`text` を入れたあとの版）。ファイルは作らない。細部は下の「create_untitled_document」 |
| `read_document` | `path` か `documentId`、任意で `startLine`・`endLine`（両端を含む） | `{"documentId", "path", "lineCount", "content", "unsaved", "version"}`。`documentId` は文書の ID。`path` は開いている文書のパス（シンボリックリンクで指したときも解決した先）。名称未設定の文書は `null`。`content` は各行を `{行番号}\t{行の内容}` にして `\n` でつなぎ、末尾に改行を付けないもの。範囲の指定がなければ全体。`unsaved` は未保存かどうか（下の `unsaved`）で、範囲を指定したときも文書全体の状態。`version` も範囲に依らず文書の版 |
| `get_outline` | `path` か `documentId` | `{"headings": [{"level", "text", "line", "path"}], "version"}`。見出しは文書の中の順。`version` は文書の版 |
| `replace_text` | `path` か `documentId`、`oldText`・`newText`、任意で `baseVersion` | `{"editId", "startLine", "endLine", "version"}`。編集後に `newText` が入った範囲の行（`newText` が空なら、消した位置の行を `startLine`・`endLine` の両方に）と、編集を入れたあとの文書の版 |
| `insert_text` | `path` か `documentId`、`text`・位置（下の 5 つのうちちょうど 1 つ）、任意で `baseVersion` | 同上（`text` が入った範囲） |
| `replace_section` | `path` か `documentId`、`heading`・`content`、任意で `baseVersion` | 同上（`content` が入った範囲） |
| `read_table` | `path` か `documentId`、任意で `startRow`・`endRow`（両端を含む） | `{"path", "rowCount", "columnCount", "startRow", "endRow", "rows", "truncated", "unclosedQuoteLine", "version"}`。表の文書を表として読んだもの。`version` は範囲に依らず文書の版。細部は下の「read_table」 |
| `set_cells` | `path` か `documentId`、`cells`（`[{"row", "column", "oldValue", "value"}]`、1〜1000 個）、任意で `baseVersion` | `{"editId", "startRow", "endRow", "version"}`。書いたセルの行の最小と最大と、編集を入れたあとの文書の版。細部は下の「表のツールの細部」（以下の 4 つも同じ） |
| `insert_rows` | `path` か `documentId`、`rows`（行ごとのセルの値の配列を並べた配列、1〜1000 行）・位置（`at`（`"start"`・`"end"`）・`before`・`after`（`{"row", "values"}`）のちょうど 1 つ）、任意で `baseVersion` | `{"editId", "startRow", "endRow", "version"}`。入れたあとの表での、入れた行の範囲と、編集を入れたあとの文書の版 |
| `delete_rows` | `path` か `documentId`、`rows`（`[{"row", "values"}]`、1〜1000 個）、任意で `baseVersion` | `{"editId", "deletedCount", "version"}`。`deletedCount` は消した行の数。`version` は編集を入れたあとの文書の版（以下の 2 つも同じ） |
| `insert_columns` | `path` か `documentId`、`columns`（列ごとの上から下への値の配列を並べた配列、1〜100 列）・位置（`at`（`"start"`・`"end"`）・`before`・`after`（`{"column", "firstRowValue"}`）のちょうど 1 つ）、任意で `baseVersion` | `{"editId", "startColumn", "endColumn", "version"}`。入れたあとの表での、入れた列の範囲 |
| `delete_columns` | `path` か `documentId`、`columns`（`[{"column", "firstRowValue"}]`、1〜100 個）、任意で `baseVersion` | `{"editId", "deletedCount", "version"}`。`deletedCount` は消した列の数 |
| `read_chat_messages` | 任意で `includeReceived`（真偽、既定 `false`） | `{"messages", "hasMore"}`。人がアプリから送ったメッセージ。細部は [chat.md](chat.md) の「MCP のツール」 |
| `post_chat_message` | `text` | `{"messageId", "sentAt"}`。チャットに返事を書く。細部は [chat.md](chat.md) の「MCP のツール」 |
| `list_comments` | 任意で `path` か `documentId`、任意で `includeResolved`（真偽、既定 `false`） | `{"threads": [スレッド]}`。コメントのスレッド。細部は [comments.md](comments.md) の「MCP のツール」（以下の 3 つも同じ） |
| `add_comment` | `path` か `documentId`、`anchorText`・`text` | `{"threadId", "commentId", "startLine", "endLine"}`。本文を変えずに、`anchorText` に一致した範囲にスレッドを作る |
| `reply_comment` | `threadId`・`text` | `{"commentId", "state"}`。スレッドに返信する |
| `resolve_comment` | `threadId` | `{"threadId", "state": "resolved"}`。スレッドを解決する |

- `read_document` の範囲: `startLine`・`endLine` は 1 以上の整数。`startLine` だけなら末尾まで、`endLine` だけなら 1 行目から。`startLine` が `endLine` より大きい・1 未満・整数でないときは `INVALID_ARGUMENT`。`startLine` が `lineCount` より大きいときは `INVALID_ARGUMENT` で、説明に今の `lineCount` を入れる。`endLine` が `lineCount` より大きいときは `lineCount` までに切り詰めて返す
- 空の文書の `read_document` の `content` は `1\t`
- 読み取りのツールは、呼ばれた時点の文書の内容（保存前の人間の編集とエージェントの編集を含む）を返す
- `unsaved`（真偽値）: 文書が未保存（[files.md](files.md) の「未保存」。本文が最後に書いた内容と違う）なら `true`、そうでなければ `false`。人間の編集とエージェントの編集を分けない。呼ばれた時点の本体の正本で決める
  - 画面からまだ本体に送れていない人間の変更（同期の帯が出ている間に打ったものなど。[sync.md](sync.md)）は数えない。このため、タブに未保存の印 `●` が出ていても `unsaved` が `false` のことがある
  - `ファイルが見つかりません` の帯が出ている文書（[files.md](files.md)）も同じ定義で決める。ファイルがないことは返さない
  - `unsaved` が `true` のとき、ディスクのファイルはアプリの内容より古い。エージェントが自分のファイルの読み取り・テスト・git でディスクを読むと、保存前の内容を見ない
- `list_documents`・`read_document` の `description` には、`unsaved` が `true` のときディスクのファイルはアプリの内容より古いこと、保存は人間が行いエージェントの編集は人間が保存するまでファイルに書かれないことを書く（1〜2 文の規則に収める）。`outputSchema` には `unsaved`（boolean、必須）を入れる
- `list_documents`（各文書）・`read_document`・`get_outline`・`read_table` と、編集のツール（`replace_text`・`insert_text`・`replace_section` と表のツール `set_cells`・`insert_rows`・`delete_rows`・`insert_columns`・`delete_columns`）の `outputSchema` には `version`（integer、必須）を入れる。編集のツールの `inputSchema` には任意の `baseVersion`（integer）を入れる
- `active` と `focused`（真偽値）: 人間がどの文書を見ているかを示す。呼ばれた時点の本体のタブとウィンドウの状態で決める
  - `active`: その文書のタブが、そのタブのある文書のウィンドウで選んでいるタブ（[app.md](app.md) の「選んでいるタブ」）なら `true`。文書のウィンドウごとにちょうど 1 つの文書が `true` になる
  - `focused`: その文書が、最後に前面にあった文書のウィンドウ（[app.md](app.md) の用語。それがタブ 0 個のフォルダのウィンドウなら、タブのある文書のウィンドウのうちいちばん最近にキーウィンドウになったもの。[folders.md](folders.md)）の選んでいるタブの文書なら `true`。開いている文書が 1 つ以上あれば、すべての文書のうちちょうど 1 つが `true` になる。チャットのメッセージの `focusedDocumentId`（[chat.md](chat.md) の「人が選んでいる文書」）と同じ文書を指す。`focused` が `true` の文書は `active` も `true`
  - 人間がタブを選んだ・文書のウィンドウを前面にしたあと 0.5 秒以内に呼んだときも、選んだ・前面にしたあとの値を返す
  - `list_documents` の `description` には、`focused` が `true` の文書が人間が最後に見ていた文書であることを書く（1〜2 文の規則に収める）。`outputSchema` には `active`・`focused`（boolean、必須）を入れる
- `list_documents` の `description` には、`documentId` は文書のパスが変わっても変わらず、どのツールでも `path` の代わりに使えることを書く（1〜2 文の規則に収める）。`list_documents`（`documents` の各要素）と `read_document` の `outputSchema` には `documentId`（string、必須）を入れる
- `list_documents`（`documents` の各要素）と `read_document` の `outputSchema` の `path` は、string か null（`"type": ["string", "null"]`、必須）にし、説明に「名称未設定の文書（まだ保存していない文書）は null で、documentId で指す」ことを書く
- 表の文書にも、`read_document`・`replace_text` と、`insert_text` の `before`・`after`・`at` はほかの文書と同じに使える。表の文書に `get_outline`・`replace_section`・`insert_text` の `sectionEnd` を呼んだとき、表の文書でない文書に `read_table`・`set_cells`・`insert_rows`・`delete_rows`・`insert_columns`・`delete_columns` を呼んだときは `UNSUPPORTED_DOCUMENT` のエラーにする。表の文書かどうかは、呼ばれた時点の文書のパスで決める
- `replace_text`: 今の本文で `oldText` に完全に一致する箇所を探す。ちょうど 1 か所なら `newText` に置き換える。`oldText` は空にできない。`oldText` と `newText` が同じときも成功にし、エージェントの編集として記録する（文書の内容は変わらない）
- `insert_text` の位置: `before`（アンカーのテキスト。その直前に入れる）・`after`（その直後に入れる）・`at`（`"start"` で文書の先頭、`"end"` で末尾）・`sectionEnd`（見出しのパス。その節の本文の末尾に入れる）。アンカーはちょうど 1 か所に一致しなければならない
- `replace_section`: `heading` は見出しのパスの全体か、末尾の部分（例 `リスク` は `企画 > リスク` に当たる）。ちょうど 1 つの見出しに当たったら、その節の本文を `content` に置き換える。見出しの行は残す。`content` が空でなく改行で終わらず、置き換えた後ろに見出しが続くときは、改行を 1 つ足す
- `sectionEnd` の見出しの指定は `replace_section` の `heading` と同じ規則
- 入力のテキストの CRLF は LF にしてから扱う
- 成功した編集は、エージェントの編集として記録する（[agent-edits.md](agent-edits.md)）。`create_untitled_document` は、`text` が空でないときだけその本文をエージェントの編集として記録する（下の「create_untitled_document」）。読み取りのツール・チャットのツール（`read_chat_messages`・`post_chat_message`）・コメントのツール（`list_comments`・`add_comment`・`reply_comment`・`resolve_comment`）とエラーになった呼び出しは記録しない

### create_untitled_document
エージェントは、ファイルを作らずに人間と下書きする場として、名称未設定の文書を作れる（[ADR](../adr/2026-12-02-agent-creates-untitled-document.md)）。

- 人間の「新規作成」（Cmd+N。[files.md](files.md) の「新しく作る」）と同じ名称未設定の文書を作る。名前の決め方（`名称未設定`・`名称未設定 2` … の使われていない最小の番号）・文字コード（UTF-8、BOM なし）・改行（LF）・Markdown として扱うこと・表の文書でないこと（`kind` は `"text"`）・控えと `session.json` に入れないことは人間が作ったものと同じ。ファイルも保存先の画面も作らない
- 開く先と前面にするかは [app.md](app.md) の「タブ」の「開く先」の「エージェントが作った名称未設定の文書」のとおり。最後に前面にあった文書のウィンドウに新しいタブで足して選び、アプリを前面に出さない
- 文書の ID は新しく振る（上の「文書の指し方」）。作った文書は、ほかの名称未設定の文書と同じく `documentId` だけで指せる
- `text` は任意の文字列。省略・空の文字列なら本文は空。`\r\n` を `\n` にしてから入れる。文字列でないときは `INVALID_ARGUMENT`
- 版: 文書を開いたときに新しい版を振る（上の「版と重なりの確かめ」）。`text` が空でなければ、続けてその本文を入れる変更でもう 1 つ進める。結果の `version` は `text` を入れたあとの版で、続けて編集するときの `baseVersion` に使える
- 最初の本文: `text` が空でなければ、空の文書の先頭に `text` を入れた 1 回のエージェントの編集として記録する（呼んだセッションのエージェントの名前、ツール名 `create_untitled_document`、消したテキストは空。[agent-edits.md](agent-edits.md)）。強調・編集の一覧・「取り消す」はほかのエージェントの編集と同じに効き、人間が取り消すと本文が空に戻る。最後に書いた内容は空のままなので、`text` が空でなければ作った時点で未保存（`unsaved: true`、タブに `●`）。空なら未保存でなく、エージェントの編集も記録しない
- 作れないとき（アプリが終了の手順の途中、文書のウィンドウを開けない）は `UNAVAILABLE` のエラーにし、文書を作らず、文書の ID も版も進めない
- 判定の順: 入力の形の `INVALID_ARGUMENT` → `UNAVAILABLE`
- 説明（`description`）は 1〜2 文にし、ファイルを作らない名称未設定の文書を作ること、結果の `documentId` で読み書きすること、保存は人間が行うことを入れる。`outputSchema` には `documentId`（string）・`name`（string）・`version`（integer）を必須で入れる。`inputSchema` の `text`（string）は必須にしない

### 編集のツールの細部
- 入力のテキスト（`oldText`・`newText`・`text`・`before`・`after`・`content`・`heading`・`sectionEnd`）は、`\r\n` を `\n` にしてから一致を探し、文書に入れる
- 一致は完全一致で、大文字・小文字と空白も区別する。重なり合う一致も別々に数える（`aaa` の中の `aa` は 2 か所に一致し、`AMBIGUOUS` になる）
- `oldText`・`before`・`after` が空のときは `INVALID_ARGUMENT`。`insert_text` の `text` が空のときも `INVALID_ARGUMENT`。`newText`・`content` は空にでき、空なら消すだけの編集になる
- `insert_text` の位置は `before`・`after`・`at`・`sectionEnd` のうちちょうど 1 つ。0 個・2 個以上のときは `INVALID_ARGUMENT`。`at` は `"start"`・`"end"` のどちらかで、ほかの値は `INVALID_ARGUMENT`
- `sectionEnd` で入れる位置は、その節の本文の末尾（次の同じかより上のレベルの見出しの行の先頭。なければ文書の末尾）
- 入れる位置が文書の末尾で、文書が空でなく改行で終わらないとき、`sectionEnd` と `replace_section` は入れるテキストの前に `\n` を 1 つ足す（`## 目的\n本文` に `sectionEnd: "目的"`・`text: "追加\n"` なら `## 目的\n本文\n追加\n`）。`at: "end"` は足さない
- 見出しの指定（`heading`・`sectionEnd`）は ` > ` で部分に区切り、各部分の前後の空白を除く。指定の部分の並びが、見出しのパスの末尾の部分の並びと部分ごとに完全に一致する見出しに当たる（`リスク`・`企画 > リスク` は `企画 > リスク` に当たり、`スク` は当たらない）。空の部分があるとき（`企画 > ` など）は `INVALID_ARGUMENT`。見出しは「見出しの判定」の規則で判定する
- 1 回の呼び出しは、文書ごとに 1 つずつ順に行う。今の本文で位置を探し、重なりを確かめ（下の「版と重なりの確かめ」）、変更を入れるまでの間に、ほかの変更は割り込まない（[sync.md](sync.md)）。同じ文書への呼び出しが同時に来たときは受け取った順に行い、後の呼び出しは前の呼び出しの後の本文で位置を探す
- `editId` は `edit-{番号}`（例 `edit-1`）。番号はアプリを起動してからの成功した編集の通し番号で、文書をまたいで 1 から振る
- `startLine` は入れたテキストの最初の文字の行、`endLine` は最後の文字の行。入れたテキストが `\n` で終わるときは、その `\n` を除いた最後の文字の行にする（`一\n二\n` に `at: "end"`・`text: "追加\n"` なら `startLine`・`endLine` はどちらも 3）。入れたテキストが空なら、消した位置の行を両方に入れる。上の規則で足した `\n` は、ここでは入れたテキストに含めない
- 判定の順: エラーは次の順に調べ、最初に当たったもので返す: 入力の形の `INVALID_ARGUMENT`（`oldText` が空、位置が 0 個か 2 個以上、`baseVersion` が 1 以上の整数でない、など）→ `NOT_OPEN` → `UNSUPPORTED_DOCUMENT` → `baseVersion` が大きすぎる `INVALID_ARGUMENT` → `NOT_FOUND`・`AMBIGUOUS`・`HEADING_NOT_FOUND`・`HEADING_AMBIGUOUS` → `CONFLICT`

### 版と重なりの確かめ
読み取りのツールは文書の版を返し、編集のツール（テキストの `replace_text`・`insert_text`・`replace_section` と、表のツール）は任意の `baseVersion` を受ける。`baseVersion` を渡すと、その版のあとにほかの人が変えた範囲が、今の本文の上で書く範囲に重なるときだけ、何も書かずに `CONFLICT` を返す。版が古いだけでは断らない（人間が別の所を打ち続けていても書ける）。`baseVersion` を渡さないときは確かめない（[ADR](../adr/2026-11-29-mcp-edit-base-version-conflict.md)）。

版:
- 版は 1 以上の整数で、アプリを起動してからの、すべての文書の本文の変更の通し番号。本文を変えた 1 回の変更（人間の同期の 1 回分・エージェントの編集の 1 回・外部の変更の取り込み・エージェントの編集の取り消し・人間の取り消し・外部の変更の帯と上書きの確かめの「ディスクの内容にする」・「最後に保存した版に戻す」（[files.md](files.md)））ごとに 1 つ進める。本文を変えない変更（`oldText` と `newText` が同じ `replace_text` など）では進めない
- 文書を開いたとき（新しく作ったときを含む）に新しい番号を 1 つ振り、それをその文書の開いたときの版にする。文書の版は、その文書の最後の変更の番号（変更がなければ開いたときの版）
- 読み取りのツール（`list_documents`・`read_document`・`get_outline`・`read_table`）の `version` は、呼ばれた時点の正本での文書の版。編集のツールの結果の `version` は、その編集を入れたあとの文書の版で、続けて編集するときの `baseVersion` に使える
- 画面からまだ本体に送れていない人間の変更は版に入らない（`unsaved` と同じ）
- チャットのメッセージの `openDocuments`（[chat.md](chat.md)）には版を入れない。送った時点の写しで今の版ではないため。`baseVersion` には読み取りのツールか編集のツールの結果の `version` を使う

ほかの人の変更の記録:
- 文書ごとに、本文を変えた変更ごとに、版の番号・誰（人間・エージェントのセッション・アプリの外）・変えた範囲を記録する。範囲は入れたテキストの始まりから終わりまでで、後の変更でずれないよう追い続ける（エージェントの編集の範囲と同じ）。消しただけの変更は消した位置の 1 点。1 回の変更で離れた複数か所を変えたら、か所ごとに範囲を持つ
- 誰: 画面からの同期は人間（人間がエージェントの編集を取り消したものも人間）、エージェントの編集はそれを呼んだセッション、外部の変更の取り込みと「ディスクの内容にする」・「最後に保存した版に戻す」はアプリの外
- 呼び出したセッション自身の変更は、ほかの人の変更に入れない（重なっても断らない）
- 記録は文書ごとに新しいものから 10000 件まで持ち、超えたら古いものから捨てる。文書を閉じたら消える

書く範囲（今の本文の上で、位置を探したあとに決める）:
- `replace_text`: `oldText` に一致した範囲
- `insert_text` の `before`・`after`: アンカーに一致した範囲
- `insert_text` の `at`: 文書の先頭か末尾の 1 点。`sectionEnd`: 入れる位置の 1 点
- `replace_section`: 節の本文の範囲（見出しの行は含めない）。本文が空なら、その位置の 1 点
- 表のツール: 下の「表のツールの細部」の「書く範囲」

重なり:
- 両方が 1 文字以上の範囲なら、共通の文字があるとき重なる。端が接するだけ（すぐ前・すぐ後ろに打った）なら重ならない
- どちらかが 1 点なら、その点がもう一方の範囲の中か端にあるとき重なる。1 点どうしは同じ位置のとき重なる
- `baseVersion` より大きい版の、ほかの人の変更の範囲のどれか 1 つでも書く範囲に重なれば `CONFLICT` を返す。何も書かず、エージェントの編集として記録せず、版も進めない

`baseVersion` の検査:
- 1 以上の整数でない（文字列・小数・0・負）ときは `INVALID_ARGUMENT`（入力の形の検査と同じ段）
- 今のアプリ全体の通し番号より大きいときは、説明に文書の今の版を入れた `INVALID_ARGUMENT`
- その文書の開いたときの版より小さい（閉じる前の同じパスの文書の版を含む）とき、または `baseVersion` より大きい版の記録が上限で捨てられているときは、確かめられないので `CONFLICT`
- ほかの文書の版で、その文書の開いたときの版以上のものを渡されたときは見分けられず、その版のあとの変更だけを確かめる。編集のツール（テキストの 3 つと表のツール）の説明（`description`）に「その文書の読み取りで返った version を渡す」ことを入れる
- 説明（`description`）: `read_document`・`read_table` には「`version` を編集のツールの `baseVersion` に渡すと、読んだあとに変わった範囲への書き込みを断れる」ことを、`replace_text`・`insert_text`・`replace_section` と表のツールには「`baseVersion` を渡すと、その版のあとにほかの人が変えた範囲に重なるときは CONFLICT になる」ことを、1〜2 文の規則に収めて入れる

### read_table
- 表の読み方（行・セル・`rowCount`・`columnCount`・閉じない引用符）は [table.md](table.md) の「表の読み方」の規則に従う
- `rows` は行ごとのセルの値の配列を並べた配列。各行は `columnCount` まで空の文字列で埋める
- `startRow`・`endRow` は 1 以上の整数で、結果の行の範囲（両端を含む）。`startRow` だけなら末尾まで、`endRow` だけなら 1 行目から。範囲の指定がなければ全体
- 1 回に返すのは最大 1000 行。範囲が 1000 行を超えたら `startRow` から 1000 行を返し、`truncated` を `true` にし、結果の `endRow` に実際に返した最後の行の番号を入れる。超えないときは `truncated` は `false`
- `startRow` が `endRow` より大きい・1 未満・整数でないときは `INVALID_ARGUMENT`。`startRow` が `rowCount` より大きいときは `INVALID_ARGUMENT` で、説明に今の `rowCount` を入れる。`endRow` が `rowCount` より大きいときは `rowCount` までに切り詰めて返す
- 0 行の表は、範囲の指定に依らずエラーにせず、`rowCount: 0`・`columnCount: 0`・`rows: []`・`truncated: false`・`startRow: null`・`endRow: null` を返す
- `unclosedQuoteLine` は、形が正しくない表のとき閉じない引用符の開きの `"` があるテキストの行番号。形が正しい表では `null`
- `version` は、範囲を指定したときも文書全体の版で、同じ時点の `read_document` の `version` と同じ（上の「版と重なりの確かめ」）。0 行の表でも返す
- 説明（`description`）に「行・列の番号は 1 から数え、1 行目も見出しとして特別に扱わない」ことを入れる

### 表のツールの細部
`set_cells`・`insert_rows`・`delete_rows`・`insert_columns`・`delete_columns` を表のツールと呼ぶ。表のツールは、行・列の番号で位置を指し、指した場所の今の値を照合してから書く。任意の `baseVersion` を渡すと、照合のあとに、その版のあとにほかの人が変えた範囲が書く範囲に重なるかを確かめる（[ADR](../adr/2026-11-29-mcp-edit-base-version-conflict.md)）。

- 説明（`description`）は日本語で 1〜2 文にし、「行・列の番号は read_table で読んだ番号（1 から）で、指した場所の今の値の照合が要る」ことを入れる。`insert_rows` の説明には「列を足すときは insert_columns を使う」ことを、`insert_columns` の説明には「行を足すときは insert_rows を使う」ことを入れる。`baseVersion` の説明は上の「版と重なりの確かめ」の `description` の規則に従い、同じ 1〜2 文に収める
- 番号: ツールを受け取った時点の正本を読んだ表（[table.md](table.md) の「表の読み方」）での番号で、1 以上の整数。1 回の呼び出しの中の番号は、すべて呼び出しの前の表での番号にする（`delete_rows` で 2 行と 3 行を指したら、元の 2 行目と 3 行目を消す）
- 閉じない引用符のある表（`read_table` の `unclosedQuoteLine` が `null` でない表）でも、寛容に読んだ表で照合して書く
- 値（`oldValue`・`value`・`values`・`firstRowValue`、`insert_rows` の `rows` と `insert_columns` の `columns` の値）は文字列で、`\r\n` を `\n` にしてから比べ、書く

照合:
- `set_cells`: 各セルの今の値が `oldValue` と完全に一致するときだけ書く。セルが足りない行の足りない列（`columnCount` 以下）の今の値は空の文字列
- 行（`insert_rows` の `before`・`after` と `delete_rows` の各行）: その行の今の値の並びと `values` を、両方を同じ長さまで空の文字列で埋めて（`columnCount` に足りない行も埋める）比べ、完全に一致するときだけ
- 列（`insert_columns` の `before`・`after` と `delete_columns` の各列）: その列の 1 行目の今の値が `firstRowValue` と完全に一致するときだけ（1 行目にその列のセルがなければ今の値は空の文字列）
- 照合は完全一致で、大文字・小文字と空白も区別する
- 1 つでも一致しなければ、何も書かずに `VALUE_MISMATCH` を返す（全部か何もしないか）。説明には、入力の順で最初に外れたものの番号・今の値・照合に使った値を入れる
- 照合から書き込みまでは 1 回の変更で、ほかの変更は割り込まない（[sync.md](sync.md)）。同じ文書への呼び出しが同時に来たときは受け取った順に行い、後の呼び出しは前の呼び出しの後の表で照合する

書き方:
- セルの値・行・列のテキストへの書き方は [table.md](table.md) の「表をテキストに書く規則」に従う。1 回の呼び出しの変更は、正本に 1 回の変更として入れる
- `set_cells`: 指したセルを `value` に書き換える。同じセル（同じ `row` と `column`）を 2 回指したら `INVALID_ARGUMENT`
- `insert_rows`: `at: "start"` は 1 行目の前、`at: "end"` は最後の行の後ろ、`before` は指した行の前、`after` は指した行の後ろに、`rows` を上から順に入れる。各行は `columnCount` まで空のセルで埋める。`columnCount` より多いセルの行は `INVALID_ARGUMENT`。0 行の表では `at` だけが使え、入れる行のうち最も長い行のセルの数まで、ほかの行を空のセルで埋める。行は空の配列（空のセル 1 つの行と同じ）でもよい
- `insert_columns`: `at: "start"` は 1 列目の前、`at: "end"` は最後の列の後ろ、`before` は指した列の前、`after` は指した列の後ろに、`columns` を左から順に入れる。各列の値は 1 行目から順に当て、値の数が `rowCount` より少なければ残りの行は空、多ければ `INVALID_ARGUMENT`。0 行の表では `INVALID_ARGUMENT`（先に `insert_rows` で行を入れる）
- `delete_rows`・`delete_columns`: 指した行・列をすべて消す。同じ番号を 2 回指したら `INVALID_ARGUMENT`。`delete_columns` で残る列が 0 になるときは `INVALID_ARGUMENT`（[table.md](table.md) の「`columnCount` が 1 の表の列は消せない」と同じ）
- 結果の `startRow`・`endRow`・`startColumn`・`endColumn` は、呼び出しの後の表での番号
- 書いた結果、文書の内容が変わらないとき（`oldValue` と `value` が同じなど）も成功にし、エージェントの編集として記録する（`replace_text` と同じ）
- 1 回の呼び出しは 1 つのエージェントの編集として記録し、`editId` は上の「編集のツールの細部」の通し番号を使う

書く範囲（`baseVersion` を渡したとき、照合のあとに今の本文の上で決める）:
- 1 回の呼び出しで本文に入れる変更（[table.md](table.md) の「表をテキストに書く規則」で決まるテキストの置き換え）のか所ごとの範囲と、照合した行・列のセルのテキストを書く範囲にする。重なりの決め方・ほかの人の変更の記録・`baseVersion` の検査は上の「版と重なりの確かめ」と同じで、どれか 1 つでも `baseVersion` より大きい版のほかの人の変更に重なれば `CONFLICT` を返す。何も書かず（全部か何もしないか）、エージェントの編集として記録せず、版も進めない
- `set_cells`: 書くセルのテキストの範囲（引用符を含む）。セルが足りない行の足りない列に書くときは、その行の末尾の 1 点
- `insert_rows`: 入れる位置の 1 点（`at: "start"` は 1 行目のテキストの先頭、`at: "end"` は本文の末尾、`before` は指した行のテキストの先頭、`after` は指した行の次の行の先頭か本文の末尾。0 行の表では本文の先頭）。`before`・`after` で指した行のテキスト（照合した行）も含める
- `delete_rows`: 消す各行のテキスト（行の終わりの `\n` を含む。最後の行で本文が `\n` で終わらないときは、前の行の終わりの `\n` も含む）
- `insert_columns`: 列を入れる各行の、テキストを入れる位置の 1 点（k 列目のセルのテキストの先頭、または行の末尾）。値が空で触らない行は含めない。`before`・`after` で指した列の 1 行目のセルのテキスト（照合したセル。1 行目にその列のセルがなければ 1 行目の末尾の 1 点）も含める
- `delete_columns`: 消す各セルのテキストと、一緒に消す区切り文字。消す列の 1 行目のセルのテキスト（照合したセル）はこれに含まれる

判定の順:
- エラーは次の順に調べ、最初に当たったもので返す: 入力の形の `INVALID_ARGUMENT`（番号が 1 未満・整数でない、配列が空・上限を超える、位置が 0 個か 2 個以上、値が文字列でない、同じ番号・セルを 2 回、`at` が `"start"`・`"end"` でない、`baseVersion` が 1 以上の整数でない、など）→ `NOT_OPEN` → `UNSUPPORTED_DOCUMENT` → `baseVersion` が大きすぎる `INVALID_ARGUMENT` → `OUT_OF_RANGE` → 今の表に依る `INVALID_ARGUMENT`（長すぎる行・列、0 行の表への `insert_columns`、列がすべて消える `delete_columns`）→ `VALUE_MISMATCH` → `CONFLICT`
- 照合（`VALUE_MISMATCH`）が先で、1 つでも外れたら `CONFLICT` は確かめない
- `OUT_OF_RANGE`: 行の番号が `rowCount` より大きい、列の番号が `columnCount` より大きい、0 行の表で列を指した（`at` は 0 行の表でも使える）

### 見出しの判定
`get_outline` と、見出しを指定する編集（`replace_section`・`sectionEnd`）は同じ規則で見出しを判定する。CommonMark の ATX 見出しに合わせる。

- 行頭の空白が 0〜3 個、`#` が 1〜6 個、その後が空白（スペース・タブ）か行の終わりの行を見出しにする。`#` の数がレベル。行頭の空白が 4 個以上の行、`#` が 7 個以上の行、`#` の直後に空白のない行（`#タグ`）は見出しにしない
- 見出しの文は、`#` の後ろの前後の空白を除き、末尾の閉じの `#` の並び（前に空白があるもの）を除いたもの（`## 目的 ##` の文は `目的`）
- 文が空の見出し（`#` だけの行など）は目次に入れない
- フェンスは、行頭の空白 0〜3 個に続く ```` ``` ```` か `~~~` の 3 文字以上で始まり、同じ文字で同じ長さ以上の並びの行で閉じる。閉じないフェンスは文書の末尾まで続く。フェンスの中の行は見出しにしない
- 見出しのパスの親は、その前にある、よりレベルの小さい見出しのうち最も近いもの。レベルが飛んでもよい（`# A` の次の `### C` のパスは `A > C`）

### Claude Code のフック
Claude Code の PreToolUse のフックから、開いている文書をファイルとして書き換えようとしているかを問い合わせる口。止めるかどうかと理由の文は本体が決め、Claude Code のフックの出力の形で返す。設定の手順はマニュアルの「Claude Code のフック」（[日本語](../manual/ja/claude-code-hook.md)・[English](../manual/en/claude-code-hook.md)）。

#### 問い合わせ
- `POST /hooks/claude-code/pre-tool-use`。検査は上の「接続」と同じ順と応答（403 `Forbidden: Host`・`Forbidden: Origin`、401 `Unauthorized`）。POST 以外のメソッドは HTTP 405、ヘッダ `Allow: POST`、本文 `Method Not Allowed`（`text/plain`）
- 本文は Claude Code の PreToolUse のフックの入力の JSON（`tool_name`・`tool_input`・`cwd` など）そのまま。本文が 1 MiB を超える、または JSON のオブジェクトとして読めないときは HTTP 400、本文 `Bad Request`（`text/plain`）
- 対象のパス: `tool_name` が `Edit`・`Write`・`MultiEdit` なら `tool_input.file_path`、`NotebookEdit` なら `tool_input.notebook_path`。ほかのツール、パスがない・文字列でない・空のときは止めない
- 対象のパスが相対パスなら `cwd` に続けたパスにする。`cwd` が絶対パスの文字列でなければ止めない
- パスの解決と開いている文書との比べ方は、用語の `path` と同じ（シンボリックリンク・`..`）。`ファイルが見つかりません` の帯が出ている文書（[files.md](files.md)）も開いている文書に数える
- 止めないとき: HTTP 200、本文 `{}`（`application/json`）
- 止めるとき: HTTP 200、本文 `{"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "{理由}"}}`（`application/json`）
- 名称未設定の文書（[files.md](files.md) の「新しく作る」）はパスを持たないので、どの対象のパスとも合わない（止める理由にならない）
- 理由の文（`{path}` は開いている文書のパス〔解決した先〕）:
  - `{path} は with-editor で開いている文書で、人間が同時に編集しています。Edit・Write などでファイルを書き換えず、MCP の with-editor のツールを使ってください（read_document で読み、replace_text・insert_text・replace_section で編集。表の文書は read_table・set_cells などを使う）。`
  - 文書が未保存（`list_documents`・`read_document` の `unsaved` と同じ定義）なら、続けて ` アプリに保存していない変更があるため、ディスクのファイルはアプリの内容より古いです。` を足す
- 問い合わせはセッションを作らない。接続中のエージェントの一覧（[agent-edits.md](agent-edits.md)）に出ず、色を使わず、エージェントの編集の記録も作らない

#### フックのスクリプト
- リポジトリの `scripts/claude-code/pre-tool-use.sh`（実行できる権限付き）。POSIX sh と macOS に標準で入っている `cat`・`curl`・`sed` だけを使う
- アプリのバンドルに同じスクリプトを同梱する。置き場所はバンドルの `Contents/Resources/scripts/claude-code/pre-tool-use.sh`（実行できる権限付き。中身はリポジトリのスクリプトと同じ）で、アプリを `/Applications` に入れたときのパスは `/Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh`。日本語と英語のマニュアルの「Claude Code のフック」のページの `.claude/settings.json` の設定例は、どちらもこのパスを指す。ソースから動かすとき（`npm run tauri dev` など）は、リポジトリのパスを使う
- 設定ファイルの場所: 環境変数 `WITH_EDITOR_SETTINGS` があれば（空でなければ）それ。なければ [app.md](app.md) の「設定ファイル」の場所（`~/Library/Application Support/local.with-editor.desktop/settings.json`）で、そこにファイルがなく、以前のデータのフォルダ（[app.md](app.md) の「アプリのデータのフォルダ」）の `settings.json`（`~/Library/Application Support/local.with-editor.app/settings.json`）があるときはそちら（以前のデータを引き継げなかった起動の間、アプリはそちらのトークン・ポートを使う）
- 環境変数がないとき、開発用のビルド（[app.md](app.md) の「開発用のビルドと配るビルドの分け方」）のアプリのデータのフォルダ（`~/Library/Application Support/local.with-editor.desktop.dev/`）は読まない（スクリプトは配るビルドに問い合わせる）。開発用のビルドに問い合わせるときは、`WITH_EDITOR_SETTINGS` に `~/Library/Application Support/local.with-editor.desktop.dev/settings.json` を渡す（手順は `docs/development.md`）
- 設定ファイルから `"port"` の数と `"token"` の 64 文字の 16 進数を取り出す。キーと値の間の空白・改行の有無に依らない。取り出せない（ファイルがない・形が違う）ときは止めない
- 標準入力をそのまま本文にして、`http://127.0.0.1:{port}/hooks/claude-code/pre-tool-use` に `Content-Type: application/json` で POST する。接続は 1 秒、全体は 2 秒で打ち切る。トークンはコマンドの引数に置かない（`ps` でほかのプロセスから見えないようにする）
- 応答が HTTP 200 なら、本文を標準出力にそのまま書いて終了コード 0。それ以外（接続できない＝アプリが起動していない、時間切れ、HTTP 401・403・400 など、`curl` がない）は標準出力に何も書かずに終了コード 0（止めない）。終了コード 2 は使わない
- 問い合わせずに終わるとき（設定ファイルから取り出せない、`curl` がない）も、標準入力を最後まで読んでから終了コード 0 で終わる（読まずに終わると、フックの入力を書いている Claude Code の書き込みが閉じた管に当たる）
- トークンを標準出力・標準エラーに出さない
- 開いている文書を覚えない（呼ばれるたびに問い合わせる）

### エラー
エラーは `isError: true` のツールの結果で返し、文書は変えず、エージェントの編集の記録も作らない。結果は text の内容だけで、`structuredContent` は付けない。text の内容は `{コード}: {説明と、次にどうすればよいか}` の形にする。

| コード | いつ | 説明に入れること |
|---|---|---|
| `NOT_OPEN` | `path`・`documentId` が開いている文書でない（`documentId` は形の違うもの・閉じた文書のものを含む） | `list_documents` で開いている文書を確かめること |
| `NOT_FOUND` | `oldText`・アンカーがどこにも一致しない | `read_document` で読み直すこと |
| `AMBIGUOUS` | `oldText`・アンカーが 2 か所以上に一致する | 一致した数と、前後の文を足して 1 か所にすること |
| `HEADING_NOT_FOUND` | 見出しが見つからない | `get_outline` で見出しを確かめること |
| `HEADING_AMBIGUOUS` | 見出しが 2 つ以上に当たる | 当たった見出しのパスの一覧と、親の見出しを足すこと |
| `INVALID_ARGUMENT` | 入力が足りない・形が違う（`path` が絶対パスでない、`path` と `documentId` の両方がある・どちらもない、`documentId` が文字列でない・空、`oldText` が空、位置が 0 個か 2 個以上、行の範囲が逆、など） | どの入力がどう違うか |
| `UNSUPPORTED_DOCUMENT` | 文書の種類に合わないツール・入力を使った（表の文書に見出しを扱うツール、表の文書でない文書に `read_table`・表のツール） | 代わりに使うツール |
| `OUT_OF_RANGE` | 表のツールで、行の番号が `rowCount` より大きい・列の番号が `columnCount` より大きい・0 行の表で列を指した | 今の `rowCount`・`columnCount` と、行・列を足すツール（`insert_rows`・`insert_columns`） |
| `VALUE_MISMATCH` | 表のツールで、指した場所の今の値が照合に使った値と違う | 最初に外れた場所の番号・今の値・照合に使った値と、`read_table` で読み直すこと |
| `THREAD_NOT_FOUND` | `threadId` のコメントのスレッドがない（閉じた文書のスレッドを含む。[comments.md](comments.md)） | `list_comments` で今のスレッドを確かめること |
| `UNAVAILABLE` | `create_untitled_document` で文書を作れない（アプリが終了の手順の途中、文書のウィンドウを開けない） | 作れなかった理由と、少し待ってから呼び直すこと |
| `CONFLICT` | `baseVersion` を渡し、その版のあとにほかの人が書く範囲に重なる変更をした（または確かめられない） | 書く範囲・最初に重なった変更の誰・文書の今の version と、読み直して新しい version で呼び直すこと |

エラーの文の例（文の中の `{path}` は、名称未設定の文書を `documentId` で指したときは `{documentId}` にする。`NOT_OPEN` と同じ）:

- `NOT_OPEN: {path} はアプリで開いていません。list_documents で開いている文書を確かめてください。`（`documentId` で指したときは `{path}` の代わりに `{documentId}`）
- `INVALID_ARGUMENT: path と documentId を同時に指定できません。どちらか 1 つにしてください。`
- `INVALID_ARGUMENT: path か documentId のどちらかを指定してください。`
- `INVALID_ARGUMENT: documentId は list_documents が返した文字列で指定してください。`
- `INVALID_ARGUMENT: path は絶対パスで指定してください: {path}`
- `INVALID_ARGUMENT: startLine（5）が endLine（3）より大きいです。`
- `NOT_FOUND: oldText に一致する箇所がありません。read_document で今の本文を読み直してください。`（`oldText` の代わりに、探した入力の名前 `before`・`after` が入る）
- `AMBIGUOUS: oldText が 3 か所に一致します。前後の文を足して 1 か所に一致するようにしてください。`（同上）
- `HEADING_NOT_FOUND: 見出し「{heading}」が見つかりません。get_outline で見出しを確かめてください。`
- `HEADING_AMBIGUOUS: 見出し「まとめ」が 2 つに当たります（A > まとめ、B > まとめ）。親の見出しを " > " でつないで足してください。`（当たった見出しのパスを文書の中の順に「、」でつなぐ）
- `INVALID_ARGUMENT: before と at を同時に指定できません。位置はちょうど 1 つにしてください。`
- `INVALID_ARGUMENT: oldText は空にできません。`
- `INVALID_ARGUMENT: text は文字列で指定してください。`（`create_untitled_document` の `text` が文字列でないとき）
- `UNAVAILABLE: 名称未設定の文書を作れません（アプリが終了の途中です）。少し待ってから呼び直してください。`（括弧の中は作れなかった理由。ウィンドウを開けないときは `文書のウィンドウを開けませんでした`）
- `THREAD_NOT_FOUND: {threadId} はありません。list_comments で今のスレッドを確かめてください。`
- `UNSUPPORTED_DOCUMENT: {path} は表の文書ではありません（.csv・.tsv だけ）。read_document を使ってください。`（表の文書でない文書に `read_table`・表のツールを呼んだとき）
- `OUT_OF_RANGE: 行 12 はありません（今の rowCount は 10）。行を足すときは insert_rows を使ってください。`（列は `OUT_OF_RANGE: 列 5 はありません（今の columnCount は 3）。列を足すときは insert_columns を使ってください。`）
- `VALUE_MISMATCH: 2 行 3 列の今の値は「みかん」で、oldValue「りんご」と違います。read_table で読み直してください。`（行の照合は `VALUE_MISMATCH: 3 行の今の値は「みかん」「5」で、values「りんご」「3」と違います。read_table で読み直してください。`、列の照合は `VALUE_MISMATCH: 2 列の 1 行目の今の値は「数」で、firstRowValue「色」と違います。read_table で読み直してください。`）
- `INVALID_ARGUMENT: rows の 1 つ目の行のセルの数（3）が今の columnCount（2）より多いです。列を足すときは insert_columns を使ってください。`
- `UNSUPPORTED_DOCUMENT: {path} は表の文書のため見出しがありません。read_table を使ってください。`（表の文書に `get_outline`・`replace_section`・`insert_text` の `sectionEnd` を呼んだとき）
- `INVALID_ARGUMENT: baseVersion は read_document などが返した version（1 以上の整数）で指定してください。`
- `INVALID_ARGUMENT: baseVersion（{baseVersion}）が今の version（{version}）より大きいです。read_document で読み直してください。`（`{version}` は文書の今の版）
- `CONFLICT: oldText に一致した範囲を、version {baseVersion} のあとに人間が変更しました（今の version は {version}）。read_document で今の本文を読み直し、新しい version で呼び直してください。`（範囲の言い方は書く範囲により `oldText に一致した範囲`・`before に一致した範囲`・`after に一致した範囲`・`文書の先頭`・`文書の末尾`・`節「{見出しのパス}」の本文`・`節「{見出しのパス}」の末尾`。誰は `人間`・`エージェント「{エージェントの名前}」`・`アプリの外`で、`baseVersion` より大きい版の重なった変更のうち最も古いもの。`{version}` は文書の今の版）
- `CONFLICT: version {baseVersion} のあとの変更を確かめられません（今の version は {version}）。read_document で読み直し、新しい version で呼び直してください。`
- `CONFLICT: 2 行 3 列を、version {baseVersion} のあとに人間が変更しました（今の version は {version}）。read_table で読み直し、新しい version で呼び直してください。`（表のツールのとき。重なった書く範囲のうち入力の順で最初のものを表の位置で言う: `set_cells` は `{row} 行 {column} 列`、`insert_rows` の `before`・`after` と `delete_rows` は `{row} 行`、`insert_rows` の `at` は `表の先頭`・`表の末尾`、`insert_columns` の `before`・`after` と `delete_columns` は `{column} 列`、`insert_columns` の `at` は `表の左端`・`表の右端`。誰と `{version}` はテキストのツールと同じ。確かめられないときは上の文の `read_document` を `read_table` にする）

## 受け入れ条件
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
- **MCP-018**: 相対パス `a.md` を `read_document` に渡したとき、`isError: true` で text が `INVALID_ARGUMENT: path は絶対パスで指定してください: a.md` になる
- **MCP-019**: 3 行の文書に `read_document` を `startLine: 3`・`endLine: 2` で呼んだとき、`INVALID_ARGUMENT` のエラーになる。`startLine: 0` でも `INVALID_ARGUMENT` になる
- **MCP-020**: 中身が `一\n二\n三\n` の文書に `read_document` を `startLine: 4` で呼んだとき、説明に `3` を含む `INVALID_ARGUMENT` のエラーになる。`startLine: 2`・`endLine: 10` では `content` が `2\t二\n3\t三` になる
- **MCP-021**: 中身が空の文書に `list_documents`・`read_document` を呼んだとき、`lineCount` が 1、`content` が `1\t` になる
- **MCP-022**: `/Users/u/a.md` を開いているとき、`read_document` を `path: "/Users/u/x/../a.md"` で呼ぶと `a.md` の内容が返り、結果の `path` は `/Users/u/a.md` になる
- **MCP-023**: `# A ##\n### C\n    # 字下げ\n#タグ\n#\n\`\`\`\n# 閉じない\n` に `get_outline` を呼んだとき、見出しが `A`（level 1・line 1・path `A`）と `C`（3・2・`A > C`）の 2 つだけになる（4 個の空白の行・`#` の直後に空白のない行・文が空の行・閉じないフェンスの中の行は入らない）
- **MCP-024**: 正しいトークンでも `Host: example.com:{ポート}` を付けたリクエストは HTTP 403、本文 `Forbidden: Host` になる。`Host: LOCALHOST:{ポート}` なら受け付ける
- **MCP-025**: 正しいトークンでも `Origin: null`・`Origin: https://127.0.0.1:{ポート}` を付けたリクエストは HTTP 403、本文 `Forbidden: Origin` になる。`Origin: http://localhost:{ポート}` なら受け付ける
- **MCP-026**: `Host` と `Origin` がどちらも違い、トークンもないリクエストは、HTTP 403・本文 `Forbidden: Host` になる。`Host` が正しく `Origin` が違い、トークンがないリクエストは、HTTP 403・本文 `Forbidden: Origin` になる
- **MCP-027**: トークンがない・違うリクエストへの HTTP 401 の応答には、ヘッダ `WWW-Authenticate: Bearer` と本文 `Unauthorized` が付く。`/mcp` への POST・GET・DELETE のどれでも同じになる
- **MCP-028**: トークンを作り直した直後、古いトークンのリクエストは HTTP 401 になり、新しいトークンでの初期化は成功する。作り直す前に始まっていたセッションは、その時点で終わる
- **MCP-029**: 初期化した後、`Mcp-Session-Id` を付けた DELETE を送ったとき、そのセッションが終わり、接続中のセッションから消える。リクエストのないまま 10 分たったセッションも終わる
- **MCP-030**: `clientInfo.name` が `  `（空白だけ）のセッションの名前は `agent`、` claude-code ` のセッションの名前は `claude-code` になる
- **MCP-031**: `clientInfo.name` が `claude-code` のセッション A・B・C をこの順に始めると名前が `claude-code`・`claude-code #2`・`claude-code #3` になる。B が終わった後に始めた D は `claude-code #2`、さらに A が終わった後に始めた E は `claude-code` になり、C の名前は `claude-code #3` のまま変わらない
- **MCP-032**: 正しい `Host`・トークンで `/other` に送ったリクエストは HTTP 404 になる
- **MCP-033**: 中身が `aaa` の文書に `replace_text` を `oldText: "aa"` で呼んだとき、説明に `2` を含む `AMBIGUOUS` のエラーになり、文書は変わらない
- **MCP-034**: 中身が `一\n二\n` の文書に `insert_text` を `at: "end"`・`text: "追加\n"` で呼んだとき、文書が `一\n二\n追加\n` になり、結果の `startLine`・`endLine` がどちらも 3 になる
- **MCP-035**: 成功した編集の `editId` は `edit-1`・`edit-2` … の形で、続けて 2 回成功したとき別の値になる。エラーになった呼び出しの後も番号は飛ばない
- **MCP-036**: `insert_text` に `at: "middle"` を渡したとき、位置を 1 つも渡さないとき、`oldText: ""` の `replace_text` を呼んだときは、どれも `INVALID_ARGUMENT` のエラーになり文書は変わらない
- **MCP-037**: MCP-006 の文書に `replace_section` を `heading: "スク"` で呼んだとき `HEADING_NOT_FOUND`、`heading: "企画 > "` で呼んだとき `INVALID_ARGUMENT` のエラーになる。`heading: " 企画 >  リスク "` なら `リスク` の節が置き換わる
- **MCP-038**: 中身が `## 目的\n本文` の文書に `insert_text` を `sectionEnd: "目的"`・`text: "追加\n"` で呼んだとき、文書が `## 目的\n本文\n追加\n` になる
- **MCP-039**: `replace_text` で `oldText` と `newText` に同じ `古い文` を渡したとき、成功して `editId` が返り、文書は変わらない
- **MCP-040**: 初期化したセッションがあるときにポートを別の空いているポートに変えたとき、そのセッションが終わり、接続中のセッションから消える（[app.md](app.md)）。新しいポートでの初期化は新しいセッションとして始まる。アプリを終了して MCP サーバが止まったときも、接続中のセッションが終わり、接続中のセッションから消える
- **MCP-045**: 中身が `名前,数\nりんご,3\nみかん,5\n` の `a.csv` に `set_cells` を `cells: [{row: 2, column: 2, oldValue: "3", value: "4"}]` で呼んだとき、文書が `名前,数\nりんご,4\nみかん,5\n` になり、`editId` と `startRow: 2`・`endRow: 2` が返り、そのあとの `read_table` の 2 行 2 列が `4` になる
- **MCP-046**: MCP-045 の `a.csv` に `set_cells` を `row: 2`・`column: 2`・`oldValue: "9"` で呼んだとき、説明に今の値 `3` を含む `VALUE_MISMATCH` のエラーになり、文書は変わらない。2 つのセルを指して 1 つだけの `oldValue` が外れたときも `VALUE_MISMATCH` になり、どちらのセルも変わらない
- **MCP-047**: MCP-045 の `a.csv` で、人間が 1 行目の下に `ぶどう,7` の行を足した直後に、エージェントが足す前の番号で `set_cells`（`row: 2`・`column: 2`・`oldValue: "3"`）を呼んだとき、`VALUE_MISMATCH` のエラーになり、人間の足した `ぶどう,7` は書き換わらない
- **MCP-048**: MCP-045 の `a.csv` に `insert_rows` を `at: "end"`・`rows: [["ぶどう"]]` で呼んだとき、文書の末尾に `ぶどう,\n` が入る。`after: {row: 2, values: ["りんご", "3"]}`・`rows: [["ぶどう", "7"]]` で呼んだとき、`りんご,3` の次の行に `ぶどう,7` が入り、`startRow: 3`・`endRow: 3` が返る
- **MCP-049**: MCP-045 の `a.csv` に `delete_rows` を `rows: [{row: 3, values: ["みかん", "5"]}]` で呼んだとき、`みかん,5` の行が消えて文書が `名前,数\nりんご,3\n` になり、`deletedCount: 1` が返る
- **MCP-050**: MCP-045 の `a.csv` に `insert_columns` を `after: {column: 1, firstRowValue: "名前"}`・`columns: [["色", "赤"]]` で呼んだとき、文書が `名前,色,数\nりんご,赤,3\nみかん,,5\n` になり、`startColumn: 2`・`endColumn: 2` が返る。続けて `delete_columns` を `columns: [{column: 2, firstRowValue: "色"}]` で呼ぶと、文書が `名前,数\nりんご,3\nみかん,5\n` に戻り、`deletedCount: 1` が返る
- **MCP-051**: MCP-045 の `a.csv` に `set_cells` で `row: 10` を指したとき説明に今の `rowCount` の `3` を含む `OUT_OF_RANGE`、`a.md` に `set_cells` を呼んだとき `UNSUPPORTED_DOCUMENT`、`a.csv` に `delete_rows` で同じ行を 2 回指したとき `INVALID_ARGUMENT` のエラーになり、どれも文書は変わらない
- **MCP-052**: MCP-045 の `a.csv` に `set_cells` で 2 行 1 列（`oldValue: "りんご"`）の値を `a,"b"` にしたとき、そのセルのテキストが `"a,""b"""` になり、`read_table` の 2 行 1 列が `a,"b"` になる。ほかのセルのテキストは変わらない
- **MCP-054**: MCP-045 の `a.csv` で、人間が（ウィンドウから）2 行 1 列の `りんご` を `青りんご` に書き換えるのと同時に、エージェントが `set_cells` で 3 行 2 列（`oldValue: "5"`）を `6` に書き換えたとき、収束したあとの文書が `名前,数\n青りんご,3\nみかん,6\n` になる
- **MCP-055**: `/Users/u/a.md` と `/Users/u/b.md` を開き、人間が `a.md` にだけ文字を打って保存していないとき、`list_documents` が `a.md` に `unsaved: true`、`b.md` に `unsaved: false` を返す。人間が `a.md` で Cmd+S を押して保存を書き終えたあとは、`a.md` も `unsaved: false` になる
- **MCP-056**: 中身が `一\n二\n三\n` の保存済みの文書 `a.md` で、エージェントが `replace_text` を `oldText: "三"`・`newText: "参"` で呼んだ直後に `read_document` を `startLine: 1`・`endLine: 1` で呼んだとき、`content` が `1\t一`、`unsaved` が `true` になる。人間がそのエージェントの編集を取り消して本文が `一\n二\n三\n` に戻ったあとは、`read_document` の `unsaved` が `false` になる
- **MCP-057**: `tools/list` の `list_documents` の `outputSchema` で `documents` の各要素に、`read_document` の `outputSchema` の最上位に、`unsaved`（`boolean`、必須）があり、2 つのツールの `description` に `unsaved` と、保存は人間が行うことの説明がある
- **MCP-058**: `/events` に正しいトークンなしで GET したとき HTTP 401・ヘッダ `WWW-Authenticate: Bearer`・本文 `Unauthorized` になる。正しいトークンでも `Origin: https://example.com` を付けたとき HTTP 403・本文 `Forbidden: Origin`、`Host: example.com:{ポート}` を付けたとき HTTP 403・本文 `Forbidden: Host` になる。正しいトークンでの POST は HTTP 405・ヘッダ `Allow: GET`・本文 `Method Not Allowed` になる
- **MCP-060**: `/Users/u/a.md` を開いているとき、正しいトークンで `POST /hooks/claude-code/pre-tool-use` に `{"tool_name": "Edit", "tool_input": {"file_path": "/Users/u/a.md"}}` を送ると、HTTP 200 で `hookSpecificOutput.hookEventName` が `PreToolUse`、`hookSpecificOutput.permissionDecision` が `deny`、`hookSpecificOutput.permissionDecisionReason` が `/Users/u/a.md は with-editor で開いている文書で` で始まり `replace_text` を含む本文が返る。`tool_name` が `Write`・`MultiEdit` でも同じになり、`NotebookEdit` は `tool_input.notebook_path` で同じになる。開いていない `/Users/u/b.md` を指したとき、`tool_name` が `Read` のときは、本文が `{}` になる
- **MCP-061**: MCP-060 で、人間が `a.md` に文字を打って保存していないとき、`permissionDecisionReason` が `ディスクのファイルはアプリの内容より古いです。` で終わる。人間が `a.md` で Cmd+S を押して保存を書き終えたあとは、`permissionDecisionReason` に `ディスクのファイルはアプリの内容より古いです。` を含まない
- **MCP-062**: `/Users/u/link.md` が開いている `/Users/u/a.md` へのシンボリックリンクのとき、`tool_input.file_path` が `/Users/u/link.md` の `Edit` の問い合わせは止められ、`permissionDecisionReason` が `/Users/u/a.md は` で始まる。`cwd` が `/Users/u` で `tool_input.file_path` が `a.md` のときも止められる。`cwd` がなく `file_path` が `a.md` のときは本文が `{}` になる
- **MCP-063**: `/hooks/claude-code/pre-tool-use` に、トークンなしで POST したとき HTTP 401・本文 `Unauthorized`、正しいトークンで JSON でない本文を POST したとき HTTP 400・本文 `Bad Request`、正しいトークンで GET したとき HTTP 405・ヘッダ `Allow: POST`・本文 `Method Not Allowed` になる。エージェントが接続していない状態で問い合わせを送ったあとも、文書のウィンドウの下端は「エージェントの接続なし」のまま（[agent-edits.md](agent-edits.md) の AGENT-014）
- **MCP-064**: `WITH_EDITOR_SETTINGS` に今のポートとトークンを書いた設定ファイルを指して `scripts/claude-code/pre-tool-use.sh` を起動し、MCP-060 の `Edit` の入力を標準入力に渡したとき、標準出力に `permissionDecision` が `deny` の JSON が出て終了コード 0 になる。設定ファイルのポートで何も待ち受けていないとき・設定ファイルがないとき・設定ファイルのトークンが違うときは、標準出力が空で終了コード 0 になる
- **MCP-065**: 文書に `read_document` を呼んだとき、結果に 1 以上の整数の `version` があり、人間が 1 文字打ったあとの `read_document` の `version` はそれより大きい。同じ時点の `list_documents` のその文書と `get_outline` にも同じ `version` が出る。`tools/list` の `list_documents`（`documents` の各要素）・`read_document`・`get_outline`・`replace_text`・`insert_text`・`replace_section` の `outputSchema` に `version`（`integer`、必須）があり、`replace_text`・`insert_text`・`replace_section` の `inputSchema` に必須でない `baseVersion`（`integer`）がある
- **MCP-066**: 中身が `一\n古い文\n三\n` の文書で `read_document` の `version` を v とし、人間が 3 行目を `参` に書き換えたあと、`replace_text` を `oldText: "古い文"`・`newText: "新しい文"`・`baseVersion: v` で呼んだとき、成功して 2 行目が `新しい文` になる。結果の `version` は、そのあとの `read_document` の `version` と同じになる
- **MCP-067**: MCP-066 の文書で v を読んだあと、人間が `古い文` の `古い` と `文` の間に `とても` を打ってから Cmd+Z で消し、本文が `一\n古い文\n三\n` に戻ったあとに、`replace_text` を `oldText: "古い文"`・`newText: "新しい文"`・`baseVersion: v` で呼んだとき、text が `CONFLICT: oldText に一致した範囲を、version {v} のあとに人間が変更しました` で始まるエラーになり、文書は変わらず、編集の一覧（[agent-edits.md](agent-edits.md)）も増えない。同じ呼び出しを `baseVersion` なしで行うと成功する
- **MCP-068**: MCP-066 の文書で、セッション A が v を読み、`insert_text` を `at: "end"`・`text: "追加\n"`・`baseVersion: v` で呼んで成功したあと、A が同じ v で `replace_text`（`oldText: "追加"`・`newText: "足した"`）を呼ぶと成功する。A の `insert_text` のあとに、別のセッション B が同じ v で同じ `replace_text` を呼ぶと、説明に `エージェント「{A のエージェントの名前}」` を含む `CONFLICT` のエラーになる
- **MCP-069**: `replace_text` に `baseVersion: 0`・`baseVersion: "3"`・`baseVersion: 1.5` を渡したときは、どれも `INVALID_ARGUMENT: baseVersion は read_document などが返した version（1 以上の整数）で指定してください。` のエラーになる。今の `read_document` の `version` より 1000 大きい値を渡したときは、説明に今の `version` を含む `INVALID_ARGUMENT` のエラーになる。どれも文書は変わらない
- **MCP-070**: `a.md` を開いて `read_document` の `version` を v とし、`a.md` を閉じて開き直したあとに `replace_text` を `baseVersion: v` で呼んだとき、text が `CONFLICT: version {v} のあとの変更を確かめられません` で始まるエラーになり、文書は変わらない
- **MCP-071**: MCP-006 の文書で v を読んだあと、人間が `## リスク` の節の本文の `# コード` を `# コード2` に書き換えたとき、`replace_section` を `heading: "目的"`・`content: "新しい目的\n"`・`baseVersion: v` で呼ぶと成功し、`heading: "リスク"`・`content: "なし\n"`・`baseVersion: v` で呼ぶと説明に `節「企画 > リスク」の本文` を含む `CONFLICT` のエラーになり、`リスク` の節は変わらない
- **MCP-072**: 中身が `一\n古い文\n三\n` の未保存の変更がない文書で v を読んだあと、アプリの外でファイルの 2 行目が `古い本文` に変わって文書に取り込まれた（[files.md](files.md) の「外部の変更」）とき、`replace_text` を `oldText: "古い本文"`・`newText: "新しい文"`・`baseVersion: v` で呼ぶと、説明に `アプリの外` を含む `CONFLICT` のエラーになり、文書は変わらない
- **MCP-073**: `tools/list` の `read_table`・`set_cells`・`insert_rows`・`delete_rows`・`insert_columns`・`delete_columns` の `outputSchema` に `version`（`integer`、必須）があり、表のツールの 5 つの `inputSchema` に必須でない `baseVersion`（`integer`）がある。MCP-045 の `a.csv` に `read_table` を `startRow: 2`・`endRow: 2` で呼んだときの `version` は、同じ時点の範囲なしの `read_table` と `read_document` の `version` と同じになる
- **MCP-074**: MCP-045 の `a.csv` で `read_table` の `version` を v とし、人間が 2 行 1 列の `りんご` を `青りんご` に書き換えたあと、`set_cells` を `cells: [{row: 3, column: 2, oldValue: "5", value: "6"}]`・`baseVersion: v` で呼んだとき、成功して文書が `名前,数\n青りんご,3\nみかん,6\n` になる。結果の `version` は、そのあとの `read_table` の `version` と同じになる
- **MCP-075**: MCP-045 の `a.csv` で v を読んだあと、人間が 2 行 2 列を `4` にしてから `3` に戻したとき、`set_cells` を `cells: [{row: 2, column: 2, oldValue: "3", value: "9"}]`・`baseVersion: v` で呼ぶと、text が `CONFLICT: 2 行 2 列を、version {v} のあとに人間が変更しました` で始まるエラーになり、文書は変わらず、編集の一覧（[agent-edits.md](agent-edits.md)）も増えない。同じ呼び出しを `baseVersion` なしで行うと成功する
- **MCP-076**: MCP-045 の `a.csv` で v を読んだあと、人間が 3 行 1 列の `みかん` を `夏みかん` に書き換えたとき、`delete_rows` を `rows: [{row: 3, values: ["夏みかん", "5"]}]`・`baseVersion: v` で呼ぶと、`CONFLICT: 3 行を` で始まるエラーになり、文書は変わらない。`rows: [{row: 3, values: ["みかん", "5"]}]`・`baseVersion: v` で呼ぶと、`CONFLICT` ではなく `VALUE_MISMATCH` のエラーになる
- **MCP-077**: MCP-045 の `a.csv` で v を読んだあと、人間が 2 行 2 列を `4` に書き換えたとき、`insert_rows` を `after: {row: 2, values: ["りんご", "4"]}`・`rows: [["ぶどう", "7"]]`・`baseVersion: v` で呼ぶと、`CONFLICT: 2 行を` で始まるエラーになり、文書は変わらない。`at: "end"`・`rows: [["ぶどう", "7"]]`・`baseVersion: v` で呼ぶと成功し、文書の末尾に `ぶどう,7\n` が入る
- **MCP-078**: MCP-045 の `a.csv` で v を読んだあと、人間が 2 行 2 列を `4` に書き換えたとき、`delete_columns` を `columns: [{column: 2, firstRowValue: "数"}]`・`baseVersion: v` で呼ぶと、`CONFLICT: 2 列を` で始まるエラーになり、文書は変わらない。`insert_columns` を `before: {column: 1, firstRowValue: "名前"}`・`columns: [["番号", "1", "2"]]`・`baseVersion: v` で呼ぶと成功し、文書が `番号,名前,数\n1,りんご,4\n2,みかん,5\n` になる
- **MCP-079**: MCP-045 の `a.csv` に `set_cells`（`cells: [{row: 2, column: 2, oldValue: "3", value: "4"}]`）を `baseVersion: 0`・`baseVersion: "3"` で呼んだときは、どれも `INVALID_ARGUMENT: baseVersion は read_document などが返した version（1 以上の整数）で指定してください。` のエラーになる。今の `read_table` の `version` より 1000 大きい値を渡したときは、説明に今の `version` を含む `INVALID_ARGUMENT` のエラーになる。`a.csv` を閉じて開き直したあとに、閉じる前の `read_table` の `version` を渡したときは、text が `CONFLICT: version {v} のあとの変更を確かめられません` で始まり `read_table` を含むエラーになる。どれも文書は変わらない
- **MCP-080**: 正しいトークンで初期化したとき成功し、`tools/list` に `list_documents`・`create_untitled_document`・`read_document`・`get_outline`・`replace_text`・`insert_text`・`replace_section`・`read_table`・`set_cells`・`insert_rows`・`delete_rows`・`insert_columns`・`delete_columns`・`read_chat_messages`・`post_chat_message`・`list_comments`・`add_comment`・`reply_comment`・`resolve_comment` の 19 個が出て、どれにも説明と `outputSchema` が付く。`read_chat_messages` と `list_comments` の説明に、そのとき待ち受けているポートの `http://127.0.0.1:{ポート}/events` が入り、`list_comments` の説明に `comment.added`、`add_comment` の説明に本文を変えないことが入る
- **MCP-081**: `add_comment` の `anchorText` が文書にないとき `NOT_FOUND: anchorText に一致する箇所がありません。` で始まるエラー、3 か所にあるとき説明に `3` と `anchorText` を含む `AMBIGUOUS` のエラー、`anchorText: ""` のとき `INVALID_ARGUMENT` のエラーになり、どれも `list_comments` のスレッドは増えず、文書は変わらない
- **MCP-082**: 1 つの文書のウィンドウのタブ `a.md`・`b.md` で `b.md` を選んでいるとき、`list_documents` が `a.md` に `active: false`・`focused: false`、`b.md` に `active: true`・`focused: true` を返す。`a.md` のタブを選んで 0.5 秒以内に呼ぶと、`a.md` が `active: true`・`focused: true`、`b.md` が `active: false`・`focused: false` になる
- **MCP-083**: 文書のウィンドウ 1 のタブ `a.md`（選んでいる）・`b.md` と、文書のウィンドウ 2 のタブ `c.md` があり、ウィンドウ 2 を前面にしたとき、`list_documents` で `a.md` と `c.md` が `active: true`、`b.md` が `active: false` になり、`focused` は `c.md` だけが `true` になる。そのあと設定のウィンドウを前面にしても `c.md` だけが `focused: true` のまま。続けてウィンドウ 2 を閉じると、`list_documents` が `a.md`・`b.md` を返し、`a.md` が `focused: true` になる
- **MCP-084**: `tools/list` の `list_documents` の `outputSchema` で `documents` の各要素に `active`・`focused`（`boolean`、必須）があり、`list_documents` の `description` に `focused` と、それが人間が最後に見ていた文書であることの説明がある。開いている文書が 1 つもないとき、`list_documents` の `documents` は空の配列になる
- **MCP-085**: `/Users/u/a.md`・`/Users/u/b.md` をこの順に開いたとき、`list_documents` が `a.md` に `documentId: "doc-1"`、`b.md` に `documentId: "doc-2"` を返す。`b.md` を閉じて開き直すと、`list_documents` の `b.md` は `documentId: "doc-3"` になり、`a.md` は `doc-1` のまま
- **MCP-086**: 中身が `一\n二\n三\n` の `a.md` だけを開いているとき、`read_document` を `documentId: "doc-1"` で呼ぶと、`path` で呼んだときと同じ `content`・`lineCount` と、`documentId: "doc-1"`・`path: "/Users/u/a.md"` が返る。`insert_text` を `documentId: "doc-1"`・`at: "end"`・`text: "四\n"` で呼ぶと成功し、文書が `一\n二\n三\n四\n` になる
- **MCP-087**: 開いている `x/a.md` の `documentId` を d とし、`x/a.md` を削除して `ファイルが見つかりません` の帯の「別の場所に保存」で `y/b.md` を決めた（[files.md](files.md) の FILE-072）あと、`read_document` を `documentId: d` で呼ぶと成功し、結果の `documentId` が d、`path` が `y/b.md` のパスになる。`list_documents` の `y/b.md` の `documentId` も d のまま
- **MCP-088**: `a.md` を開いているとき、`read_document` を `path`（`a.md` のパス）と `documentId: "doc-1"` の両方で呼ぶと、text が `INVALID_ARGUMENT: path と documentId を同時に指定できません。` で始まるエラーになる。どちらも付けずに呼ぶと、text が `INVALID_ARGUMENT: path か documentId のどちらかを指定してください。` のエラーになる。`documentId: ""`・`documentId: 1` で呼ぶと、text が `INVALID_ARGUMENT: documentId は list_documents が返した文字列で指定してください。` のエラーになる
- **MCP-089**: `a.md`・`b.md` を開き、`b.md` の `documentId` を d として `b.md` を閉じたあと、`replace_text` を `documentId: d`・`oldText: "一"`・`newText: "壱"` で呼ぶと、text が `NOT_OPEN: {d} はアプリで開いていません。` で始まるエラーになり、`a.md` は変わらず、エージェントの編集の一覧（[agent-edits.md](agent-edits.md)）も増えない。`documentId: "x-1"` で呼んだときも `NOT_OPEN` になる
- **MCP-090**: `tools/list` の `list_documents` の `outputSchema` で `documents` の各要素に、`read_document` の `outputSchema` の最上位に、`documentId`（`string`、必須）がある。`read_document`・`get_outline`・`replace_text`・`insert_text`・`replace_section`・`read_table`・`set_cells`・`insert_rows`・`delete_rows`・`insert_columns`・`delete_columns`・`list_comments`・`add_comment` の `inputSchema` に、必須でない `path`・`documentId`（どちらも `string`）がある。`list_documents` の `description` に `documentId` の説明がある
- **MCP-091**: 中身が `一\n古い文\n三\n` の `a.md`（`documentId` を d）と `b.md` を開いているとき、`add_comment` を `documentId: d`・`anchorText: "古い文"`・`text: "言い換えたい"` で呼ぶと成功する。続けて `list_comments` を `documentId: d` で呼ぶと、そのスレッドだけが `documentId` が d・`path` が `a.md` のパスで返る。`list_comments` を `path` と `documentId` の両方で呼ぶと `INVALID_ARGUMENT: path と documentId を同時に指定できません。` で始まるエラー、`add_comment` を `path` も `documentId` も付けずに呼ぶと `INVALID_ARGUMENT: path か documentId のどちらかを指定してください。` のエラーになり、スレッドは増えない
- **MCP-092**: 設定ファイルがないとき・設定ファイルのトークンが違うときに、管の容量（64 KiB）より大きい約 768 KB の `Edit` の入力を標準入力に渡して `scripts/claude-code/pre-tool-use.sh` を起動すると、標準入力への書き込みは最後まで成功し（閉じた管に当たらない）、標準出力が空で終了コード 0 になる
- **MCP-093**: `名称未設定` を開いているとき、`list_documents` がその文書について `path: null`・`name: "名称未設定"`・`kind: "text"` と `documentId` を返す。その `documentId` で `insert_text` を `at: "end"`・`text: "追記\n"` で呼ぶと成功し、`read_document` を同じ `documentId` で呼ぶと `content` に `追記` があり、`path: null`・`unsaved: true` が返る。タブに `●` が出て、エージェントの編集の一覧（[agent-edits.md](agent-edits.md)）にその編集が出る。どのフォルダにもファイルは作られない
- **MCP-094**: `tools/list` の `list_documents` の `outputSchema` で `documents` の各要素の `path` と、`read_document` の `outputSchema` の `path` が、`string` か `null` の型で必須になっている。`名称未設定` を開いているとき、その `documentId` で `read_table` を呼ぶと、text が `UNSUPPORTED_DOCUMENT: {documentId} は表の文書ではありません` で始まるエラーになる。`名称未設定` を最初の保存で `n.md` にしたあと、`read_document` を同じ `documentId` で呼ぶと、`path` が `n.md` のパスになり、`path` に `n.md` のパスを渡しても同じ文書が返る
- **MCP-095**: `WITH_EDITOR_SETTINGS` を付けずに `HOME` を空のフォルダにして `scripts/claude-code/pre-tool-use.sh` を起動し、MCP-060 の `Edit` の入力を標準入力に渡したとき、`$HOME/Library/Application Support/local.with-editor.desktop/settings.json` がなく `$HOME/Library/Application Support/local.with-editor.app/settings.json` に今のポートとトークンがあれば、標準出力に `permissionDecision` が `deny` の JSON が出て終了コード 0 になる。両方にあり、`local.with-editor.desktop` の方に今のポートとトークン、`local.with-editor.app` の方に違うトークンがあるときも `deny` の JSON が出る（新しい場所を先に読む）。`local.with-editor.desktop` の方に違うトークン、`local.with-editor.app` の方に今のポートとトークンがあるときは、標準出力が空で終了コード 0 になる
- **MCP-096**: `npx tauri build --debug --bundles app` で作ったアプリのバンドル（`with-editor.app`）の `Contents/Resources/scripts/claude-code/pre-tool-use.sh` があり、実行できる権限が付き、中身がリポジトリの `scripts/claude-code/pre-tool-use.sh` と同じになる。`WITH_EDITOR_SETTINGS` に今のポートとトークンの設定ファイルを渡し、開いている文書への MCP-060 の `Edit` の入力を標準入力に渡してそのファイルを起動すると、標準出力に `permissionDecision` が `deny` の JSON が出て終了コード 0 になる。マニュアルの「Claude Code のフック」のページ（`docs/manual/ja/claude-code-hook.md`）の `.claude/settings.json` の設定例の `command` は `/Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh` になる
- **MCP-097**: 英語のマニュアルの「Claude Code のフック」のページ（`docs/manual/en/claude-code-hook.md`）の `.claude/settings.json` の設定例が JSON として読め、PreToolUse のフックの `command` が `/Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh` になる（日本語のページと同じ）
- **MCP-098**: `WITH_EDITOR_SETTINGS` を付けずに `HOME` を空のフォルダにして `scripts/claude-code/pre-tool-use.sh` を起動し、MCP-060 の `Edit` の入力を標準入力に渡したとき、`$HOME/Library/Application Support/local.with-editor.desktop.dev/settings.json` にだけ今のポートとトークンがある（`local.with-editor.desktop`・`local.with-editor.app` の `settings.json` はない）なら、標準出力が空で終了コード 0 になる。同じ状態で `WITH_EDITOR_SETTINGS` にその `local.with-editor.desktop.dev/settings.json` を渡すと、標準出力に `permissionDecision` が `deny` の JSON が出て終了コード 0 になる
- **MCP-099**: 名称未設定の文書が 1 つも開いていないとき、`create_untitled_document` を引数なしで呼ぶと成功し、`documentId`・`name: "名称未設定"`・`version` が返る。続けて `list_documents` を呼ぶと、その `documentId` の文書が `path: null`・`name: "名称未設定"`・`kind: "text"`・`lineCount: 1`・`unsaved: false`・`focused: true` で出る。その `documentId` で `insert_text` を `at: "end"`・`text: "下書き\n"` で呼ぶと成功し、`read_document` の `content` が `1\t下書き` になり `unsaved: true` が返る。呼ぶ前と後で、アプリのデータのフォルダ・作業のフォルダ・ホームのフォルダのどこにもファイルが増えない
- **MCP-100**: `claude-code` のセッションが `create_untitled_document` を `text: "# 案\r\n本文\r\n"` で呼ぶと成功し、`read_document` の `content` が `1\t# 案\n2\t本文` になり、`unsaved: true`、`version` が結果の `version` と同じになる。エージェントの編集の一覧（[agent-edits.md](agent-edits.md)）に名前 `claude-code`・ツール名 `create_untitled_document`・テキスト `# 案` の 1 件が出て、タブに `●` が出る。その編集を「取り消す」と本文が空になり、`unsaved: false` になる。結果の `version` を `baseVersion` にして `insert_text`（`at: "end"`）を呼ぶと `CONFLICT` にならず成功する
- **MCP-101**: `名称未設定` と `名称未設定 3` が開いているとき、`create_untitled_document` を呼ぶと結果の `name` が `名称未設定 2` になり、もう一度呼ぶと `名称未設定 4` になる。結果の `documentId` はそれまでに振ったどの文書の ID とも違う。`text: 1` で呼ぶと text が `INVALID_ARGUMENT: text は文字列で指定してください。` のエラーになり、文書は増えない（`list_documents` の数が変わらない）
- **MCP-102**: `tools/list` の `create_untitled_document` に、ファイルを作らないこと・保存は人間が行うことを含む説明と、`documentId`（`string`）・`name`（`string`）・`version`（`integer`）を必須にした `outputSchema` があり、`inputSchema` の `text`（`string`）は必須でない。英語を選んで起動したときも、結果の `name` は `名称未設定`
- **MCP-103**: 終了の手順を始め、未保存の文書の確かめのダイアログが出ている間に `create_untitled_document` を呼ぶと、text が `UNAVAILABLE: 名称未設定の文書を作れません` で始まるエラーになり、`list_documents` の文書は増えない。確かめのダイアログで「キャンセル」を押したあとに呼ぶと成功する
