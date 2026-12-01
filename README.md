# with-editor

English | [日本語](README.ja.md)

An editor where you and an AI agent edit the same document at the same time. You open Markdown, text, and CSV/TSV files in the macOS desktop app, and agents such as Claude Code read and write them through MCP tools. Agent edits show who wrote them, and you can revert them one at a time.

Manual: [English](docs/manual/en/README.md) | [日本語](docs/manual/ja/README.md). Change history: [CHANGELOG](CHANGELOG.md). Developing the app: [docs/development.md](docs/development.md) (in Japanese).

This README is written in English; [README.ja.md](README.ja.md) is its Japanese translation and follows this one.

## What you can do

- Edit Markdown and text files with tabs, Find and Replace, Print, Markdown preview (including Mermaid diagrams), and a folder sidebar. Edit CSV and TSV files as table cells
- Let agents read your open documents and edit them through MCP tools, even while you are typing. Their edits merge with yours without conflicts
- See each agent’s edits highlighted in its own color, and mark them as reviewed or revert them one at a time
- Talk to agents in a chat panel on the document window, and discuss ranges of text through comments
- Keep Claude Code from overwriting the files of open documents behind your back ([hook](docs/manual/en/claude-code-hook.md))

Only you can save. Agents can’t save; they are told whether a document has unsaved changes. The app runs on Macs with Apple silicon (macOS only).

## Install

```sh
brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor
brew install --cask with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

with-editor isn’t signed or notarized by Apple, so macOS blocks the downloaded app until you remove the quarantine attribute with the `xattr` line above. You can also install from a DMG on the [releases page](https://github.com/cocoiti/with-editor/releases). Details, updating, and uninstalling are in [Install](docs/manual/en/install.md). The cask also puts the `wedt` command on your PATH, so `wedt a.md` or `wedt .` opens a file or folder from Terminal.

## First steps

1. Open `with-editor.app`. The start window shows the MCP connection info
2. Choose Open File, Open Folder, or New (an Untitled document), or run `wedt file.md`
3. Type. Everything you write is a normal edit; saving works as in any Mac editor (Cmd+S)
4. To bring in an agent, continue with the next section

## Use it with an agent

### Connect with MCP

The app has a built-in MCP server (Streamable HTTP, `http://127.0.0.1:39217/mcp` by default, same Mac only, token required). The start window and with-editor > MCP Connection Info show the URL and token, each with a Copy button. For Claude Code, copy Command to Register with Claude Code and run it in Terminal:

```sh
claude mcp add --transport http with-editor http://127.0.0.1:{port}/mcp --header "Authorization: Bearer {token}"
```

Other clients that support Streamable HTTP use the same URL and an `Authorization: Bearer {token}` header. More in [Connecting with MCP](docs/manual/en/mcp.md).

### Talk without saving

Choose File > New (Cmd+N) to open an Untitled document. Agents can read and edit it like any other open document (`list_documents` shows it with the name `名称未設定`, and the file isn’t created until you save), so you can brainstorm or draft with an agent and decide later whether to keep it.

### Ask in chat

Choose View > Chat (Ctrl+Cmd+I) to show the chat panel at the right edge of the window and type a request. Agents read it through `read_chat_messages` or the event stream, and reply with `post_chat_message`. To point an agent at what you are looking at without typing, select text and choose Edit > Notify Agents (Cmd+Shift+Enter). See [Chat and the event stream](docs/manual/en/chat.md).

### Discuss in comments

Select text and choose Add Comment (Cmd+Shift+K) to start a thread on that range. Agents see open threads, can reply, and can resolve them. The Comments panel is in the right sidebar.

### Agent colors and revert

Each agent name gets one fixed color (from a set of eight) for as long as the app runs, so you can tell agents apart; reconnecting keeps the color. Agent edits are highlighted in that color and listed in the right sidebar, where you can mark them as reviewed or Revert them one at a time (Edit > Revert Agent Edit).

## FAQ

**macOS says the app is damaged or can’t be opened.** Run `xattr -dr com.apple.quarantine /Applications/with-editor.app` and open it again.

**Does it run on Intel Macs, Windows, or Linux?** No. Apple silicon Macs only.

**The agent can’t connect (401, 403, or a port error).** See [Troubleshooting](docs/manual/en/troubleshooting.md). After regenerating the token you have to register again.

**Can the agent save my files?** No. Only you can save.

**Why are tool results in Japanese?** MCP tool descriptions, results, and error messages are in Japanese regardless of the app’s language.

**Where are my settings and data?** `~/Library/Application Support/local.with-editor.desktop/` ([Settings and data](docs/manual/en/settings-and-data.md)).

## For agents

You are an AI agent using the with-editor MCP server. A human has these documents open and may be typing in them right now.

- Reuse one MCP session. Call `initialize` once and keep the `Mcp-Session-Id`; don’t initialize on every call. The app shows connected agents, their cursors, and their colors per session. A session ends after 10 minutes without requests
- When you are done, end the session with an HTTP `DELETE /mcp` carrying your `Mcp-Session-Id`
- Pick a `clientInfo.name` that tells your role apart, such as `claude-code` or `reviewer`. It is the name shown on your edits and chat messages and it decides your color. Sessions with the same name share one color and are told apart as `name #2`, `name #3`
- Only documents open in the app can be touched. Start with `list_documents`, and address documents by `documentId`
- Read with `read_document` (or `get_outline`, `read_table`); each result has a `version`. Edit with `replace_text`, `insert_text`, `replace_section`, or the table tools, passing `baseVersion` set to the version you read. If the result is `CONFLICT`, someone changed that range after you read it, so read again and redo the edit. Nothing was written
- Your edits go straight into the document and appear on the human’s screen, highlighted in your color and revertable one by one. Don’t rewrite the file of an open document with `Edit` or `Write`; the hook refuses it
- To wait for the human’s new messages, keep `GET /events` (SSE) open: `curl -N -H "Authorization: Bearer {token}" http://127.0.0.1:{port}/events | grep --line-buffered "^data: "`. In Claude Code, run this with Monitor. Each `data:` line is JSON; `type` is `chat.message` or a comment event. A `chat.message` with empty `message.text` means “look at `message.focusedDocumentId` and `message.selection`”
- Reply with `post_chat_message`. `read_chat_messages` returns messages you haven’t received yet
- You can’t save; `unsaved` in `list_documents` and `read_document` tells you whether the human has unsaved changes

### A minimal flow in Claude Code

1. Register once: `claude mcp add --transport http with-editor ...` (see above)
2. Start Monitor with the `curl -N ... /events` command, and wait for a `chat.message`
3. Call `list_documents`, then `read_document` with the `documentId` from the message (`message.focusedDocumentId`) and note its `version`
4. Call `insert_text` with that `documentId`, `at: "end"`, your `text`, and `baseVersion` set to the version. On `CONFLICT`, go back to step 3
5. Call `post_chat_message` with a short note saying what you changed

Exact behavior is in [`docs/spec/mcp.md`](docs/spec/mcp.md) and [`docs/spec/chat.md`](docs/spec/chat.md) (Japanese).

## License

[MIT](LICENSE)
