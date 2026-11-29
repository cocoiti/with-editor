---
status: accepted
domain: mcp
summary: Claude Code の PreToolUse のフックは、標準入力を MCP と同じ待ち受けの POST /hooks/claude-code/pre-tool-use にそのまま送る POSIX sh と curl・sed のスクリプトにし、止めるかどうかと理由の文は本体が決めてフックの出力の形で返す。アプリが答えないときは止めない（MCP の list_documents を呼ぶ・開いている文書をファイルに書き出す・別のポート・判定をスクリプトに書く・トークンを引数に渡す・終了コード 2 は却下）
related: [docs/spec/mcp.md, crates/with-editor-core/src/mcp.rs, crates/with-editor-core/src/mcp/hook.rs, crates/with-editor-core/src/mcp/access.rs, scripts/claude-code/pre-tool-use.sh, README.md]
---

# Claude Code のフックは本体の問い合わせの口に標準入力をそのまま送り、判定は本体がする

## 背景
- Claude Code は MCP の with-editor のツールがあっても、`Edit`・`Write` でディスクのファイルを直接書き換えることが多い。人間の未保存の変更と競合し、外部の変更の扱いになる（[外部の変更はエージェントの編集](2026-11-29-external-change-as-agent-edit.md)）
- PreToolUse のフックは呼ばれるたびに別のプロセスとして起動し、短い時間で答える必要がある。開いている文書を知っているのは本体だけ
- 待ち受けは 127.0.0.1・同じポート・同じトークン・同じ検査（[内蔵の MCP サーバ](2026-11-28-mcp-builtin-streamable-http.md)・[接続の検査](2026-11-28-mcp-access-guard-and-session-tracking.md)）を変えない。jq・python が入っていない Mac がある

## 決定
- 本体は同じ待ち受けに `POST /hooks/claude-code/pre-tool-use` を持ち、`/mcp` と同じミドルウェアで検査する。本文はフックの入力の JSON そのまま。対象のパスの取り出し・`cwd` との結合・`path` の解決（シンボリックリンク・`..`）・未保存の判定・理由の文は本体が決め、Claude Code のフックの出力（`hookSpecificOutput.permissionDecision: "deny"`）の形で返す。セッションは作らない
- スクリプト `scripts/claude-code/pre-tool-use.sh` は POSIX sh と `curl`・`sed` だけで、設定ファイルからポートとトークンを読み、標準入力をそのまま送って HTTP 200 の本文だけを標準出力に書く。それ以外はすべて何も書かずに終了コード 0（止めない）
- トークンは `curl --config /dev/fd/3` にヒアドキュメントで渡し、コマンドの引数に置かない。`curl -q` で `~/.curlrc` を読まず、`--noproxy '*'` で loopback をプロキシに送らない

## 却下した案
- フックから MCP の `list_documents` を呼ぶ: 初期化から DELETE まで 4 往復が要り、そのたびにセッションが接続中のエージェントの欄に出て色を 1 つ使う（AGENT-015 の数え方がずれる）
- 開いている文書の一覧をアプリがファイルに書き出す: 終了・クラッシュで古いまま残り、止めなくてよいものを止める。開いているパスがディスクに残る
- 別のポート・UNIX ソケット: 設定と検査が 2 つになる
- 判定をスクリプトに書く: JSON とパスの解決を sh で書くことになり、mcp.md の `path` の解決と食い違う
- トークンを curl の引数（`-H`）に渡す: `ps` でほかのプロセスから見える
- 終了コード 2 で止める: 理由が標準エラーにしか載らず、アプリが答えないときに止めてしまう形になりやすい

## 影響
- `MCP-060`〜`MCP-064`、`MCP-032`（404 になるパスの一覧が変わる）
- `crates/with-editor-core/src/mcp/hook.rs`・`crates/with-editor-core/src/mcp.rs`・`scripts/claude-code/pre-tool-use.sh`・README の「Claude Code のフック」
- 止めきれない書き込み（フックを入れていない人・ほかのツール）は、今までどおり外部の変更として見える
- 設定ファイルの場所が変わったら、スクリプトの既定の場所と README も直す
