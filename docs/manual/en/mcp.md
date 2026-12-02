# Connecting with MCP

While the app is running, its built-in MCP server listens for connections at `http://127.0.0.1:{port}/mcp` (Streamable HTTP). The default port is `39217`. Connections are accepted only from the same Mac, and a token is required.

## MCP Connection Info window

Open it with with-editor > MCP Connection Info (the start window shows the same information). It contains the following, and you can copy each with its Copy button.

- The URL (`http://127.0.0.1:{port}/mcp`) and the Token
- Command to Register with Claude Code
- Event Stream (SSE): the command that receives the event stream ([Chat and the event stream](chat.md))
- The MCP server status (such as “Listening (127.0.0.1:{port})”)

You can change the port and token in with-editor > Settings… (Cmd+,). When you regenerate the token, existing connections are closed and you need to register again.

## Claude Code

Copy Command to Register with Claude Code from the MCP Connection Info window and run it in Terminal.

```sh
claude mcp add --transport http with-editor http://127.0.0.1:{port}/mcp --header "Authorization: Bearer {token}"
```

When Claude Code calls `list_documents`, it gets the list of documents open in the app. Agents can only touch documents that are open in the app.

The MCP tool descriptions, results, and error messages (such as the `message` of an error) are in Japanese, and they stay in Japanese even when the app runs in English. For example, `list_documents` returns `名称未設定` as the `name` of an untitled document, even though its window title is Untitled.

## The with-editor skill for Claude Code

The app comes with a Claude Code skill, `with-editor`, that tells the agent how to work with you in the app. Install it with the `wedt` command ([Installation](install.md)):

```sh
wedt skill install            # for every project: ~/.claude/skills/with-editor/
wedt skill install --project  # for this repository only: .claude/skills/with-editor/ at the top of the git repository
```

If a different `SKILL.md` is already there, `wedt` asks before overwriting it (outside a terminal it stops instead; add `--force` to overwrite). Running it again after an app update brings the skill up to date. Remove it with `wedt skill uninstall` (add `--project` for the repository one). Messages from `wedt` are in English only.

The skill tells the agent which place to use:

- A short exchange: the chat ([Chat and the event stream](chat.md)). No file or document is created
- Drafting together: a new Untitled document that the agent creates. No file is created; you decide whether and where to save it
- Changing a file together: the agent opens the file with `wedt {file}` and edits it through the MCP tools, not by writing the file directly

The skill is written in English. It doesn’t register the MCP server; register it as above.

## Other MCP clients

Any client that supports Streamable HTTP can be used (stdio isn’t supported).

- URL: `http://127.0.0.1:{port}/mcp`
- Header: `Authorization: Bearer {token}`
- Web pages in a browser can’t connect (requests whose `Origin` is anything other than `http://127.0.0.1:{port}` or `http://localhost:{port}` are refused)

---

[Manual contents](README.md)
