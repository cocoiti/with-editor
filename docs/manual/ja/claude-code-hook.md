# Claude Code のフック

> これは英語の版 [claude-code-hook.md](../en/claude-code-hook.md) の翻訳です。英語の版が正で、食い違うときは英語の版に合わせます。

Claude Code は MCP の with-editor のツールがあっても、`Edit`・`Write` でディスクのファイルを直接書き換えることがあります。アプリで開いている文書をそうして書き換えると、あなたの編集と混ざらず、ディスクのファイルはアプリの内容と食い違います。

アプリに同梱しているフックのスクリプトを Claude Code の PreToolUse のフックに設定すると、開いている文書への `Edit`・`Write`・`MultiEdit`・`NotebookEdit` を止め、MCP のツール（`read_document`・`replace_text` など）を使うよう理由を返します。

- [MCP の接続](mcp.md#claude-code)の Claude Code の登録と合わせて使ってください。フックだけ設定しても、Claude Code は止められたあとに使うツールを持ちません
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

---

[マニュアルの目次](README.md)
