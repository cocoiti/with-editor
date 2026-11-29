import type { ChatBackend, ChatMessage, ChatPresence, ChatReceived, OpenDocument } from "./backend";

let next = 1;

/** 単体テスト用の開いていた文書。 */
export function openDocument(name: string, documentId = `doc-${name}`): OpenDocument {
  return { documentId, name, path: `/Users/u/${name}` };
}

/** 単体テスト用の人のメッセージ。 */
export function humanMessage(
  text: string,
  {
    messageId = `msg-${next++}`,
    sentAt = "2026-11-29T09:05:30+09:00",
    openDocuments = [] as OpenDocument[],
    focusedDocumentId = null as string | null,
    receivedAt = null as string | null,
  } = {},
): ChatMessage {
  return {
    messageId,
    author: { kind: "human" },
    text,
    sentAt,
    openDocuments,
    focusedDocumentId,
    receivedAt,
  };
}

/** 単体テスト用のエージェントのメッセージ。 */
export function agentMessage(
  text: string,
  { name = "claude-code", messageId = `msg-${next++}`, sentAt = "2026-11-29T09:05:30+09:00" } = {},
): ChatMessage {
  return {
    messageId,
    author: { kind: "agent", name },
    text,
    sentAt,
    openDocuments: null,
    focusedDocumentId: null,
    receivedAt: null,
  };
}

/**
 * 本体を模したもの。`send` は `reply` で返し方を変えられる（既定は人のメッセージを作って返し、追加の知らせも送る）。
 * `emit*` で本体からの知らせを送る。
 */
export function fakeChatBackend({
  history = [] as ChatMessage[],
  presence = { sessions: 0, connections: 0 } as ChatPresence,
  draft = "",
} = {}) {
  const handlers = {
    added: new Set<(m: ChatMessage) => void>(),
    received: new Set<(r: ChatReceived) => void>(),
    presence: new Set<() => void>(),
    undo: new Set<() => void>(),
    redo: new Set<() => void>(),
    focused: new Set<() => void>(),
  };
  const state = {
    history: [...history],
    presence,
    draft,
    sent: [] as string[],
    /** 次の送信の失敗の説明。null なら送れる。 */
    failWith: null as string | null,
  };
  const on =
    <T>(set: Set<T>) =>
    async (handler: T) => {
      set.add(handler);
      return () => void set.delete(handler);
    };
  const emitAdded = (message: ChatMessage) => {
    state.history.push(message);
    handlers.added.forEach((h) => h(message));
  };
  const backend: ChatBackend = {
    send: async (text) => {
      state.sent.push(text);
      if (state.failWith != null) throw state.failWith;
      const message = humanMessage(text.replace(/\r\n/g, "\n").trim());
      emitAdded(message);
      return message;
    },
    messages: async () => [...state.history],
    presence: async () => state.presence,
    draft: async () => state.draft,
    setDraft: async (text) => {
      state.draft = text;
    },
    onMessageAdded: on(handlers.added),
    onMessageReceived: on(handlers.received),
    onPresenceChanged: on(handlers.presence),
    onMenuUndo: on(handlers.undo),
    onMenuRedo: on(handlers.redo),
    onFocused: on(handlers.focused),
  };
  return {
    backend,
    state,
    emitAdded,
    emitReceived: (received: ChatReceived) => handlers.received.forEach((h) => h(received)),
    setPresence: (next: ChatPresence) => {
      state.presence = next;
      handlers.presence.forEach((h) => h());
    },
    menuUndo: () => handlers.undo.forEach((h) => h()),
    menuRedo: () => handlers.redo.forEach((h) => h()),
    focus: () => handlers.focused.forEach((h) => h()),
  };
}
