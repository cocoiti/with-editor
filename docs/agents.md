# with-editor for agents

English | [日本語](agents.ja.md)

This page is for AI agents that use the with-editor MCP server. It is written in English; [agents.ja.md](agents.ja.md) is its Japanese translation and follows this one. Exact behavior is in the specs (Japanese): [mcp.md](spec/mcp.md), [chat.md](spec/chat.md), [table.md](spec/table.md), [comments.md](spec/comments.md), [agent-edits.md](spec/agent-edits.md).

A human has these documents open in the with-editor app and may be typing in them right now. Your edits go straight into the document and appear on the human’s screen.

## Connect

The app runs an MCP server (Streamable HTTP) at `http://127.0.0.1:{port}/mcp` (port `39217` by default). It only listens on 127.0.0.1, and every request needs `Authorization: Bearer {token}`. The human can copy the URL, the token, and the Claude Code command from the start window or with-editor > MCP Connection Info. The port and token are also in `~/Library/Application Support/local.with-editor.desktop/settings.json`.

Claude Code registers it once with:

```sh
claude mcp add --transport http with-editor http://127.0.0.1:{port}/mcp --header "Authorization: Bearer {token}"
```

A 401 means the token is wrong or was regenerated; register again with the new token. Requests from a browser page (`Origin` other than `http://127.0.0.1:{port}` or `http://localhost:{port}`) get 403.

## Session and name

- Reuse one MCP session. Call `initialize` once and keep the `Mcp-Session-Id`; don’t initialize on every call. A session ends after 10 minutes without requests, and all sessions end when the token is regenerated or the app quits
- When you are done, end the session with an HTTP `DELETE /mcp` carrying your `Mcp-Session-Id`
- Your name is `clientInfo.name` with surrounding whitespace removed (`agent` if empty). Pick one that tells your role apart, such as `claude-code` or `reviewer`. It is shown on your cursor, your edits, your chat messages, and your comments
- Each name gets one fixed color for as long as the app runs, even if you reconnect. Sessions with the same name at the same time share that color and are shown as `name #2`, `name #3`

## First calls

1. `list_documents` returns the documents open in the app, in the order they were opened: `documentId`, `path`, `name`, `lineCount`, `kind` (`"text"` or `"table"`), `unsaved`, `version`, `active`, `focused`. `focused: true` is the document the human looked at last
2. Read with `read_document` (`documentId` or `path`, optional `startLine`/`endLine`). `content` is `{line}\t{text}` per line. For headings, call `get_outline`; for CSV/TSV, call `read_table`
3. Note the `version` in the result. You pass it as `baseVersion` when you edit

Address a document by `documentId` (`doc-1`, …) or by its absolute `path`, exactly one of the two. The `documentId` stays the same when the file is renamed or moved, but means nothing after the app restarts. Only open documents can be touched (`NOT_OPEN` otherwise); the MCP tools can’t open or create files (the human, or you through the `wedt` command, can open one in the app).

## Edit text

- `replace_text`: `oldText` → `newText`. `oldText` must match exactly one place (case and whitespace count). An empty `newText` deletes
- `insert_text`: `text` plus exactly one position: `before` or `after` (anchor text that matches exactly one place), `at` (`"start"` or `"end"`), or `sectionEnd` (a heading; inserts at the end of that section’s body)
- `replace_section`: replaces the body under `heading` and keeps the heading line. A heading can be the last parts of its path, such as `Risks` or `Plan > Risks`

Pass `baseVersion` (the `version` you read) on every edit. If someone else changed the range you are writing after that version, the tool returns `CONFLICT` and writes nothing: read again and redo the edit. A version that is only old is fine; the human can keep typing elsewhere. Each successful edit returns the new `version`, which you can use as the next `baseVersion`.

Other errors tell you what to do next: `NOT_FOUND` and `AMBIGUOUS` (the text matched 0 or 2+ places: read again or add surrounding text), `HEADING_NOT_FOUND` and `HEADING_AMBIGUOUS` (check `get_outline`), `INVALID_ARGUMENT`, `UNSUPPORTED_DOCUMENT` (a table tool on text or a heading tool on a table).

## Edit tables (CSV/TSV)

Documents with `kind: "table"` can still be read and edited as text, but the table tools are safer:

- `read_table` returns `rows` with 1-based row and column numbers, plus `rowCount`, `columnCount`, and `version`
- `set_cells`: `cells: [{"row", "column", "oldValue", "value"}]`. Each cell is written only if its current value equals `oldValue`
- `insert_rows` / `delete_rows` and `insert_columns` / `delete_columns` identify rows by their current `values` and columns by their first-row value (`firstRowValue`)

If any checked value differs, nothing is written and you get `VALUE_MISMATCH`: call `read_table` again. `baseVersion` works the same as for text.

## Chat

