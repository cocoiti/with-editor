import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AGENT_SESSION_ENDED, AGENT_SESSION_STARTED } from "../agent-edits/backend";

/** 本体のコマンドの名前（src-tauri/src/commands/chat.rs）。 */
export const CHAT_SEND = "chat_send";
export const CHAT_NOTIFY = "chat_notify";
export const CHAT_MESSAGES = "chat_messages";
export const CHAT_PRESENCE = "chat_presence";
export const CHAT_PANEL_SETTINGS = "chat_panel_settings";
export const CHAT_SET_PANEL_SETTINGS = "chat_set_panel_settings";

/** メニューの「チャット」で、本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。 */
export const MENU_CHAT = "menu-chat";
/** メニューの「編集」の「エージェントに知らせる」で、本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。 */
export const MENU_NOTIFY_AGENT = "menu-notify-agent";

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

/**
 * 本文なしのメッセージに付ける、送った時点にエディタで選んでいた範囲（本体の `ChatSelection`。docs/spec/chat.md の
 * 「選んでいる範囲」）。行と列は 1 から、列は Unicode のコードポイントで数える。`end` は最後の文字の直後の位置。
 */
export interface ChatSelection {
  startLine: number;
  startColumn: number;
  endLine: number;
  endColumn: number;
  /** 範囲の文字そのまま。10000 文字を超えるときは null。 */
  text: string | null;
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
  /** 本文なしのメッセージ（`text` が空）のときだけ、選んでいた範囲。ほかは null。 */
  selection: ChatSelection | null;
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

/**
 * チャットの欄の出す・隠すと幅（本体の `ChatPanelSettings`）。設定ファイルの `chatPanelOpen`・`chatPanelWidth` と、
 * ウィンドウの記録の `chatPanel` の形（docs/spec/chat.md の「覚えておく状態」）。
 */
export interface ChatPanelState {
  open: boolean;
  /** 覚えている幅（px の整数。280〜640）。 */
  width: number;
}

type Unlisten = () => void;

/**
 * チャットの欄と本体とのやりとり。どのエージェントに送るかには依らない（送ったメッセージは、読みに来た
 * エージェントが受け取る）。単体テストでは模したものを渡す。
 */
export interface ChatBackend {
  /** `text` を送る。本体が履歴に入れたメッセージを返す。送れなければ本体の説明の文で失敗する。 */
  send(text: string): Promise<ChatMessage>;
  /**
   * 「エージェントに知らせる」: 文書 `documentId` と選んでいる範囲 `selection`（なければ null）を、本文なしの
   * メッセージとして送る。本体が履歴に入れたメッセージを返す。受け付けられなければ本体の説明の文で失敗する。
   */
  notify(documentId: string, selection: ChatSelection | null): Promise<ChatMessage>;
  /** 本体の履歴（古い順）。 */
  messages(): Promise<ChatMessage[]>;
  presence(): Promise<ChatPresence>;
  onMessageAdded(handler: (message: ChatMessage) => void): Promise<Unlisten>;
  onMessageReceived(handler: (received: ChatReceived) => void): Promise<Unlisten>;
  /** セッションが始まった・終わった・イベントの流れの接続の数が変わったときに呼ばれる（数は取り直す）。 */
  onPresenceChanged(handler: () => void): Promise<Unlisten>;
  /** 新しい文書のウィンドウの欄の出す・隠すと幅（設定ファイルの値）。 */
  panelSettings(): Promise<ChatPanelState>;
  /** 欄を出した・隠した・幅を変え終えたときに、このウィンドウの今の状態で設定ファイルを書き換える。 */
  setPanelSettings(state: ChatPanelState): Promise<void>;
}

/** Tauri の IPC で本体とやりとりする。 */
export const tauriChatBackend: ChatBackend = {
  send: (text) => invoke<ChatMessage>(CHAT_SEND, { text }),
  notify: (documentId, selection) => invoke<ChatMessage>(CHAT_NOTIFY, { documentId, selection }),
  messages: () => invoke<ChatMessage[]>(CHAT_MESSAGES),
  presence: () => invoke<ChatPresence>(CHAT_PRESENCE),
  panelSettings: () => invoke<ChatPanelState>(CHAT_PANEL_SETTINGS),
  setPanelSettings: async (state) => {
    await invoke(CHAT_SET_PANEL_SETTINGS, { ...state });
  },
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
};
