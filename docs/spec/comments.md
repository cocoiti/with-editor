# コメント

## 概要
人間とエージェントは、本文を変えずに、文書の本文の範囲にコメントのスレッドを付けられる。スレッドには返信を重ねられ、解決できる（Google ドキュメント・Word・VS Code のコメントにならう）。人もエージェントも、付ける・返信する・解決するができる。人がアプリでスレッドを作る・返信する・解決する・再び開くと、エージェントに `GET /events` の SSE（イベントの流れ。[chat.md](chat.md)）で知らせる。エージェントは MCP のツール `list_comments`・`add_comment`・`reply_comment`・`resolve_comment` で読み書きする。

スレッドは本体のメモリだけに持ち、ファイルには残さない。タブ（文書）を閉じたら、その文書のスレッドは消える（[ADR](../adr/2026-11-29-comments-in-memory-sticky-range.md)）。範囲は本文の変更（人・エージェント・アプリの外・取り消し）に合わせて動く。この領域は、スレッドと返信の形、範囲の追跡、解決、寿命、MCP のツール、イベントを扱う。

ツールの結果・`description`・`outputSchema`・エラーの形と、`path` の解決・`NOT_OPEN` は [mcp.md](mcp.md) の「ツール」「エラー」「文書の範囲」と同じ。イベントの流れの接続の規則は [chat.md](chat.md) の「イベントの流れ」で扱う。

## 用語
| 用語 | 意味 |
|---|---|
| スレッド | 文書の本文の 1 つの範囲に付いた、コメントの並び。形は下の「スレッド」 |
| コメント | スレッドの 1 件の発言。最初のコメントはスレッドを作った人のもの、2 件目からは返信 |
| 範囲 | スレッドが付いている本文の文字の並び。細部は下の「範囲」 |
| 解決済み | スレッドの `state` が `"resolved"` であること。細部は下の「解決」 |
| 人の操作 | 人がアプリでスレッドを作る（本文の範囲を選んで最初のコメントを書く）・返信する・解決する・再び開くこと |

## 振る舞い

### スレッド
- 形: `{"threadId", "documentId", "path", "state", "rangeDeleted", "startLine", "endLine", "quotedText", "currentText", "comments", "createdAt", "resolvedAt"}`
  - `threadId`: `thread-{番号}`（例 `thread-1`）。番号はアプリを起動してからの通し番号で 1 から、文書をまたいで振る。閉じた文書のスレッドの番号もほかのスレッドに振り直さない
  - `documentId`: スレッドの付いた文書の ID（[chat.md](chat.md) の用語の「文書の ID」）
  - `path`: 文書の今のパス（[mcp.md](mcp.md) の `list_documents` の `path` と同じ）。`ファイルが見つかりません` の帯の「別の場所に保存」（[files.md](files.md) の「ファイルがなくなったとき」）でパスが変われば、変わったあとのもの
  - `state`: `"open"` か `"resolved"`
  - `rangeDeleted`: 範囲の文字がすべて消えたかどうか（下の「範囲」）
  - `startLine`・`endLine`: 今の範囲の最初の文字と最後の文字の行（[mcp.md](mcp.md) の「行」と同じ数え方で 1 から）。範囲が改行で終わるときは、その改行を除いた最後の文字の行にする。`rangeDeleted` が `true` なら、範囲がなくなった位置の行を両方に入れる
  - `quotedText`: スレッドを作ったときの範囲の文字。あとで変えない
  - `currentText`: 今の範囲の文字。`rangeDeleted` が `true` なら `""`
  - `comments`: `[{"commentId", "author", "text", "createdAt"}]` を古い順。1 件以上
    - `commentId`: `comment-{番号}`（例 `comment-1`）。番号はアプリを起動してからの通し番号で 1 から、スレッドと文書をまたいで振る
    - `author`: 人のコメントは `{"kind": "human"}`、エージェントのコメントは `{"kind": "agent", "name": "{エージェントの名前}"}`（[chat.md](chat.md) の「メッセージ」の `author` と同じ形。呼んだセッションのエージェントの名前）
    - `text`: 下の「コメントの文」の規則で整えた文
  - `createdAt`（スレッドとコメント）・`resolvedAt`: 時刻。RFC 3339 で、ローカルの時差付き・秒まで（例 `2026-11-29T10:15:30+09:00`）。スレッドの `createdAt` は最初のコメントの `createdAt` と同じ。`resolvedAt` は解決したときの時刻で、解決済みでなければ `null`
