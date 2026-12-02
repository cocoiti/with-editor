# with-editor

English | [日本語](README.ja.md)

An editor where you and an AI agent edit the same document at the same time. You open Markdown, text, and CSV/TSV files in the macOS desktop app, and agents such as Claude Code read and write them through MCP tools. Agent edits show who wrote them, and you can revert them one at a time.

Manual: [English](docs/manual/en/README.md) | [日本語](docs/manual/ja/README.md). Change history: [CHANGELOG](CHANGELOG.md). Developing the app: [docs/development.md](docs/development.md) (in Japanese). If you are an AI agent, read [docs/agents.md](docs/agents.md).

This README is written in English; [README.ja.md](README.ja.md) is its Japanese translation and follows this one.

## What you can do

- Edit Markdown and text files with tabs, Find and Replace, Print, Markdown preview (including Mermaid diagrams), and a folder sidebar. Edit CSV and TSV files as table cells
- Let agents read your open documents and edit them through MCP tools, even while you are typing. Their edits merge with yours without conflicts
- See each agent’s edits highlighted in its own color, and mark them as reviewed or revert them one at a time
- Talk to agents in a chat panel on the document window, and discuss ranges of text through comments
- Keep Claude Code from overwriting the files of open documents behind your back ([hook](docs/manual/en/claude-code-hook.md))

Only you can save. Agents can’t save; they are told whether a document has unsaved changes. The app runs on Macs with Apple silicon (macOS only), on macOS 11 (Big Sur) or later; we have tested it on macOS 15 and 26.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/agent-edits-dark.png">
  <img alt="The with-editor window: a Markdown document with edits by the agent claude-code highlighted, and the Agent Edits list in the right sidebar with Revert buttons" src="docs/images/agent-edits-light.png">
</picture>

## Install

```sh
brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor
brew trust --cask cocoiti/with-editor/with-editor
brew install --cask with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

Recent Homebrew refuses to load a cask from a tap it doesn’t trust, so `brew trust` comes first (skip that line if your Homebrew has no `brew trust`). with-editor isn’t signed or notarized by Apple, so macOS blocks the downloaded app until you remove the quarantine attribute with the `xattr` line above. You can also install from a DMG on the [releases page](https://github.com/cocoiti/with-editor/releases). Details, updating, and uninstalling are in [Install](docs/manual/en/install.md). The cask also puts the `wedt` command on your PATH, so `wedt a.md` or `wedt .` opens a file or folder from Terminal.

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

### Give Claude Code the with-editor skill

The app comes with a Claude Code skill that tells the agent when to use the chat, when to draft in a new Untitled document, and how to change a file together (open it with `wedt {file}`, then edit through the MCP tools instead of writing the file). Install it with `wedt skill install` (every project, `~/.claude/skills/with-editor/`) or `wedt skill install --project` (the current git repository’s `.claude/skills/with-editor/`), and remove it with `wedt skill uninstall`. See [Connecting with MCP](docs/manual/en/mcp.md#the-with-editor-skill-for-claude-code).

### Talk without saving

Choose File > New (Cmd+N) to open an Untitled document. Agents can read and edit it like any other open document (`list_documents` shows it with the name `名称未設定`, and the file isn’t created until you save), so you can brainstorm or draft with an agent and decide later whether to keep it.

### Ask in chat

Choose View > Chat (Ctrl+Cmd+I) to show the chat panel at the right edge of the window and type a request. Agents read it through `read_chat_messages` or the event stream, and reply with `post_chat_message`. To point an agent at what you are looking at without typing, select text and choose Edit > Notify Agents (Cmd+Shift+Enter). See [Chat and the event stream](docs/manual/en/chat.md).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/chat-dark.png">
  <img alt="The chat panel at the right edge of the window: a request from you and a reply from claude-code, next to the document the agent edited" src="docs/images/chat-light.png">
</picture>

### Discuss in comments

Select text and choose Add Comment (Cmd+Shift+K) to start a thread on that range. Agents see open threads, can reply, and can resolve them. The Comments panel is in the right sidebar.

### Agent colors and revert

Each agent name gets one fixed color (from a set of eight) for as long as the app runs, so you can tell agents apart; reconnecting keeps the color. Agent edits are highlighted in that color and listed in the right sidebar, where you can mark them as reviewed or Revert them one at a time (Edit > Revert Agent Edit).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/table-dark.png">
  <img alt="A TSV file open as a table, with two cells changed by claude-code highlighted and listed in the right sidebar" src="docs/images/table-light.png">
</picture>

## FAQ

**macOS says the app is damaged or can’t be opened.** Run `xattr -dr com.apple.quarantine /Applications/with-editor.app` and open it again.

**Does it run on Intel Macs, Windows, or Linux?** No. Apple silicon Macs running macOS 11 or later only.

**The agent can’t connect (401, 403, or a port error).** See [Troubleshooting](docs/manual/en/troubleshooting.md). After regenerating the token you have to register again.

**Can the agent save my files?** No. Only you can save.

**Why are tool results in Japanese?** MCP tool descriptions, results, and error messages are in Japanese regardless of the app’s language.

**Where are my settings and data?** `~/Library/Application Support/local.with-editor.desktop/` ([Settings and data](docs/manual/en/settings-and-data.md)).

## For agents

If you are an AI agent using the with-editor MCP server, read [docs/agents.md](docs/agents.md) first. In short: a human has these documents open and may be typing right now. Reuse one MCP session and end it with `DELETE /mcp`; start with `list_documents`; read with `read_document` and pass its `version` as `baseVersion` when you edit; on `CONFLICT`, read again. You can’t save, and don’t rewrite open documents’ files directly.

Claude Code users can install the same guidance as a skill with `wedt skill install` (or `--project` for one repository; `wedt skill uninstall` removes it). It picks the place for the work: the chat for a short exchange, `create_untitled_document` for a draft, and a file opened with `wedt {file}` and edited through the MCP tools.

## Feedback

This is the first release, so rough edges are likely. Please report bugs and requests in [GitHub Issues](https://github.com/cocoiti/with-editor/issues).

## License

[MIT](LICENSE)
