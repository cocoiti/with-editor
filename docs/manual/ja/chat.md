# チャットとイベントの流れ

メニューの「表示」の「チャット」（Ctrl+Cmd+I）でチャットのウィンドウを開き、エージェントにメッセージを送れます。エージェントはメッセージを MCP のツール `read_chat_messages` で読むか、イベントの流れ（`/events` の SSE）で受け取り、`post_chat_message` で返事を書きます。本文の範囲に付けたコメント（右の欄の「コメント」）の作成・返信・解決もイベントの流れで届きます。

イベントの流れを受けるコマンド（接続情報のウィンドウからも写せます）:

```sh
curl -N -H "Authorization: Bearer {トークン}" http://127.0.0.1:{ポート}/events | grep --line-buffered "^data: "
```

1 つのイベントが `data: {...}` の 1 行で届きます。JSON の `type`（`chat.message`・`comment.added` など）で何が起きたかが分かります。Claude Code では、このコマンドを Monitor で動かしておくと、送ったメッセージにエージェントが気づけます。

---

[マニュアルの目次](README.md)