- 上限: 1 つの文書のスレッドは 500 個まで（解決済みを含む）。1 つのスレッドのコメントは 200 個まで（最初のコメントを含む）。超える操作は何も変えずにエラーにする（下の「MCP のツール」のエラーの文。人の操作でも同じ文）
- スレッドの操作は、文書ごとに受け取った順に 1 つずつ行い、本文の変更と同じ順序で扱う（範囲を決める間に本文の変更は割り込まない。[sync.md](sync.md)）

### コメントの文
- CRLF を LF にし、前後の空白（スペース・タブ・改行）を除いたものを文にする
- 除いたあとが 1〜5000 文字（Unicode のコードポイントの数）でなければ受け付けず、何も変えずにエラーにする。エラーの文は `INVALID_ARGUMENT: text は空でない 5000 文字までの文字列で指定してください。`（人の操作でも同じ文）

### 範囲
- スレッドを作るときの範囲は 1 文字以上。人の操作で空の範囲を指したときは、`INVALID_ARGUMENT: コメントを付ける範囲を 1 文字以上選んでください。` のエラーにし、スレッドを作らない
- 範囲は本文の変更（人間の編集・エージェントの編集・取り込んだアプリの外の変更・人間の取り消し）に合わせて動き、作ったときと同じ文字の間を指す。始まりは範囲の最初の文字に、終わりは範囲の最後の文字に付く。範囲の端のすぐ外（最初の文字の直前・最後の文字の直後）に入った文字は範囲に入らない
- 範囲の中の文字が変わっても範囲はそのまま残り、`currentText` が変わる。範囲の中に入った文字は範囲に入る
- 範囲の文字がすべて消えたら、`rangeDeleted` を `true` にする。一度 `true` になったら、その位置に文字が入っても、人間の取り消し（Cmd+Z）で消えた文字が戻っても、`true` のままで `currentText` は `""` のまま。スレッドは消さない
- 範囲の端を変える操作はない

### 本文と記録への影響
- スレッドの操作（作る・返信する・解決する・再び開く）は本文を変えない。文書の版（`version`。[mcp.md](mcp.md) の「版と重なりの確かめ」）を進めず、未保存の印（[files.md](files.md) の「未保存」）も付けない
- スレッドの操作はエージェントの編集として記録しない（[agent-edits.md](agent-edits.md) の強調・カーソル・編集の一覧は変わらない）
- 人間の取り消し（Cmd+Z。[editor.md](editor.md)）の対象にしない。取り消しでスレッドの操作は戻らない
- `add_comment` は `baseVersion` を受けない。`anchorText` は呼ばれた時点の本文で探し、そのあとの本文の変更には範囲が追従する（[mcp.md](mcp.md) の `CONFLICT` は本文を書く呼び出しだけに当てる）

### 解決
- 解決すると、`state` を `"resolved"` にし、`resolvedAt` にその時刻を入れる。解決済みのスレッドも、タブを閉じるまで残る
- 解決済みのスレッドに返信すると、`state` を `"open"` に戻し、`resolvedAt` を `null` にする（Google ドキュメントと同じ）
- 解決済みのスレッドを解決しても成功にし、何も変えない（`resolvedAt` も変えず、イベントも出さない）
- 人の操作の「再び開く」は、解決済みのスレッドの `state` を `"open"` に戻し、`resolvedAt` を `null` にする。解決済みでないスレッドに「再び開く」をしても成功にし、何も変えない（イベントも出さない）。MCP のツールに「再び開く」はなく、エージェントは返信で開き直す

### 寿命
- スレッドは本体のメモリだけに持つ。ディスクには書かない
- タブ（文書）を閉じたら、その文書のスレッドをすべて捨てる。同じファイルを開き直しても戻らない。アプリを終了したら消える
- 閉じる・終了するときに、スレッドがあることは確かめない（[files.md](files.md) の「閉じる」の手順は変わらない）
- 保存（[files.md](files.md) の「保存」）・アプリの外での変更の取り込み・`ファイルが見つかりません` の帯が出ている間とその帯の「別の場所に保存」のあとも、スレッドは残る。アプリの外の変更を取り込んだときは、取り込みの差分に合わせて範囲が動く

### MCP のツール
どのツールも本文を変えず、エージェントの編集として記録しない。

| ツール | 入力 | 成功の結果 |
|---|---|---|
| `list_comments` | 任意で `path`、任意で `includeResolved`（真偽、既定 `false`） | `{"threads": [スレッド]}` |
| `add_comment` | `path`・`anchorText`・`text` | `{"threadId", "commentId", "startLine", "endLine"}` |
| `reply_comment` | `threadId`・`text` | `{"commentId", "state"}`。`state` は返信したあとのスレッドの `state`（いつも `"open"`） |
| `resolve_comment` | `threadId` | `{"threadId", "state": "resolved"}` |

