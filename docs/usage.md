# with-editor の使い方

with-editor は、あなたが macOS のアプリで開いて編集している文書を、AI エージェント（Claude Code など）が MCP のツールで同時に読み書きできるエディタです。エージェントの編集は誰が書いたか分かる形で画面に出て、1 件ずつ取り消せます。

この文書は使う人向けです。開発の手順は [README](../README.md)、細かい振る舞いは [SPEC](spec/README.md) にあります。

## できること

- Markdown・テキストのファイルを開いて編集する（タブ・検索と置換・印刷・Markdown のプレビュー〔Mermaid の図を含む〕・フォルダのファイルの一覧）
- CSV・TSV のファイルを表のセルで編集する
- エージェントが MCP のツールで、開いている文書を読み、テキストの置き換え・挿入・節の置き換えをし、表のセルや行・列を書き換える。あなたが打っている間もぶつからずに混ざる
- エージェントの編集を一覧で見て、1 件ずつ確認・取り消す。接続中のエージェントとそのカーソルが見える
- アプリのチャットからエージェントにメッセージを送り、本文の範囲に付けたコメントでやり取りする
- Claude Code が `Edit`・`Write` で開いている文書のファイルを直接書き換えようとしたら止め、MCP のツールを使わせる（下の「Claude Code のフック」）

保存するのはあなただけです。エージェントは保存できず、未保存かどうかを知らされます。

### 対応するファイル

| ファイル | 扱い |
|---|---|
| `.md`・`.markdown` | Markdown のハイライトとプレビュー付きのテキスト |
| `.csv`・`.tsv` | 表の文書（セルで表示・編集。MCP の `kind` は `table`） |
| そのほかのテキスト（`.txt`・`.json`・拡張子のないファイルなど） | プレーンなテキスト。拡張子に関係なく開ける |
| バイナリのファイル | 開けない（開けないと知らせる） |

文字コードは開くときに推測し（UTF-8・Shift_JIS など）、保存は開いたときの文字コード・改行コードのまま書きます。違ったときは「ファイル」の「文字コードを指定して開き直す」で直せます。

対象は macOS だけです。

## 入れ方

### Homebrew cask

（準備中。cask を公開したらここに手順を書きます）

### GitHub Releases

（準備中。リリースのページから `with-editor.app` を入れる手順をここに書きます）

どちらの場合も、アプリは `/Applications/with-editor.app` に置いてください。下の「Claude Code のフック」の設定例はこの場所を前提にしています。

## MCP の接続

アプリは起動している間、内蔵の MCP サーバで `http://127.0.0.1:{ポート}/mcp`（Streamable HTTP）の接続を待ち受けます。ポートの既定は `39217` です。同じマシンからしかつなげず、トークンが要ります。

### 接続情報のウィンドウ

メニューの「with-editor」の「MCP の接続情報」で開きます（開始ウィンドウにも同じ情報が出ます）。次のものがあり、それぞれ「コピー」のボタンで写せます。

- URL（`http://127.0.0.1:{ポート}/mcp`）とトークン
- Claude Code に登録するコマンド
- イベントの流れを受けるコマンド（下の「チャットとイベントの流れ」）
- MCP サーバの状態（「待ち受け中（127.0.0.1:{ポート}）」など）

ポートとトークンは「with-editor」の「設定…」（Cmd+,）で変えられます。トークンを作り直すと、それまでの接続は切れ、登録し直しが要ります。

### Claude Code

接続情報のウィンドウの「Claude Code に登録するコマンド」を写して、ターミナルで流します。

```sh
claude mcp add --transport http with-editor http://127.0.0.1:{ポート}/mcp --header "Authorization: Bearer {トークン}"
```

Claude Code から `list_documents` を呼ぶと、アプリで開いている文書の一覧が返ります。エージェントが触れるのは、アプリで開いている文書だけです。

### ほかの MCP クライアント

Streamable HTTP に対応したクライアントなら使えます（stdio には対応していません）。

- URL: `http://127.0.0.1:{ポート}/mcp`
- ヘッダ: `Authorization: Bearer {トークン}`
- ブラウザのページからはつなげません（`Origin` が `http://127.0.0.1:{ポート}`・`http://localhost:{ポート}` 以外のリクエストは断ります）

## チャットとイベントの流れ

メニューの「表示」の「チャット」（Ctrl+Cmd+I）でチャットのウィンドウを開き、エージェントにメッセージを送れます。エージェントはメッセージを MCP のツール `read_chat_messages` で読むか、イベントの流れ（`/events` の SSE）で受け取り、`post_chat_message` で返事を書きます。本文の範囲に付けたコメント（右の欄の「コメント」）の作成・返信・解決もイベントの流れで届きます。

イベントの流れを受けるコマンド（接続情報のウィンドウからも写せます）:

```sh
curl -N -H "Authorization: Bearer {トークン}" http://127.0.0.1:{ポート}/events | grep --line-buffered "^data: "
```

1 つのイベントが `data: {...}` の 1 行で届きます。JSON の `type`（`chat.message`・`comment.added` など）で何が起きたかが分かります。Claude Code では、このコマンドを Monitor で動かしておくと、送ったメッセージにエージェントが気づけます。

## Claude Code のフック

Claude Code は MCP の with-editor のツールがあっても、`Edit`・`Write` でディスクのファイルを直接書き換えることがあります。アプリで開いている文書をそうして書き換えると、あなたの編集と混ざらず、ディスクのファイルはアプリの内容と食い違います。

