import { formatTime } from "../agent-edits/format";
import type { ChatMessage } from "./backend";
import { t } from "../i18n";

export { formatTime };

/** メッセージの文の最大の長さ（本体の `MAX_TEXT_CHARS`。Unicode のコードポイント）。 */
export const MAX_TEXT_CHARS = 10000;
/** これを超えたら、送る欄の右下に文字の数を出す。 */
export const COUNT_SHOWN_ABOVE = 9000;
/** 本体の履歴に持つメッセージの数（本体の `MAX_HISTORY`）。超えたら古いものから捨てる。 */
export const MAX_HISTORY = 1000;
/** 手がかりの行に名前を出す文書の数。 */
export const CONTEXT_NAMES = 3;

/** 送り手の、人のメッセージの名前。 */
export const HUMAN_NAME = t("common.you");
export const UNRECEIVED_LABEL = t("chat.unreceived");

/**
 * 送る欄の文字の数: 本体（`normalize_text`）と同じく、CRLF を LF にして前後の空白（スペース・タブ・改行）を
 * 除いたあとの Unicode のコードポイントで数える。
 */
export function countChars(text: string): number {
  const trimmed = text.replace(/\r\n/g, "\n").replace(/^[ \t\n\r]+|[ \t\n\r]+$/g, "");
  return Array.from(trimmed).length;
}

/** 「送信」を押せるか: 除いたあとが空でなく、10000 文字以下。 */
export function canSend(text: string): boolean {
  const n = countChars(text);
  return n > 0 && n <= MAX_TEXT_CHARS;
}

/** 送る欄の右下に出す文字の数。9000 文字以下なら null。 */
export function counterText(text: string): string | null {
  const n = countChars(text);
  return n > COUNT_SHOWN_ABOVE ? `${n} / ${MAX_TEXT_CHARS}` : null;
}

/** ツールチップに出す、ローカルの `YYYY/MM/DD HH:MM:SS`。 */
export function formatDateTime(at: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return (
    `${at.getFullYear()}/${pad(at.getMonth() + 1)}/${pad(at.getDate())} ` +
    `${pad(at.getHours())}:${pad(at.getMinutes())}:${pad(at.getSeconds())}`
  );
}

/** 送り手の名前: 人のメッセージは `あなた`、エージェントのメッセージはエージェントの名前。 */
export function authorName(message: ChatMessage): string {
  return message.author.kind === "human" ? HUMAN_NAME : message.author.name;
}

/** 受け取りの行: `未受け取り` か `受け取り済み HH:MM`。 */
export function receiptText(receivedAt: string | null): string {
  return receivedAt == null
    ? UNRECEIVED_LABEL
    : t("chat.received", { time: formatTime(new Date(receivedAt)) });
}

/**
 * 手がかりの行: `開いていた文書: {名前の並び}（選んでいた文書: {名前}）`。名前は 3 つまで出し、4 つ以上なら
 * `ほか {k} 件` を付ける。開いている文書がなかったときは `開いていた文書: なし`。
 */
export function contextText(message: ChatMessage): string {
  const documents = message.openDocuments ?? [];
  if (documents.length === 0) return t("chat.context.none");
  const names = documents.slice(0, CONTEXT_NAMES).map((d) => d.name);
  const rest = documents.length - CONTEXT_NAMES;
  const joined = names.join(t("common.listSeparator"));
  const list = rest > 0 ? t("chat.context.more", { list: joined, count: rest }) : joined;
  const focused = documents.find((d) => d.documentId === message.focusedDocumentId);
  return (
    t("chat.context.list", { list }) +
    (focused ? t("chat.context.focused", { name: focused.name }) : "")
  );
}

/** メッセージの ID（`msg-{番号}`）の番号。履歴の並び（受け取った順）に使う。 */
export function messageNumber(messageId: string): number {
  const n = Number(messageId.replace(/^msg-/, ""));
  return Number.isFinite(n) ? n : 0;
}
