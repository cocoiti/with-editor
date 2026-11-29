import { type ChatBackend, tauriChatBackend } from "./backend";
import { type Composer, createComposer } from "./composer";
import { createHistoryView, type HistoryView } from "./history";

/** MCP のセッションもイベントの流れの接続もないときに出す帯。 */
export const NO_AGENT_MESSAGE =
  "エージェントが接続していません。送ったメッセージは、エージェントが読みに来るまで「未受け取り」のまま残ります。";

export interface ChatWindow {
  readonly history: HistoryView;
  readonly composer: Composer;
  readonly banner: HTMLElement;
}

/**
 * チャットのウィンドウ（docs/spec/chat.md の「チャットのウィンドウ」）: 上から帯・履歴・送る欄を並べる。
 * 本体からの知らせを受け取り始めてから、履歴・接続しているエージェントの数・打ちかけの文字を取る（取り始めてから
 * 届いた知らせを落とさない）。開いたとき・前面になったときは送る欄にフォーカスを置く。
 */
export async function mountChatWindow(
  root: HTMLElement,
  backend: ChatBackend = tauriChatBackend,
): Promise<ChatWindow> {
  const banner = document.createElement("p");
  banner.className = "chat-banner";
  banner.setAttribute("role", "status");
  banner.textContent = NO_AGENT_MESSAGE;
  banner.hidden = true;

  const history = createHistoryView();
  const composer = createComposer({
    send: (text) => backend.send(text),
    saveDraft: (text) => void backend.setDraft(text).catch(() => {}),
    onSent: (message) => history.add(message, { own: true }),
  });
  root.append(banner, history.element, composer.element);

  // 数を取り直すたびに番号を振り、古い応答で新しい状態を上書きしない。
  let presenceRequest = 0;
  const refreshPresence = async () => {
    const request = ++presenceRequest;
    const { sessions, connections } = await backend.presence();
    if (request === presenceRequest) banner.hidden = sessions + connections > 0;
  };

  await Promise.all([
    backend.onMessageAdded((message) =>
      history.add(message, { own: message.author.kind === "human" }),
    ),
    backend.onMessageReceived(({ messageId, receivedAt }) =>
      history.received(messageId, receivedAt),
    ),
    backend.onPresenceChanged(() => void refreshPresence()),
    backend.onMenuUndo(() => composer.undo()),
    backend.onMenuRedo(() => composer.redo()),
    backend.onFocused(() => composer.focus()),
  ]);

  const [messages, draft] = await Promise.all([
    backend.messages(),
    backend.draft(),
    refreshPresence(),
  ]);
  for (const message of messages) history.add(message);
  history.scrollToBottom();
  // 取っている間に打ち始めていたら、その文字を残す。
  if (composer.field.value === "") composer.setValue(draft);
  composer.focus();
  return { history, composer, banner };
}
