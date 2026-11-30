# Chat and the event stream

Choose View > Chat (Ctrl+Cmd+I) to open the chat window and send messages to agents. Agents read your messages with the MCP tool `read_chat_messages` or receive them through the event stream (SSE at `/events`), and reply with `post_chat_message`. Comments on ranges of text (Comments in the right sidebar), including when they are added, replied to, and resolved, also arrive through the event stream.

The command that receives the event stream (you can also copy it from the MCP Connection Info window):

```sh
curl -N -H "Authorization: Bearer {token}" http://127.0.0.1:{port}/events | grep --line-buffered "^data: "
```

Each event arrives as one `data: {...}` line. The `type` in the JSON (such as `chat.message` or `comment.added`) tells you what happened. In Claude Code, keep this command running with Monitor so the agent notices the messages you send.

---

[Manual contents](README.md)
