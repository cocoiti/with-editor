import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AGENT_SESSION_ENDED, AGENT_SESSION_STARTED } from "../agent-edits/backend";
import { listenOnCurrentWindow, MENU_REDO, MENU_UNDO } from "../editor/edit-menu";

/** 本体のコマンドの名前（src-tauri/src/commands/chat.rs）。 */
export const CHAT_SEND = "chat_send";
export const CHAT_MESSAGES = "chat_messages";
export const CHAT_PRESENCE = "chat_presence";
export const CHAT_DRAFT = "chat_draft";
export const CHAT_SET_DRAFT = "chat_set_draft";

/** 本体がすべてのウィンドウに送るイベント（src-tauri/src/commands/chat.rs）。 */
export const CHAT_MESSAGE_ADDED = "chat-message-added";
export const CHAT_MESSAGE_RECEIVED = "chat-message-received";
export const CHAT_CONNECTIONS_CHANGED = "chat-connections-changed";

/** メッセージを書いた人（本体の `Author`）。 */
export type Author = { kind: "human" } | { kind: "agent"; name: string };

/** メッセージに付く、開いていた 1 つの文書（本体の `OpenDocument`。`list_documents` の要素に ID を足したもの）。 */
export interface OpenDocument {
  documentId: string;
  name: string;
  path: string | null;
}

/** チャットの 1 件のメッセージ（本体の `ChatMessage`。docs/spec/chat.md の「メッセージ」）。 */
export interface ChatMessage {
  messageId: string;
  author: Author;
  text: string;
  /** RFC 3339（時差付き・秒まで）。 */
  sentAt: string;
  /** 人のメッセージを送った時点で開いていた文書。エージェントのメッセージは null。 */
  openDocuments: OpenDocument[] | null;
  focusedDocumentId: string | null;
  /** 受け取り済みになった時刻。まだなら・エージェントのメッセージは null。 */
  receivedAt: string | null;
}

/** 人のメッセージが受け取り済みになったことの知らせ（本体の `ChatReceived`）。 */
export interface ChatReceived {
  messageId: string;
  receivedAt: string;
}

/** 接続しているエージェントの数（本体の `ChatPresence`）。 */
export interface ChatPresence {
  /** MCP のセッションの数。 */
  sessions: number;
  /** イベントの流れの接続の数。 */
  connections: number;
}

type Unlisten = () => void;

/**
 * チャットのウィンドウと本体とのやりとり。どのエージェントに送るかには依らない（送ったメッセージは、読みに来た
 * エージェントが受け取る）。単体テストでは模したものを渡す。
 */
export interface ChatBackend {
  /** `text` を送る。本体が履歴に入れたメッセージを返す。送れなければ本体の説明の文で失敗する。 */
  send(text: string): Promise<ChatMessage>;
  /** 本体の履歴（古い順）。 */
  messages(): Promise<ChatMessage[]>;
  presence(): Promise<ChatPresence>;
  /** 送る欄に打ちかけの文字（閉じる前に覚えさせたもの）。 */
  draft(): Promise<string>;
  setDraft(text: string): Promise<void>;
  onMessageAdded(handler: (message: ChatMessage) => void): Promise<Unlisten>;
  onMessageReceived(handler: (received: ChatReceived) => void): Promise<Unlisten>;
  /** セッションが始まった・終わった・イベントの流れの接続の数が変わったときに呼ばれる（数は取り直す）。 */
  onPresenceChanged(handler: () => void): Promise<Unlisten>;
  /** メニューの「取り消す」「やり直す」（本体がこのウィンドウが前にあるときに送る）。 */
  onMenuUndo(handler: () => void): Promise<Unlisten>;
  onMenuRedo(handler: () => void): Promise<Unlisten>;
  /** このウィンドウが前面になったときに呼ばれる。 */
  onFocused(handler: () => void): Promise<Unlisten>;
}

/** Tauri の IPC で本体とやりとりする。 */
export const tauriChatBackend: ChatBackend = {
  send: (text) => invoke<ChatMessage>(CHAT_SEND, { text }),
  messages: () => invoke<ChatMessage[]>(CHAT_MESSAGES),
  presence: () => invoke<ChatPresence>(CHAT_PRESENCE),
  draft: () => invoke<string>(CHAT_DRAFT),
  setDraft: (text) => invoke<void>(CHAT_SET_DRAFT, { text }),
  onMessageAdded: (handler) =>
    listen<ChatMessage>(CHAT_MESSAGE_ADDED, (event) => handler(event.payload)),
  onMessageReceived: (handler) =>
    listen<ChatReceived>(CHAT_MESSAGE_RECEIVED, (event) => handler(event.payload)),
  onPresenceChanged: async (handler) => {
    const stops = await Promise.all(
      [AGENT_SESSION_STARTED, AGENT_SESSION_ENDED, CHAT_CONNECTIONS_CHANGED].map((name) =>
        listen(name, () => handler()),
      ),
    );
    return () => stops.forEach((stop) => stop());
  },
  onMenuUndo: (handler) => listenOnCurrentWindow(MENU_UNDO, () => handler()),
  onMenuRedo: (handler) => listenOnCurrentWindow(MENU_REDO, () => handler()),
  onFocused: (handler) =>
    getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) handler();
    }),
};
