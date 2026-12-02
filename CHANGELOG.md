# Changelog

Changes that matter to users of this project are listed here. The changelog is in English only.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/) (while the version is 0.x, the minor version goes up with each new feature).

## [Unreleased]

### Added

#### Editor

- Open and edit Markdown and text files. Includes Markdown highlighting, line numbers, line wrapping, Find and Replace (find next/previous, use selection for find, match count), and the human's undo
- Open any text file regardless of its extension. Binary files are refused with a notice
- The encoding is guessed when a file is opened, and saving writes the file with the encoding and line endings it was opened with. You can reopen a file with a chosen encoding
- A banner warns about files with mixed line endings. The bottom bar shows the line and column, line endings, and encoding
- CSV and TSV files are shown and edited as table cells
- Show a Markdown preview beside the editor (or switch to it). It draws Mermaid code blocks as diagrams, opens links, and shows images from the document’s folder. The editor and the preview scroll together
- Open several files in tabs in one window. Open a folder and open files from the sidebar file list
- Print with “Print…” (Cmd+P)
- Settings for the font and text size, zooming text with Cmd++, Cmd+-, and Cmd+0, and a line wrapping toggle
- The colors follow the macOS accent color, highlight color, and appearance (light or dark)
- Notices are kept in a notice list. Banners and notices are read aloud by VoiceOver, and the app follows the “Reduce motion” and “Increase contrast” settings. F6 moves between areas

#### Files

- “Open…”, “New”, “Open Folder…”, and “Open Recent” are available. Files also open from Finder’s “Open With”, by double-clicking, by dropping onto the Dock, with `open -a`, and by dropping onto a window. You can open several at once
- New (Cmd+N) opens an untitled document right away, and the first save chooses the location and name
- Files are saved only when the human saves (there is no autosave). Unsaved changes are checked for on close and quit. “Save All”, “Save As…”, “Duplicate…”, “Rename…”, “Move…”, and “Revert to Last Saved” are available
- Changes made outside the app are picked up. While you have unsaved changes, an outside change is merged if it does not overlap yours, and a banner asks you to choose only when it does. Overwrites are checked before saving
- When a file disappears, a banner tells you and you can save it elsewhere. The app follows files that were renamed or moved outside the app
- Unsaved changes are kept in a backup, and the next launch after an unclean exit asks whether to restore them
- The windows and tabs open at quit are reopened at the next launch, following the macOS setting
- Failures to open or save are shown in a sheet on the window that started the action

#### Agents (MCP)

- The app has a built-in MCP server listening at `http://127.0.0.1:{port}/mcp` (Streamable HTTP), with a token and Host and Origin checks. The connection info window shows the URL, the token, and the command to register it with Claude Code
- You can change the port and regenerate the token (you are asked to confirm before regenerating)
- Agents can list the open documents (including the one the human has selected), read them, get their outline, and replace text, insert text, and replace sections. A document can be addressed by its path or by a document ID that does not change when the path changes
- Table documents are read as tables, and agents can rewrite cells and insert and delete rows and columns
- Read results include a version, so a write that overlaps a range changed by the human or others after the agent read it can be rejected
- Agents are told whether a document has unsaved changes (agents cannot save)
- Agents can create an untitled document (`create_untitled_document`) to draft text with you without creating a file. It opens without bringing the app to the front, and only you can save it
- A Claude Code PreToolUse hook blocks `Edit`, `Write`, and similar tools on open documents and points agents to the MCP tools

#### Agent edits

- Shows the list of connected agents, each agent’s cursor and edit highlights, and the list of agent edits
- You can review or revert agent edits one at a time. They work from the keyboard and are read aloud by VoiceOver
- A mark appears on a tab when an agent edits a document in a tab that is not selected
- Changes made outside the app also appear in the list as “outside the app” edits, and can be reverted

#### Chat and comments

- Send messages to agents and see the conversation in the chat panel at the right edge of a document window (Ctrl+Cmd+I shows or hides it). Agents receive them through an MCP tool or the event stream (`/events` SSE)
- Attach comment threads to ranges of text, reply to them, and resolve them. Agents read and write them through MCP tools and the event stream too

#### App

- There is a start window, a settings window, and an MCP connection info window. The standard menus (About with-editor, Services, Hide, Help) are available
- The app ID is now `local.with-editor.desktop`. If the data folder of the previous version (`local.with-editor.app`) exists, it is copied over and carried forward on the first launch
- The Claude Code hook script is bundled with the app (`/Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh`)
- Released under the MIT license, and from 0.1 distributed to people other than the author through a Homebrew tap and GitHub Releases. The app is not signed or notarized, so remove the quarantine attribute from the downloaded app before opening it
- A DMG for Apple silicon Macs is distributed on GitHub Releases, and the app can also be installed with a Homebrew cask (`brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor`, then `brew install --cask with-editor`). Because the app is not signed or notarized, remove the quarantine attribute before the first launch
- The app bundles the `wedt` command, which opens files and folders from Terminal with `wedt [file|folder ...]`. A Homebrew cask install puts it on your PATH. For a DMG install, you create a symbolic link (see “Install” in the manual)
- `wedt skill install` places a Claude Code skill that tells agents how to work with you in with-editor (chat for quick exchanges, an untitled document for drafts, opening the file for edits). It goes to `~/.claude/skills/with-editor/`, or to the repository with `--project`, and asks before overwriting. `wedt skill uninstall` removes it
- Requires macOS 11 (Big Sur) or later on a Mac with Apple silicon. Tested on macOS 15 and 26

[Unreleased]: https://github.com/cocoiti/with-editor/commits/main
