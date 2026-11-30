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
