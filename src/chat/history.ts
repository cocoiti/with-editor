import type { ChatMessage } from "./backend";
import {
  authorName,
  contextText,
  formatDateTime,
  formatTime,
  MAX_HISTORY,
  messageNumber,
  receiptText,
} from "./format";
import { isNotification, notifiedText } from "./notify";
import { t } from "../i18n";

/** 履歴の読み上げの名前。 */
export const HISTORY_LABEL = t("chat.history");
/** 1 件もないときに履歴の中央に出す案内。 */
export const EMPTY_HINT = t("chat.emptyHint");
/** 上にスクロールしているときに新しいメッセージが来たら出すボタン。 */
export const NEW_MESSAGES_LABEL = t("chat.newMessages");
/** 下端からこれ以内なら一番下にいるとみなす（px）。 */
export const BOTTOM_SLACK = 40;

export interface HistoryView {
  readonly element: HTMLElement;
  /** 履歴の要素（スクロールする）。 */
  readonly log: HTMLElement;
  /**
   * メッセージを足す。すでにあれば足さない（受け取りの時刻があれば合わせる）。自分のメッセージ（`own`）は一番下まで
   * スクロールする。エージェントのメッセージは、一番下にいれば一番下まで、上にいれば位置を変えずにボタンを出す。
   */
  add(message: ChatMessage, options?: { own?: boolean }): void;
  /** 人のメッセージが受け取り済みになった。 */
  received(messageId: string, receivedAt: string): void;
  scrollToBottom(): void;
}

/**
 * チャットの履歴（docs/spec/chat.md の「履歴」）。古いものを上、新しいものを下に並べ、1 件ごとに送り手・時刻・本文と、
 * 人のメッセージには受け取りと手がかりの行を出す。本体と同じく 1000 件を超えたら古いものから消す。
 */
export function createHistoryView(): HistoryView {
  const element = document.createElement("div");
  element.className = "chat-history-wrap";

  const log = document.createElement("div");
  log.className = "chat-history";
  log.setAttribute("role", "log");
  log.setAttribute("aria-live", "polite");
  log.setAttribute("aria-label", HISTORY_LABEL);
  log.tabIndex = 0;

  const empty = document.createElement("p");
  empty.className = "chat-empty";
  empty.textContent = EMPTY_HINT;

  const jump = document.createElement("button");
  jump.type = "button";
  jump.className = "chat-new-messages";
  jump.textContent = NEW_MESSAGES_LABEL;
  jump.hidden = true;

  element.append(log, empty, jump);

  const items = new Map<string, { message: ChatMessage; element: HTMLElement }>();
  /** メッセージより先に届いた受け取りの時刻。 */
  const pendingReceipts = new Map<string, string>();

  const atBottom = () => log.scrollHeight - log.scrollTop - log.clientHeight <= BOTTOM_SLACK;
  const scrollToBottom = () => {
    log.scrollTop = log.scrollHeight;
    jump.hidden = true;
  };

  log.addEventListener("scroll", () => {
    if (atBottom()) jump.hidden = true;
  });
  jump.addEventListener("click", scrollToBottom);

  const setReceipt = (id: string, receivedAt: string) => {
    const item = items.get(id);
    if (!item || item.message.author.kind !== "human") return;
    item.message = { ...item.message, receivedAt };
    const receipt = item.element.querySelector<HTMLElement>(".chat-receipt");
    if (receipt) {
      receipt.textContent = receiptText(receivedAt);
      receipt.dataset.received = "true";
    }
  };

  return {
    element,
    log,
    add(message, { own = false } = {}) {
      const existing = items.get(message.messageId);
      if (existing) {
        if (message.receivedAt != null && existing.message.receivedAt == null) {
          setReceipt(message.messageId, message.receivedAt);
        }
        return;
      }
      const wasAtBottom = atBottom();
      const node = renderMessage(message);
      // ほとんどは一番新しいもの。そうでなければ番号の順の位置に入れる。
      const number = messageNumber(message.messageId);
      const after = [...log.children].find(
        (child) => messageNumber((child as HTMLElement).dataset.messageId ?? "") > number,
      );
      log.insertBefore(node, after ?? null);
      items.set(message.messageId, { message, element: node });
      const receipt = pendingReceipts.get(message.messageId);
      if (receipt != null) {
        pendingReceipts.delete(message.messageId);
        setReceipt(message.messageId, receipt);
      }
      while (items.size > MAX_HISTORY) {
        const oldest = log.firstElementChild as HTMLElement | null;
        if (!oldest) break;
        items.delete(oldest.dataset.messageId ?? "");
        oldest.remove();
      }
      empty.hidden = true;
      if (own || wasAtBottom) {
        scrollToBottom();
      } else if (message.author.kind === "agent") {
        jump.hidden = false;
      }
    },
    received(messageId, receivedAt) {
      if (items.has(messageId)) setReceipt(messageId, receivedAt);
      else pendingReceipts.set(messageId, receivedAt);
    },
    scrollToBottom,
  };
}

/** 1 件のメッセージ。 */
function renderMessage(message: ChatMessage): HTMLElement {
  const node = document.createElement("div");
  node.className = "chat-message";
  node.dataset.messageId = message.messageId;
  node.dataset.author = message.author.kind;

  const header = document.createElement("div");
  header.className = "chat-message-header";
  const author = document.createElement("span");
  author.className = "chat-author";
  author.textContent = authorName(message);
  const sentAt = new Date(message.sentAt);
  const time = document.createElement("time");
  time.className = "chat-time";
  time.dateTime = message.sentAt;
  time.textContent = formatTime(sentAt);
  time.title = formatDateTime(sentAt);
  header.append(author, time);

  const text = document.createElement("div");
  text.className = "chat-text";
  if (isNotification(message)) {
    // 本文なしのメッセージは、本文の代わりに `知らせました: {名前}（…行目を選択）` を斜体で出す。
    text.dataset.notification = "true";
    text.textContent = notifiedText(message);
  } else {
    text.textContent = message.text;
  }
  node.append(header, text);

  if (message.author.kind === "human") {
    const receipt = document.createElement("div");
    receipt.className = "chat-receipt";
    receipt.setAttribute("aria-live", "off");
    receipt.textContent = receiptText(message.receivedAt);
    if (message.receivedAt != null) receipt.dataset.received = "true";
    const context = document.createElement("div");
    context.className = "chat-context";
    context.textContent = contextText(message);
    node.append(receipt, context);
  }
  return node;
}
