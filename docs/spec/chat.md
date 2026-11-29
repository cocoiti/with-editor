# チャット

## 概要
人間はアプリの中から、エージェントに反応してほしいときに明示的にメッセージを送れる。送るのはメッセージの文だけで、文書や選択範囲は添付しない。本体は、送った時刻・そのとき開いている文書の一覧・人が選んでいる文書の ID を手がかりとしてメッセージに付ける。エージェントはそれを見て、どの文書を見るかを自分で決め、[mcp.md](mcp.md) の `list_documents`・`read_document`・編集のツールで読み書きする（エージェントが触れるのは開いている文書だけ。[ADR](../adr/2026-11-28-single-human-local-agents.md)）。

エージェントは、人のメッセージを MCP のツール `read_chat_messages` で読むか、MCP と同じ待ち受けの `GET /events` の SSE（イベントの流れ）で受け取る。返事は `post_chat_message` でチャットに書く。この領域は、メッセージの形・受け取り・履歴の寿命・チャットの MCP のツール・イベントの流れを扱う。

MCP の接続の規則（Host・Origin・トークンの検査）は [mcp.md](mcp.md) の「接続」、ポートとトークンの設定は [app.md](app.md) で扱う。

## 用語
| 用語 | 意味 |
|---|---|
| メッセージ | チャットの 1 件の発言。人のメッセージとエージェントのメッセージがある。形は下の「メッセージ」 |
| 人のメッセージ | 人間がアプリから送ったメッセージ |
| エージェントのメッセージ | エージェントが `post_chat_message` で書いたメッセージ |
| 文書の ID | 本体が開いた文書に振る `doc-{番号}`（例 `doc-1`）。番号はアプリを起動してから文書を開いた順の通し番号で 1 から。文書を閉じても、その番号はほかの文書に振り直さない |
| 人が選んでいる文書 | [app.md](app.md) の「最後に前面にあった文書のウィンドウ」の、選んでいるタブの文書 |
| 受け取り済み | 人のメッセージをエージェントが受け取ったこと。細部は下の「受け取り」 |
| イベントの流れ | `GET http://127.0.0.1:{ポート}/events` の SSE（`text/event-stream`）。本体からエージェントへの知らせを流す。細部は下の「イベントの流れ」 |
| イベント | イベントの流れの 1 件の知らせ。番号（イベントの番号）と種類を持つ |

## 振る舞い

### メッセージ
- 形: `{"messageId", "author", "text", "sentAt", "openDocuments", "focusedDocumentId", "receivedAt"}`
  - `messageId`: `msg-{番号}`（例 `msg-1`）。番号はアプリを起動してからの通し番号で 1 から。人とエージェントのメッセージで共通に振る
  - `author`: 人のメッセージは `{"kind": "human"}`、エージェントのメッセージは `{"kind": "agent", "name": "{エージェントの名前}"}`（[mcp.md](mcp.md) の「エージェントの名前」。書いたセッションの名前）
  - `text`: 下の「メッセージの文」の規則で整えた文
  - `sentAt`: 本体がメッセージを受け取った時刻。RFC 3339 で、ローカルの時差付き・秒まで（例 `2026-11-29T10:15:30+09:00`）
  - `openDocuments`: 人のメッセージを受け取った時点で開いている文書の一覧。各要素は `list_documents`（[mcp.md](mcp.md)）の `documents` の各要素から `version` を除き、`documentId`（文書の ID）を足したもの（`{"documentId", "path", "name", "lineCount", "kind", "unsaved"}`）で、並びも `list_documents` と同じ（開いた順）。開いている文書がなければ空の配列。エージェントのメッセージは `null`
  - `focusedDocumentId`: 人のメッセージを受け取った時点の、人が選んでいる文書の ID。開いている文書がなければ `null`。エージェントのメッセージは `null`
  - `receivedAt`: 人のメッセージが受け取り済みになった時刻（`sentAt` と同じ形）。まだなら `null`。エージェントのメッセージは `null`
- `openDocuments`・`focusedDocumentId` は送った時点の写しで、あとで文書を閉じたり選ぶタブを変えたりしても変わらない
- `openDocuments` に文書の版（`version`）を入れないのは、送った時点の写しの版を今の版と取り違えて編集のツールの `baseVersion` に渡さないため。版は `list_documents`・`read_document`・`get_outline`・`read_table` で読む（[mcp.md](mcp.md) の「版と重なりの確かめ」）