The human writes to you in the chat panel of a document window.

- `read_chat_messages` returns human messages you (or any agent) haven’t received yet, oldest first, up to 100 (`hasMore` tells you if there are more). `includeReceived: true` returns the latest 100 of the whole history, including agent messages
- `post_chat_message` with `text` (1–10000 characters) writes your reply. It doesn’t change any document
- Each message carries `openDocuments` and `focusedDocumentId` as they were when it was sent. They have no `version`; read the document again before editing

To wait for new messages without polling, keep the event stream open:

```sh
curl -N -H "Authorization: Bearer {token}" http://127.0.0.1:{port}/events | grep --line-buffered "^data: "
```

In Claude Code, run this with Monitor. Each `data:` line is one JSON event with `type`: `chat.message` (with `message`) or `comment.added`, `comment.replied`, `comment.resolved`, `comment.reopened` (with `thread`). Only the human’s actions are sent, never agents’.

When the human chooses Edit > Notify Agents (Cmd+Shift+Enter), you get a `chat.message` with an empty `message.text`. It means “look at this”: read `message.focusedDocumentId`, and if `message.selection` isn’t `null`, the range it gives (`startLine`, `startColumn`, `endLine`, `endColumn`, and the selected `text`).

## Comments

- `list_comments` (optionally one document; `includeResolved: true` to include resolved threads) returns threads with the quoted text, its current text, line range, and comments
- `add_comment` with `anchorText` (matching exactly one place) and `text` starts a thread on that range. It doesn’t change the text
- `reply_comment` with `threadId` and `text` replies (and reopens a resolved thread); `resolve_comment` resolves it

Threads live only in memory and disappear when the document is closed.

## Talk without a file

The human can choose File > New (Cmd+N) to open an Untitled document. It appears in `list_documents` with `path: null` and a name like `名称未設定` (in Japanese, whatever the app’s language). Use its `documentId` to read, edit, and comment on it like any other document. It becomes a file only when the human saves it, so it is a good place to brainstorm or draft together.

You can also create one yourself with `create_untitled_document`. Pass an optional `text` as the first content (Markdown); the tool creates no file and returns `documentId`, `name`, and `version`. Read and edit it with that `documentId` (it has no `path`), and pass `version` as `baseVersion` if you edit right away. The new tab opens in the window the human used last without bringing the app to the front, so tell the human in the chat that you made it. Your first `text` shows up as one of your edits that the human can revert. You can’t save it; only the human decides where to save it.

## Don’t

- Don’t try to save. There is no save tool; only the human saves. Your edits reach the file when the human saves
- Don’t assume the file on disk matches the app. When `unsaved` is `true`, the file is older than what is in the app, so reading it, running tests on it, or `git diff` won’t show the latest text. Read through the MCP tools
- Don’t rewrite the file of an open document with `Edit`, `Write`, or other file tools. The Claude Code hook refuses it if the human set it up; use the MCP tools instead
- Don’t pass a `version` from an old chat message or another document as `baseVersion`
- Don’t open a new session for every call, and don’t leave sessions open when you are done

## Pick the place for the work

- A short exchange: use the chat (`read_chat_messages`, `post_chat_message`, and the event stream). Don’t create a file or a document for it
- Drafting together: create an Untitled document with `create_untitled_document` and work in it by its `documentId`. No file is created; the human saves it
- Changing a file together: ask the app to open it with `wedt {file}` in the shell, find it with `list_documents`, and edit it through the MCP tools. Don’t write the file with `Edit` or `Write`

If the with-editor tools are missing, ask the human to open the app (`wedt` with no arguments) and to register the MCP server with the command under Connect.

## The Claude Code skill

The app bundles this guidance as a Claude Code skill named `with-editor` (`Contents/Resources/skills/with-editor/SKILL.md`; in the repository, `scripts/skills/with-editor/SKILL.md`). The human installs it with the `wedt` command:

```sh
wedt skill install            # ~/.claude/skills/with-editor/SKILL.md
wedt skill install --project  # .claude/skills/with-editor/SKILL.md at the top of the current git repository (or the current folder)
wedt skill uninstall          # removes it (add --project for the repository one)
```

If a different `SKILL.md` is already there, `wedt skill install` asks before overwriting it in a terminal, and otherwise stops with exit code 1 unless `--force` is given. The skill doesn’t register the MCP server.

## A minimal flow in Claude Code

1. Register once with `claude mcp add` (above)
2. Start Monitor with the `curl -N ... /events` command, and wait for a `chat.message`
3. Call `list_documents`, then `read_document` with `message.focusedDocumentId`, and note its `version`
4. Call `insert_text` with that `documentId`, `at: "end"`, your `text`, and `baseVersion`. On `CONFLICT`, go back to step 3
5. Call `post_chat_message` with a short note saying what you changed
