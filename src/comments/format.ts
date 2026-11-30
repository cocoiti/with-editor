import { formatTime } from "../agent-edits/format";
import { countChars } from "../chat/format";
import type { CommentAuthor } from "./backend";
import { t } from "../i18n";

export { countChars, formatTime };

/** コメントの文の最大の長さ（本体の `MAX_TEXT_CHARS`。Unicode のコードポイント）。 */
export const MAX_TEXT_CHARS = 5000;
/** これを超えたら、入力欄の下に文字の数を出す。 */
export const COUNT_SHOWN_ABOVE = 4500;
/** スレッドの札に出す、範囲の文字の 1 行目の長さ。 */
export const QUOTE_LENGTH = 40;
export const ELLIPSIS = "…";

/** 人のコメントの送り手の名前。 */
export const HUMAN_NAME = t("common.you");

/** 文言（docs/spec/comments.md の「画面」）。 */
export const EMPTY_MESSAGE = t("comments.empty");
export const RANGE_DELETED_MESSAGE = t("comments.rangeDeleted");
export const RANGE_GONE_ERROR = t("comments.rangeGone");
export const NEW_THREAD_LABEL = t("comments.add");
export const SUBMIT_LABEL = t("comments.submit");
export const CANCEL_LABEL = t("common.cancel");
export const REPLY_LABEL = t("comments.reply");
export const RESOLVE_LABEL = t("comments.resolve");
export const REOPEN_LABEL = t("comments.reopen");
export const STATE_OPEN = t("comments.state.open");
export const STATE_RESOLVED = t("comments.state.resolved");

/** 送れなかったときの文（返信・解決・再び開く）。 */
export function sendErrorText(reason: string): string {
  return t("common.sendFailed", { reason });
}

/** 解決済みの見出し。 */
export function resolvedHeading(count: number): string {
  return t("comments.resolvedHeading", { count });
}

/** 付ける・送れるか: 前後の空白を除いたあとが空でなく、5000 文字以下。 */
export function canSubmit(text: string): boolean {
  const n = countChars(text);
  return n > 0 && n <= MAX_TEXT_CHARS;
}

/** 入力欄の下に出す文字の数。4500 文字以下なら null。 */
export function counterText(text: string): string | null {
  const n = countChars(text);
  return n > COUNT_SHOWN_ABOVE ? `${n} / ${MAX_TEXT_CHARS}` : null;
}

/** 範囲の文字の 1 行目を 40 文字まで。超えたら 40 文字の後ろに `…` を付ける（Unicode のコードポイントで数える）。 */
export function quoteLine(text: string): string {
  const [first] = text.split("\n");
  const chars = Array.from(first);
  return chars.length > QUOTE_LENGTH ? chars.slice(0, QUOTE_LENGTH).join("") + ELLIPSIS : first;
}

/** 送り手の名前: 人は `あなた`、エージェントは名前。 */
export function authorName(author: CommentAuthor): string {
  return author.kind === "human" ? HUMAN_NAME : author.name;
}

/** 札の状態の言葉。 */
export function stateLabel(thread: { state: "open" | "resolved" }, deleted: boolean): string {
  if (thread.state === "resolved") return STATE_RESOLVED;
  return deleted ? RANGE_DELETED_MESSAGE : STATE_OPEN;
}

/** 札の読み上げの名前: 範囲の文字の 1 行目・コメントの数・状態。 */
export function cardLabel(
  thread: { quotedText: string; state: "open" | "resolved"; comments: readonly unknown[] },
  deleted: boolean,
): string {
  return t("comments.cardLabel", {
    quote: quoteLine(thread.quotedText),
    count: thread.comments.length,
    state: stateLabel(thread, deleted),
  });
}

/** スレッドの ID（`thread-{番号}`）の番号。作った順に使う。 */
export function threadNumber(threadId: string): number {
  const n = Number(threadId.replace(/^thread-/, ""));
  return Number.isFinite(n) ? n : 0;
}