### メッセージの文
- 受け取った文の CRLF を LF にし、前後の空白（スペース・タブ・改行）を除いたものを `text` にする
- `text` の長さは 1〜10000 文字（Unicode のコードポイントで数える）
- 人がアプリから送るときも同じ規則で確かめる。除いたあとが空、または 10000 文字を超えるときは受け付けずにエラーを返し、履歴に入れない。エラーの文は `post_chat_message` と同じ（下の「MCP のツール」）

### 履歴
- 本体は、人とエージェントのメッセージを受け取った順に、アプリの中のメモリだけに持つ。ディスクには書かない
- 最新の 1000 件を保ち、超えたら古いものから捨てる
- アプリを終了したら消える。文書のウィンドウやタブを閉じても消えない（`openDocuments`・`focusedDocumentId` に入っている閉じた文書の ID もそのまま残す）

### 受け取り
- 人のメッセージは、次のどちらかが最初に起きたときに受け取り済みになり、その時刻を `receivedAt` に記録する
  - `read_chat_messages` がそのメッセージを結果に入れて返した
  - イベントの流れの接続の少なくとも 1 つに、そのメッセージの `chat.message` のイベントを書き終えた
- 受け取りは 1 回だけで、どのエージェントが受け取ったかは区別しない。受け取り済みになったあとに別のエージェントが読んでも `receivedAt` は変わらない
- エージェントのメッセージは受け取りの対象にしない
- 受け取り済みになったことは画面に知らせる

### MCP のツール
ツールの結果・`description`・`outputSchema`・エラーの形は [mcp.md](mcp.md) の「ツール」「エラー」と同じ。どちらのツールも文書を変えず、エージェントの編集として記録しない（[agent-edits.md](agent-edits.md) の一覧・強調・カーソルは変わらない）。

| ツール | 入力 | 成功の結果 |
|---|---|---|
| `read_chat_messages` | 任意で `includeReceived`（真偽、既定 `false`） | `{"messages": [メッセージ], "hasMore"}`。`messages` は古い順 |
| `post_chat_message` | `text`（文字列） | `{"messageId", "sentAt"}` |

`read_chat_messages`:
- `includeReceived` が `false`（または省略）: まだ受け取り済みでない人のメッセージを古い順に最大 100 件返し、返したものを受け取り済みにする。101 件以上あれば古い 100 件を返して `hasMore: true`、そうでなければ `hasMore: false`
- `includeReceived` が `true`: 受け取り済みかに関わらず、履歴の人とエージェントの両方のメッセージのうち最新の 100 件を古い順に返す。履歴が 101 件以上あれば `hasMore: true`。この呼び出しでも、返した中のまだ受け取り済みでない人のメッセージを受け取り済みにする
- 返すメッセージの `receivedAt` は、この呼び出しで受け取り済みにしたものも含めて、記録した時刻を入れる
- `description` は日本語 1〜2 文で、「人がアプリのチャットから送った、まだ受け取っていないメッセージを返す。同じものは `http://127.0.0.1:{ポート}/events` の SSE（同じトークン）でも届く」ことを書く。`{ポート}` は `tools/list` に答えたときに待ち受けているポート
- エラー: `includeReceived` が真偽でないとき `INVALID_ARGUMENT: includeReceived は true か false で指定してください。`

`post_chat_message`:
- `text` を「メッセージの文」の規則で整え、呼んだセッションのエージェントの名前でエージェントのメッセージとして履歴に入れ、画面に知らせる
- `description` は日本語 1〜2 文で、人のメッセージへの返事をアプリのチャットに書くこと、文書は変えないことを書く
- エージェントのメッセージはイベントの流れに出さない（エージェントが自分や別のエージェントの返事を受けて反応し続けないため）
- エラー: `text` がない・文字列でない・除いたあと空のとき `INVALID_ARGUMENT: text は空でない文字列で指定してください。`。10000 文字を超えるとき `INVALID_ARGUMENT: text は 10000 文字までにしてください（{n} 文字）。`（`{n}` は除いたあとの文字の数）。どちらも履歴に入れない

### イベントの流れ
- `GET http://127.0.0.1:{ポート}/events`。MCP と同じ待ち受け（127.0.0.1・同じポート・同じトークン）で出す。Host → Origin → Authorization の検査と、外れたときの応答は `/mcp` と同じ（[mcp.md](mcp.md) の「接続」）。検査を通った GET 以外のリクエストは HTTP 405、ヘッダ `Allow: GET`、本文 `Method Not Allowed`（`text/plain`）
- 応答: HTTP 200、`Content-Type: text/event-stream; charset=utf-8`、`Cache-Control: no-cache`。つないだ直後に `retry: 3000` の行と空の行を送る
- 1 つのイベントは `id: {イベントの番号}`・`event: {種類}`・`data: {JSON を 1 行}` の 3 行と空の行。`data` の JSON は改行を含まない 1 行にする
- イベントの番号は、アプリを起動してからの通し番号で 1 から。種類をまたいで共通に振る。送り直すときも元の番号を使う
- `data` の JSON は `{"eventId": {イベントの番号}, "type": "{種類}", ...}` の形にし、`data:` の行だけで番号・種類・中身が分かるようにする（`grep --line-buffered '^data: '` で絞れば 1 イベント 1 行になる）
- 本体は、最新の 1000 件のイベントを覚えている（つなぎ直したときの送り直しのため）

