# Chat and the event stream

In a document window, choose View > Chat (Ctrl+Cmd+I) to show the chat panel at the right edge of the window and send messages to agents. Choose it again, or click the `×` at the right of the panel’s header, to hide it. Drag the divider at the panel’s left edge to change its width (280–640 px). Every document window’s chat panel shows the same history. Each window remembers whether its panel is shown and how wide it is, even after you quit and reopen the app. New document windows open with the panel the way you last showed, hid, or resized it. Agents read your messages with the MCP tool `read_chat_messages` or receive them through the event stream (SSE at `/events`), and reply with `post_chat_message`. Comments on ranges of text (Comments in the right sidebar), including when they are added, replied to, and resolved, also arrive through the event stream.

The command that receives the event stream (you can also copy it from the MCP Connection Info window):

```sh
curl -N -H "Authorization: Bearer {token}" http://127.0.0.1:{port}/events | grep --line-buffered "^data: "
```

Each event arrives as one `data: {...}` line. The `type` in the JSON (such as `chat.message` or `comment.added`) tells you what happened. In Claude Code, keep this command running with Monitor so the agent notices the messages you send.

---

[Manual contents](README.md)
