# Troubleshooting

## “Can’t start the MCP server: Port {port} is being used by another program”

Another program is using that port. The app starts and you can edit documents, but agents can’t connect.

- Find the program using the port with `lsof -nP -iTCP:{port} -sTCP:LISTEN`, and stop it
- Or change the port to a free number from 1024 to 65535 in with-editor > Settings… (Cmd+,). After changing it, register Claude Code again (run `claude mcp remove with-editor`, then run the new command from the MCP Connection Info window)

## You get 401 (`Unauthorized`)

The token is missing or wrong. This often happens when you keep using the old token after regenerating it. Register again with the token in the MCP Connection Info window (run `claude mcp remove with-editor`, then run the new command).

## You get 403 (`Forbidden: Host` or `Forbidden: Origin`)

- `Forbidden: Host`: the host in the URL isn’t `127.0.0.1` or `localhost` (for example `0.0.0.0` or the Mac’s name). Use `http://127.0.0.1:{port}/mcp`
- `Forbidden: Origin`: you are connecting from a browser or a client that uses a browser. Connections from web pages are refused to prevent other sites from rewriting your documents. Use a client that doesn’t send `Origin`

## “Can’t carry over data from the previous version: {reason}” appears

The data folder of the earlier version (`local.with-editor.app`) couldn’t be copied to the new folder (`local.with-editor.desktop`). Until you quit, the app works as usual with the data in the earlier folder (token, port, and so on), and you can edit and save.

- Check the reason (can’t write, can’t read, and so on), make sure you can write to `~/Library/Application Support/` and read the files in the earlier folder, and then launch the app again
- The detailed reason appears in the log (“Logs” in [Settings and data](settings-and-data.md#logs))

## The hook doesn’t stop anything

- Check that the app is running and that the status in the MCP Connection Info window is “Listening” (nothing is stopped when the app isn’t running or can’t be reached)
- Check that the file at the `command` path in `.claude/settings.json` exists and can be run (`ls -l /Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh`)
- Only files of documents open in the app are stopped. Files that aren’t open and Untitled documents aren’t stopped
- Try it by hand: run the following with the path of an open document, and see whether `"permissionDecision": "deny"` appears

```sh
echo '{"tool_name": "Edit", "tool_input": {"file_path": "/path/to/a.md"}}' \
  | /Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh
```

- If nothing appears, check that `port` and `token` in the settings file (`~/Library/Application Support/local.with-editor.desktop/settings.json`) match the values in the MCP Connection Info window

---

[Manual contents](README.md)