`list_comments`:
- `path` を指したときはその文書の、指さないときは開いているすべての文書のスレッドを返す。開いている文書がなければ `threads` は空の配列
- `includeResolved` が `false`（または省略）なら解決済みでないスレッドだけ、`true` なら解決済みも含めて返す
- 並び: 文書の開いた順（`list_documents` の順）。1 つの文書の中は範囲の始まりの順（同じなら作った順）で、`rangeDeleted` が `true` のものはその文書の最後に作った順で並べる
- `description` は日本語 1〜2 文で、文書の範囲に付いたコメントのスレッドを返すこと、人がアプリでコメントを付けると `http://127.0.0.1:{ポート}/events` の SSE に `comment.added` が届くことを書く。`{ポート}` は `tools/list` に答えたときに待ち受けているポート

`add_comment`:
- `anchorText` を今の本文で探し、ちょうど 1 か所に一致したら、その範囲にスレッドを作り、`text` を最初のコメントとして入れる
- 一致の規則は `replace_text` の `oldText` と同じ（[mcp.md](mcp.md) の「編集のツールの細部」。CRLF を LF にしてから完全一致で探し、重なり合う一致も別々に数える）。エラーも同じで、説明の入力の名前は `anchorText`（`NOT_FOUND: anchorText に一致する箇所がありません。…`・`AMBIGUOUS: anchorText が 3 か所に一致します。…`・`INVALID_ARGUMENT: anchorText は空にできません。`）
- 表の文書（[table.md](table.md)）にも使える。`anchorText` は表のテキストで一致を探す
- 結果の `startLine`・`endLine` は作ったスレッドの範囲の行（「スレッド」の `startLine`・`endLine` と同じ）
- `description` は日本語 1〜2 文で、本文の範囲にコメントのスレッドを付けること、本文は変えないことを書く

`reply_comment`:
- `threadId` のスレッドの最後に `text` のコメントを足す。解決済みなら開き直す（上の「解決」）
- `description` は日本語 1〜2 文で、スレッドに返信すること、解決済みのスレッドは返信で開き直ることを書く

`resolve_comment`:
- `threadId` のスレッドを解決する（上の「解決」）
- `description` は日本語 1〜2 文で、スレッドを解決すること、解決済みのスレッドは `list_comments` の `includeResolved: true` で読めることを書く

どのツールも `tools/list` に `outputSchema` を付ける。

エラー（形は [mcp.md](mcp.md) の「エラー」。何も変えない）:
- `path` が開いている文書でない: `NOT_OPEN`（[mcp.md](mcp.md)）。`path` が絶対パスでない: `INVALID_ARGUMENT: path は絶対パスで指定してください: {path}`
- `add_comment` の `path` がない: `INVALID_ARGUMENT: path は絶対パスで指定してください: {path}`（`{path}` は空）
- `includeResolved` が真偽でない: `INVALID_ARGUMENT: includeResolved は true か false で指定してください。`
- `text` がない・文字列でない・「コメントの文」に合わない: `INVALID_ARGUMENT: text は空でない 5000 文字までの文字列で指定してください。`
- `threadId` がない・文字列でない・空: `INVALID_ARGUMENT: threadId は list_comments が返した文字列で指定してください。`
- `threadId` のスレッドがない（閉じた文書のスレッドを含む）: `THREAD_NOT_FOUND: {threadId} はありません。list_comments で今のスレッドを確かめてください。`
- 上限: `INVALID_ARGUMENT: この文書のスレッドは 500 個までです。`・`INVALID_ARGUMENT: このスレッドのコメントは 200 個までです。`
- 判定の順: 入力の形の `INVALID_ARGUMENT` → `NOT_OPEN`・`THREAD_NOT_FOUND` → `NOT_FOUND`・`AMBIGUOUS` → 上限の `INVALID_ARGUMENT`

### イベント
- 人の操作だけをイベントの流れ（[chat.md](chat.md) の「イベントの流れ」）に出す。エージェントの操作（MCP のツール）は出さない（エージェントが自分や別のエージェントの操作を受けて反応し続けないため。チャットのエージェントのメッセージと同じ）
- 何も変えなかった操作（解決済みのスレッドの解決、解決済みでないスレッドの再び開く）と、エラーになった操作は出さない

| 種類 | いつ |
|---|---|
| `comment.added` | 人がスレッドを作った |
| `comment.replied` | 人が返信した。解決済みのスレッドへの返信で開き直したときも、このイベントだけを出す（`thread.state` が `"open"` になっている） |
| `comment.resolved` | 人が解決した |
| `comment.reopened` | 人が「再び開く」で開き直した |

