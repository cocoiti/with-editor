---
name: with-editor
description: Use when working together with a human in the with-editor app - reading or editing a Markdown or text document the human has open in with-editor, drafting text with them, or talking with them in the with-editor chat. Covers when to use the chat, an untitled document, or a file opened with wedt, and how to edit through the with-editor MCP tools instead of writing the file.
---

# Working with a human in with-editor

with-editor is a desktop editor. A human has documents open in it and may be typing in them right now. Its MCP server (`with-editor`) lets you read and edit those documents at the same time; your edits appear on the human's screen at once. The full guide is `docs/agents.md` in the with-editor repository.

## Pick the right place for the work

### A short exchange: use the chat

For questions, answers, and short notes, use the chat in the document window. Don't create a file or a document for it.

- `read_chat_messages` returns the human's messages you haven't received yet. `post_chat_message` with `text` writes your reply
- To wait for new messages without polling, keep the event stream open (in Claude Code, run it with Monitor):

  ```sh
  curl -N -H "Authorization: Bearer {token}" http://127.0.0.1:{port}/events | grep --line-buffered "^data: "
  ```

  Each `data:` line is one JSON event. A `chat.message` event carries the new message. An empty `message.text` means "look at this": read `message.focusedDocumentId` and, if present, `message.selection`

### Drafting together: create an untitled document

For a draft, a plan, or notes you write together, create an Untitled document instead of a file.

- `create_untitled_document` with an optional `text` (Markdown) as the first content returns `documentId`, `name`, and `version`. No file is created
- Read and edit it with that `documentId` (it has no `path`). Pass `version` as `baseVersion` if you edit right away
- The tab opens without bringing the app to the front, so tell the human in the chat that you made it
- You can't save it. The human decides whether and where to save it

### Changing a file together: open it with wedt, then edit through MCP

When you and the human work on an existing file:

1. Open it in the app with `wedt {file}` in the shell (relative paths are fine). It returns as soon as the app has been asked to open it
2. Call `list_documents` and find the document by its `path` (if it isn't listed yet, wait a moment and call it again). Note its `documentId`
3. Read it with `read_document` (or `get_outline` for headings, `read_table` for CSV/TSV) and note `version`
4. Edit with `replace_text`, `insert_text`, or `replace_section` (tables: `set_cells`, `insert_rows`, `delete_rows`, `insert_columns`, `delete_columns`), passing that `version` as `baseVersion`. On `CONFLICT`, read again and redo the edit

While the file is open in with-editor, don't rewrite it with `Edit`, `Write`, or other file tools: the human's unsaved text would be lost or diverge, and the Claude Code hook refuses it if the human set it up. Don't trust the file on disk either: when `unsaved` is `true`, read through the MCP tools. Only the human saves.

Use `add_comment`, `reply_comment`, and `resolve_comment` (see `list_comments`) to discuss a passage without changing the text.

## When the with-editor tools are missing

If you can't see the with-editor MCP tools, or calls fail to connect:

- Ask the human to open the app: run `wedt` with no arguments, or start with-editor from Applications
- If the server isn't registered, ask the human to copy the command from the app's MCP Connection Info window (with-editor > MCP Connection Info) and run it. It looks like:

  ```sh
  claude mcp add --transport http with-editor http://127.0.0.1:{port}/mcp --header "Authorization: Bearer {token}"
  ```

- A 401 means the token was regenerated: register again with the new token

## Sessions

- Reuse one MCP session. Don't open a new session for every call
- When you are done, end the session (HTTP `DELETE /mcp` with your `Mcp-Session-Id`)
- Choose a `clientInfo.name` that tells your role apart, such as `claude-code`. It is shown on your cursor, edits, and messages