種類:

| 種類 | いつ | `data` |
|---|---|---|
| `chat.message` | 人のメッセージを受け取った | `{"eventId", "type": "chat.message", "message": メッセージ}`。`message` は「メッセージ」の形で、`receivedAt` はイベントを作った時点の値 |

ほかの領域が種類を足すときは、この表に行を足す。

つないだとき:
- `Last-Event-ID` のヘッダがない（または整数でない）とき: まだ受け取り済みでない人のメッセージの `chat.message` のイベントを古い順に送ってから、新しいイベントを送る
- `Last-Event-ID` が整数のとき: 本体が覚えているイベントのうち、それより大きい番号のものを番号の順に送ってから、新しいイベントを送る
- 送り直しと新しいイベントの間で、同じイベントを 2 回送らず、抜けも作らない

接続の保ち方:
- 15 秒ごとに `: ping` の行と空の行（SSE のコメント）を送る（`curl -N` の接続が切れたことを本体が知るため）
- 同時の接続は 16 本まで。17 本目は HTTP 503、本文 `Too Many Connections`（`text/plain`）
- 書き込みが詰まって、送れていないイベントが 1000 件を超えた接続は、本体から切る
- 次のときに、すべての接続を切る: トークンを作り直した（その後は新しいトークンでだけつなげる）・ポートを変えた・アプリを終了した（[app.md](app.md)）。MCP のセッションの 10 分の時間切れ（[mcp.md](mcp.md) の「セッション」）は当てない
- イベントの流れの接続は MCP のセッションではない。接続中のエージェント（[agent-edits.md](agent-edits.md)）には出さない。接続の数は画面に知らせる

使い方の例（エージェントが Claude Code の Monitor で受ける）:

```sh
curl -N -H "Authorization: Bearer {トークン}" http://127.0.0.1:{ポート}/events | grep --line-buffered "^data: "
```

人のメッセージが 1 行の `data: {...}` として届き、その 1 行の JSON の `type`・`message`（`message.text`・`message.focusedDocumentId` など）で何が起きたかが分かる。エージェントは `post_chat_message` で返事を書く。