アプリに同梱しているフックのスクリプトを Claude Code の PreToolUse のフックに入れると、開いている文書への `Edit`・`Write`・`MultiEdit`・`NotebookEdit` を止め、MCP のツール（`read_document`・`replace_text` など）を使うよう理由を返します。

- 上の「Claude Code」の MCP の登録と合わせて使ってください。フックだけ入れても、Claude Code は止められたあとに使うツールを持ちません
- 設定はプロジェクトの `.claude/settings.json` か `~/.claude/settings.json`（すべてのプロジェクト）に書きます

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Edit|Write|MultiEdit|NotebookEdit",
        "hooks": [
          {
            "type": "command",
            "command": "/Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh",
            "timeout": 5
          }
        ]
      }
    ]
  }
}
```

- アプリを `/Applications` 以外に置いたときは、`command` をそのアプリの `Contents/Resources/scripts/claude-code/pre-tool-use.sh` のパスにします
- スクリプトは呼ばれるたびに設定ファイルからポートとトークンを読むので、ポートやトークンを変えても設定し直さなくてかまいません
- アプリが起動していない・つながらないときは止めません（何もせずに通します）

## 設定ファイル・データのフォルダ・ログ

### データのフォルダ

アプリのデータは `~/Library/Application Support/local.with-editor.desktop/` にあります。

| ファイル | 中身 |
|---|---|
| `settings.json` | ポート・トークン・エディタのフォント・文字の大きさ・行の折り返し。トークンを平文で持つので、ほかの人に渡さないでください |
| `session.json` | 終了したときのウィンドウとタブ（次の起動で開き直すため）。文書の中身は持たない |
| `recent.json` | 「最近使った項目を開く」の一覧 |
| `recovery/` | 未保存の変更の控え。正しく終わらなかったあとの起動で復元を尋ねるのに使う |

前の版（アプリの ID が `local.with-editor.app`）を使っていたときは、初めての起動で `~/Library/Application Support/local.with-editor.app/` の中身をこのフォルダに写して引き継ぎます。元のフォルダは消さず、書き換えません。

### ログ

アプリの記録は標準エラー出力に出ます。Finder や Dock から起動したときは残らないので、確かめたいときはターミナルから起動します。

```sh
/Applications/with-editor.app/Contents/MacOS/with-editor
```

## アンインストール

1. アプリを終了する
2. `/Applications/with-editor.app` をゴミ箱に入れる
3. 設定とデータも消すときは、`~/Library/Application Support/local.with-editor.desktop/`（前の版を使っていたときは `~/Library/Application Support/local.with-editor.app/` も）を消す
4. Claude Code の登録とフックを外す: `claude mcp remove with-editor` を流し、`.claude/settings.json` に書いたフックの設定を消す

## トラブルの対処

### 「MCP サーバを起動できません: ポート {ポート} はほかのプログラムが使っています」

ほかのプログラムがそのポートを使っています。アプリは起動し、文書の編集はできますが、エージェントはつなげません。

- `lsof -nP -iTCP:{ポート} -sTCP:LISTEN` で使っているプログラムを確かめ、止める
- または「設定…」でポートを 1024〜65535 の空いている番号に変える。変えたら、Claude Code の登録をし直す（`claude mcp remove with-editor` のあと、接続情報のウィンドウの新しいコマンドを流す）

### 401（`Unauthorized`）になる

トークンがない、または違います。トークンを作り直した後に古いトークンのまま使っているとき、よく起きます。接続情報のウィンドウのトークンで登録し直してください（`claude mcp remove with-editor` のあと、新しいコマンドを流す）。

### 403（`Forbidden: Host`・`Forbidden: Origin`）になる

- `Forbidden: Host`: URL のホストが `127.0.0.1` か `localhost` でない（`0.0.0.0` やマシン名など）。`http://127.0.0.1:{ポート}/mcp` を使ってください
- `Forbidden: Origin`: ブラウザやブラウザを使うクライアントからつないでいます。ブラウザのページからの接続は、ほかのサイトからの書き換えを防ぐため断ります。`Origin` を付けないクライアントを使ってください

### 「以前のデータを引き継げません: {理由}」が出る

前の版のデータのフォルダ（`local.with-editor.app`）を新しいフォルダ（`local.with-editor.desktop`）に写せませんでした。その起動の間は前のフォルダのデータ（トークン・ポートなど）でふだんどおり動き、編集と保存もできます。

- 理由（書き込めない・読めないなど）を見て、`~/Library/Application Support/` に書き込めるか、前のフォルダのファイルを読めるかを確かめ、アプリを起動し直す
- 詳しい理由はログ（上の「ログ」）に出ます

### フックが止めない

- アプリが起動しているか、接続情報のウィンドウの状態が「待ち受け中」かを確かめる（起動していない・つながらないときは止めません）
- `.claude/settings.json` の `command` のパスにファイルがあり、実行できるかを確かめる（`ls -l /Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh`）
- 止めるのは、アプリで開いている文書のファイルだけです。開いていないファイルや、名称未設定の文書は止めません
- 手で試す: 開いている文書のパスで次を流し、`"permissionDecision": "deny"` が出るかを見る

```sh
echo '{"tool_name": "Edit", "tool_input": {"file_path": "/path/to/a.md"}}' \
  | /Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh
```

- 何も出ないときは、設定ファイル（`~/Library/Application Support/local.with-editor.desktop/settings.json`）の `port` と `token` が接続情報のウィンドウの値と同じかを確かめる
