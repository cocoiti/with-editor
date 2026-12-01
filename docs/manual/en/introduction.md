# Introduction

with-editor is an editor that lets AI agents (such as Claude Code) read and write the documents you have open in the macOS app, at the same time as you, through MCP tools. Agent edits appear on screen showing who wrote them, and you can revert them one at a time.

## What you can do

- Open and edit Markdown and text files (tabs, Find and Replace, Print, Markdown preview [including Mermaid diagrams], and a sidebar listing the files in a folder)
- Edit CSV and TSV files as table cells
- Let agents use MCP tools to read your open documents, replace and insert text, replace sections, and rewrite table cells, rows, and columns. Their edits merge with yours without conflicts, even while you are typing
- See agent edits in a list, and mark them as reviewed or revert them one at a time. You can see which agents are connected and where their cursors are
- Send messages to agents from the app’s chat, and discuss ranges of text through comments
- Stop Claude Code when it tries to rewrite the file of an open document directly with `Edit` or `Write`, and make it use the MCP tools instead ([Claude Code hook](claude-code-hook.md))

Only you can save. Agents can’t save; they are told whether a document has unsaved changes.

## Open from Terminal (wedt)

You can open files and folders from Terminal with the `wedt` command (to put it on your PATH, see [Install](install.md)).

```sh
wedt [file|folder ...]
```

- `wedt a.md` opens `a.md`, and `wedt .` opens the current folder in a folder window. If you pass several, they open in the order you passed them. If the app is running, they open in that app
- `wedt` with no arguments only starts the app (or brings it to the front if it’s running)
- If any of the paths you pass doesn’t exist, nothing opens and `wedt: {path}: No such file or directory` is shown (no new file is created)
- `wedt --help` (`-h`) shows how to use it, and `wedt --version` (`-v`) shows the version
- To open a file whose name starts with `-`, put it after `--`, as in `wedt -- -x.md`

## Supported files

| File | How it’s handled |
|---|---|
| `.md`, `.markdown` | Text with Markdown highlighting and preview |
| `.csv`, `.tsv` | Table documents (shown and edited as cells; `kind` in MCP is `table`) |
| Other text (`.txt`, `.json`, files without an extension, and so on) | Plain text. Opens regardless of the extension |
| Binary files | Can’t be opened (you are told it can’t be opened) |

The text encoding is guessed when a file is opened (UTF-8, Shift_JIS, and so on), and files are saved in the encoding and line endings they were opened with. If the guess is wrong, choose File > Reopen with Encoding.

The app runs only on macOS.

---

[Manual contents](README.md)
