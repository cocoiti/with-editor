# エージェントの編集の見え方

SPEC: [docs/spec/agent-edits.md](../spec/agent-edits.md)。アプリの文書のウィンドウと、実際の Claude Code からのツールの呼び出しで確かめる。強調・カーソル・一覧の細部は `e2e/agent-edits.spec.ts`・`src/agent-edits/*.test.ts` でも確かめる。ここでは、WKWebView での見え方と、実際の MCP の接続での下端の名前を確かめる。

## 準備（共通）

- 確かめる文書を用意する（例 `/tmp/with-editor-agent.md`。中身は `一\n二\n三\n`）
- `npm run tauri dev` で起動し、メニューの「開く…」（Cmd+O）で `/tmp/with-editor-agent.md` を開く（デバッグのビルドでは `WITH_EDITOR_OPEN=/tmp/with-editor-agent.md npm run tauri dev` でも開ける）
- 開始ウィンドウに出ているコマンドで Claude Code に with-editor を登録する
- ターミナルを 2 つ用意し、どちらでも Claude Code を起動できるようにしておく

## AGENT-014: 接続していないときの下端

操作
1. Claude Code を起動していない状態で、文書のウィンドウの下端を見る

期待する結果
- 下端の欄に `エージェントの接続なし` が出る

## AGENT-001: エージェントの編集の強調・カーソル・下端の名前

操作
1. 1 つ目のターミナルで Claude Code を起動し、with-editor の `list_documents` を呼ばせる
2. Claude Code から `insert_text` で `path: "/tmp/with-editor-agent.md"`・`at: "end"`・`text: "追加の文"` を呼ばせる

期待する結果
- 手順 1 のあと、下端の欄に青い `●` と `claude-code` が出る
- 手順 2 のあと、ウィンドウの末尾の `追加の文` が薄い青の背景で強調される
- `追加の文` の直後に幅 2px の青い縦の線が出て、その上に青い背景に白い文字の `claude-code` の札が出る（AGENT-017）
- 強調の上にポインタを置くと、`claude-code · {今の時刻 HH:MM} · insert_text` と「確認済みにする」「取り消す」が出る（AGENT-002・AGENT-018）。「取り消す」は押せない

## AGENT-003・MCP-016: 2 つのエージェントの色と名前

操作
1. AGENT-001 のあと、2 つ目のターミナルでも Claude Code を起動し、`list_documents` を呼ばせる
2. 2 つ目の Claude Code から `insert_text` で `before: "二"`・`text: "別の文"` を呼ばせる

期待する結果
- 手順 1 のあと、下端の欄に `● claude-code`（青）・`● claude-code #2`（赤）がこの順に並ぶ
- 手順 2 のあと、`別の文` が薄い赤の背景で強調され、その直後に赤いカーソルと `claude-code #2` の札が出る。1 つ目の `追加の文` の青い強調とカーソルはそのまま残る

## AGENT-020: 編集の一覧を出す・隠す

操作
1. メニューの「表示」の「エージェントの編集」を選ぶ
2. もう一度 Cmd+Shift+E を押す

期待する結果
- 手順 1 で、ウィンドウの右に幅 320px の欄が出て、新しい順に `別の文`・`追加の文` の行が並ぶ（名前・時刻・ツール名・状態 `未確認`）
- 手順 2 で、右の欄が隠れ、エディタが右端まで広がる

## AGENT-012: セッションが終わったとき

操作
1. 2 つ目の Claude Code を終える（`/exit`）。下端から名前が消えないときは、設定の待ち時間（MCP のセッションの終わり。docs/spec/mcp.md）まで待つ

期待する結果
- 下端の欄から `claude-code #2` が消え、赤いカーソルと札が消える
- `別の文` の赤い強調と、一覧の行は残る