## 受け入れ条件
- **CHAT-001**: `/Users/u/a.md`・`/Users/u/b.md` をこの順にタブで開いた文書のウィンドウで `b.md` を選んでいるときに、人が `この節を直して` を送ったとき、`read_chat_messages` がそのメッセージを 1 件返し、`text` が `この節を直して`、`author` が `{"kind": "human"}`、`openDocuments` が同じ時点の `list_documents` の `documents` の各要素から `version` を除き `documentId` を足したもの（`a.md`・`b.md` の順。どの要素にも `version` がない）、`focusedDocumentId` が `b.md` の `documentId`、`messageId` が送った入口の返したもの、`sentAt`・`receivedAt` が RFC 3339 の時差付きの時刻になる。続けて呼ぶと `messages` が空の配列・`hasMore: false` になる
- **CHAT-002**: 差し替えた時計が `2026-11-29T10:15:30+09:00` のときに人がメッセージを送り、時計を `2026-11-29T10:16:00+09:00` に進めてから `read_chat_messages` を呼んだとき、そのメッセージの `sentAt` が `2026-11-29T10:15:30+09:00`、`receivedAt` が `2026-11-29T10:16:00+09:00` になる。もう一度 `includeReceived: true` で呼んでも `receivedAt` は変わらない
- **CHAT-003**: 人がアプリから送る文が `\r\n  直して\r\n` のとき、履歴の `text` が `直して` になる。`  \n ` と 10001 文字の文は受け付けずにエラーになり、`read_chat_messages` を `includeReceived: true` で呼んでもそのメッセージは入っていない
- **CHAT-004**: 文書を開いていないときに人がメッセージを送ったとき、`openDocuments` が空の配列、`focusedDocumentId` が `null` になる
- **CHAT-005**: `a.md`・`b.md` を開いて人がメッセージを送ったあとに `b.md` のタブを閉じたとき、`read_chat_messages` を `includeReceived: true` で呼ぶとそのメッセージが残っていて、`openDocuments` に `b.md` の要素が送ったときのまま入っている
- **CHAT-006**: 人のメッセージが 101 件まだ受け取られていないとき、`read_chat_messages` が古い 100 件と `hasMore: true` を返し、次の呼び出しが残りの 1 件と `hasMore: false` を返す
- **CHAT-007**: `clientInfo.name` が `claude-code` のセッションが `post_chat_message` を `text: "直しました"` で呼んだとき、`msg-` で始まる `messageId` と `sentAt` が返り、`read_chat_messages` を `includeReceived: true` で呼ぶと、`text` が `直しました`・`author` が `{"kind": "agent", "name": "claude-code"}`・`openDocuments`・`focusedDocumentId`・`receivedAt` が `null` のそのメッセージが入る。`includeReceived` を付けない呼び出しには入らない。文書とエージェントの編集の一覧は変わらない
- **CHAT-008**: `post_chat_message` を `text: "  "` で呼んだとき `INVALID_ARGUMENT: text は空でない文字列で指定してください。`、10001 文字の `text` で呼んだとき `INVALID_ARGUMENT: text は 10000 文字までにしてください（10001 文字）。`、`read_chat_messages` を `includeReceived: "yes"` で呼んだとき `INVALID_ARGUMENT: includeReceived は true か false で指定してください。` の `isError: true` の結果になる
- **CHAT-009**: `/events` に正しいトークンで GET したとき、HTTP 200・`Content-Type: text/event-stream; charset=utf-8`・`Cache-Control: no-cache` で、最初に `retry: 3000` の行が届く。つないでいる間に人がメッセージを送ったとき、1 秒以内に `id:`・`event: chat.message`・`data:` の行が届き、`data` の JSON の `eventId` が `id:` の番号と同じ、`type` が `chat.message`、`message.messageId` が送った入口の返したものと同じになる。そのあとの `read_chat_messages` は `messages` が空の配列を返す
- **CHAT-010**: `curl -N -H "Authorization: Bearer {トークン}" http://127.0.0.1:{ポート}/events | grep --line-buffered "^data: "` と同じ要求（ヘッダは `Host`・`Authorization` と curl の既定の `User-Agent`・`Accept: */*` だけ）で `/events` につないでいる間に、`b.md` を選んでいる人が `見て` を送ったとき、`data: ` で始まる行が 1 秒以内に 1 行だけ届き、その 1 行の JSON だけで `type` が `chat.message`・`message.text` が `見て`・`message.focusedDocumentId` が `b.md` の `documentId` と分かる。続けて同じエージェントが `post_chat_message` で `直しました` を書いたとき、その返事は `read_chat_messages` の `includeReceived: true` の結果に入り、`/events` には `data:` の行が増えない
- **CHAT-011**: `/events` の接続がない間に人が 2 件送ってから `/events` に `Last-Event-ID` なしでつないだとき、その 2 件の `chat.message` が古い順に、送ったときに振られた番号で届く。番号 5 のイベントまで受けて切ったあと、`Last-Event-ID: 5` でつなぎ直すと、6 以降のイベントだけが番号の順に届く
- **CHAT-012**: `/events` につないだまま、差し替えた時計で 15 秒たつと `: ping` の行が届く。15 秒たつ前には届かない
- **CHAT-013**: `/events` に 16 本つないでいるとき、17 本目は HTTP 503・本文 `Too Many Connections` になる。1 本を切ったあとはつながる
- **CHAT-014**: `/events` につないでいる間にトークンを作り直したとき、その接続が切れ、古いトークンでつなぎ直すと HTTP 401 になり、新しいトークンならつながる。ポートを別の空いているポートに変えたときも、その接続が切れ、新しいポートでつながる
- **CHAT-015**: `/events` につないでいる間に MCP のセッションを初期化したとき、接続中のエージェント（[agent-edits.md](agent-edits.md)）に出るのはそのセッションだけで、`/events` の接続は出ない。MCP のリクエストのないまま 10 分（差し替えた時計）たっても `/events` の接続は切れない
- **CHAT-016**: `/events` の接続の相手が消え、本体がまだそれを知らずに接続を残している間に人がメッセージを送ったとき、そのイベントは消えた接続に書けない（書き込みが失敗する）ので、メッセージは受け取り済みにならず、その接続は外れる。本体がその接続を外したあとに `/events` に `Last-Event-ID` なしでつなぐと、そのメッセージの `chat.message` が届き、そのあとの `read_chat_messages` は `messages` が空の配列を返す