- `data`: `{"eventId", "type", "thread": スレッド, "commentId"}`。`thread` は「スレッド」の形で、イベントを作った時点の値。`commentId` は `comment.added`・`comment.replied` のとき入ったコメントの `commentId`、ほかは `null`
- チャットの「受け取り」は当てない。`Last-Event-ID` なしでつないだときに、それまでのコメントのイベントをまとめて送ることはしない。`Last-Event-ID` を付けてつなぎ直したときの送り直しは、ほかのイベントと同じに当てる（[chat.md](chat.md) の「つないだとき」）

## 受け入れ条件
- **COMMENT-001**: `clientInfo.name` が `claude-code` のセッションが、中身が `一\n古い文\n三\n` の `a.md` に `add_comment` を `anchorText: "古い文"`・`text: "言い換えたい"` で呼んだとき、`thread-` で始まる `threadId`・`comment-` で始まる `commentId`・`startLine: 2`・`endLine: 2` が返り、`read_document` の本文と `version` は変わらず、`unsaved` は `false` のまま、エージェントの編集の一覧（[agent-edits.md](agent-edits.md)）も増えない。続けて `list_comments` を呼ぶと、`threadId` が返したもの、`path` が `a.md` のパス、`documentId` が `doc-` で始まる文字列、`quotedText`・`currentText` が `古い文`、`state` が `open`、`rangeDeleted` が `false`、`resolvedAt` が `null` で、`comments` が `author` `{"kind": "agent", "name": "claude-code"}`・`text` `言い換えたい`・RFC 3339 の時差付きの `createdAt` のコメント 1 つだけのスレッドを 1 つ返す
- **COMMENT-002**: COMMENT-001 のあとに人間が文書の先頭に `x\ny\n` を打ったとき、`list_comments` のそのスレッドの `startLine`・`endLine` が 4 になる。続けて人間が `古い` と `文` の間に `とても` を打つと、`currentText` が `古いとても文` になり、`quotedText` は `古い文` のまま。続けて人間が範囲の直前（`古い` の前）に `[`、直後（`文` の後）に `]` を打つと、`currentText` は `古いとても文` のまま
- **COMMENT-003**: COMMENT-001 のあとに `replace_text` を `oldText: "古い文"`・`newText: ""` で呼んだとき、そのスレッドが `rangeDeleted: true`・`currentText: ""`・`startLine: 2`・`endLine: 2`・`quotedText: "古い文"` で残る。続けて人間が同じ位置に `古い文` と打っても `rangeDeleted: true`・`currentText: ""` のまま
- **COMMENT-004**: COMMENT-001 のあと未保存の変更がないときに、別のプログラムがファイルの 1 行目の前に `追加\n` を足したとき、取り込んだあとの `list_comments` のそのスレッドの `startLine`・`endLine` が 3 になり、`currentText` は `古い文` のまま
- **COMMENT-005**: COMMENT-001 のスレッドに `resolve_comment` を呼んだとき、`{"threadId", "state": "resolved"}` が返り、`list_comments` を引数なしで呼ぶと `threads` が空の配列、`includeResolved: true` で呼ぶとそのスレッドが `state: "resolved"`・RFC 3339 の時差付きの `resolvedAt` で出る。もう一度 `resolve_comment` を呼んでも成功し、`resolvedAt` は変わらない。続けて `reply_comment` を `text: "やはり直す"` で呼ぶと `state: "open"` が返り、`list_comments` を引数なしで呼ぶとそのスレッドが `state: "open"`・`resolvedAt: null`・コメント 2 つ（2 つ目の `text` が `やはり直す`）で出る
- **COMMENT-006**: `/events` につないでいる間に、人の操作で `a.md` の `古い文` の範囲に `text: "ここを見て"` のスレッドを作ったとき、1 秒以内に `event: comment.added` のイベントが届き、`data` の JSON の `type` が `comment.added`、`thread.threadId` が作った入口の返したもの、`thread.comments[0].author` が `{"kind": "human"}`、`thread.comments[0].text` が `ここを見て`、`commentId` が `thread.comments[0].commentId` と同じになる。続けてエージェントが `add_comment`・`reply_comment`・`resolve_comment` を呼んだときは、`/events` に `data:` の行が増えない
- **COMMENT-007**: スレッドのある `a.md` のタブを閉じて同じファイルを開き直したとき、`list_comments` を `includeResolved: true` で呼ぶと `threads` が空の配列になり、閉じる前の `threadId` に `reply_comment` を呼ぶと `THREAD_NOT_FOUND: {threadId} はありません。list_comments で今のスレッドを確かめてください。` のエラーになる。開き直した文書に `add_comment` で作ったスレッドの `threadId` は、閉じる前のどの `threadId` とも違う
- **COMMENT-008**: 1 つの文書にスレッドが 500 個（うち 1 つは解決済み）あるとき、その文書に `add_comment` を呼ぶと `INVALID_ARGUMENT: この文書のスレッドは 500 個までです。` のエラーになり、スレッドは増えない。コメントが 200 個のスレッドに `reply_comment` を呼ぶと `INVALID_ARGUMENT: このスレッドのコメントは 200 個までです。` のエラーになる
- **COMMENT-009**: `add_comment` を `text: "\r\n  直して\r\n"` で呼んだとき、そのコメントの `text` が `直して` になる。`text: "  \n "` と 5001 文字の `text` で `add_comment`・`reply_comment` を呼んだときは、どれも `INVALID_ARGUMENT: text は空でない 5000 文字までの文字列で指定してください。` のエラーになり、スレッドもコメントも増えない。人の操作で同じ文を送ったときも同じ文のエラーになる。5000 文字の `text` は受け付ける
- **COMMENT-010**: `reply_comment`・`resolve_comment` を `threadId` なし・`threadId: 1`・`threadId: ""` で呼んだとき、どれも `INVALID_ARGUMENT: threadId は list_comments が返した文字列で指定してください。` のエラーになる。`threadId: "thread-999"`（ないもの）で呼んだときは `THREAD_NOT_FOUND: thread-999 はありません。list_comments で今のスレッドを確かめてください。` のエラーになる
- **COMMENT-011**: `list_comments` を開いていない `/Users/u/c.md` の `path` で呼んだとき `NOT_OPEN`、`includeResolved: "yes"` で呼んだとき `INVALID_ARGUMENT: includeResolved は true か false で指定してください。` のエラーになる。文書を開いていないときに引数なしで呼ぶと `{"threads": []}` が返る
- **COMMENT-012**: `a.md`・`b.md` をこの順に開き、`b.md` にスレッド B1、`a.md` の 3 行目にスレッド A2、`a.md` の 1 行目にスレッド A1 を、さらに `a.md` の 2 行目にスレッド A3 を作ってから A3 の範囲を `replace_text` で消したとき、`list_comments` を引数なしで呼ぶと A1・A2・A3・B1 の順に返り、`path: "{b.md のパス}"` で呼ぶと B1 だけが返る
- **COMMENT-013**: 中身が `名前,数\nりんご,3\n` の `a.csv` に `add_comment` を `anchorText: "りんご"` で呼んだとき、`startLine: 2`・`endLine: 2` が返り、`list_comments` の `currentText` が `りんご` になる。文書は変わらない
- **COMMENT-014**: `/events` につないでいる間に、人の操作でスレッドを作り、返信し、解決し、再び開いたとき、`comment.added`・`comment.replied`・`comment.resolved`・`comment.reopened` がこの順に届き、`comment.resolved` の `data.thread.state` が `resolved`・`commentId` が `null`、`comment.reopened` の `data.thread.state` が `open`・`resolvedAt` が `null`・`commentId` が `null` になる。続けて人が解決し、解決済みのスレッドにもう一度解決をしても `comment.resolved` は 1 つだけ届く。解決済みのスレッドに人が返信したときは `comment.replied` だけが届き、`data.thread.state` が `open` になる
- **COMMENT-015**: `/events` の接続がない間に人の操作でスレッドを作ってから `/events` に `Last-Event-ID` なしでつないだとき、その `comment.added` は届かない。番号 n のイベントまで受けて切ったあと、人の操作でスレッドを作ってから `Last-Event-ID: n` でつなぎ直すと、その `comment.added` が届く
- **COMMENT-016**: 人の操作で空の範囲（始まりと終わりが同じ位置）にスレッドを作ろうとしたとき、`INVALID_ARGUMENT: コメントを付ける範囲を 1 文字以上選んでください。` のエラーになり、`list_comments` のスレッドは増えず、`/events` にイベントは届かない
- **COMMENT-017**: スレッドのある `x/a.md` を人間が保存したとき、`list_comments` のスレッドはそのまま残る。続けて `x/a.md` を削除し、`ファイルが見つかりません` の帯の「別の場所に保存」で `y/b.md` を決めると、そのスレッドが残り、`path` が `y/b.md` になり、`threadId`・`documentId` は変わらない
