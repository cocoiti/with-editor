# Claude Code hook

Even when the with-editor MCP tools are available, Claude Code sometimes rewrites files on disk directly with `Edit` or `Write`. If it rewrites a document that is open in the app this way, the change doesn’t merge with your edits, and the file on disk no longer matches the content in the app.

If you add the hook script bundled with the app to Claude Code’s PreToolUse hooks, it stops `Edit`, `Write`, `MultiEdit`, and `NotebookEdit` on open documents and returns a reason telling Claude Code to use the MCP tools (`read_document`, `replace_text`, and so on) instead. The reason is in Japanese, and it stays in Japanese even when the app runs in English.

- Use it together with the Claude Code registration in [Connecting with MCP](mcp.md#claude-code). If you add only the hook, Claude Code has no tools to use after it is stopped
- Write the settings in your project’s `.claude/settings.json` or in `~/.claude/settings.json` (all projects)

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

- If you put the app somewhere other than `/Applications`, set `command` to the path of `Contents/Resources/scripts/claude-code/pre-tool-use.sh` in that app
- The script reads the port and token from the settings file each time it is called, so you don’t need to update the hook settings when you change the port or token
- When the app isn’t running or can’t be reached, nothing is stopped (the hook lets the tool through)

---

[Manual contents](README.md)
