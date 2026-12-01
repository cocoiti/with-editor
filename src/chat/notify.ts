import type { EditorState } from "@codemirror/state";
import type { ChatMessage, ChatSelection } from "./backend";
import { MAX_TEXT_CHARS } from "./format";
import { t } from "../i18n";

/** 「エージェントに知らせる」を欄を隠しているときに押したら出す通知（docs/spec/chat.md の「エージェントに知らせる」）。 */
export const NOTIFIED_MESSAGE = t("chat.notify.done");
/** 通知を出す時間（ms。docs/spec/app.md の「通知」）。 */
export const NOTIFY_NOTICE_MS = 3000;

/** 本体がエラーを返したときの通知: `知らせられませんでした: {理由}`。 */
export function notifyFailedMessage(reason: unknown): string {
  const text = reason instanceof Error ? reason.message : String(reason);
  return t("chat.notify.failed", { reason: text });
}

/** `text` の Unicode のコードポイントの数。 */
function codePoints(text: string): number {
  let n = 0;
  for (let i = 0; i < text.length; i++, n++) {
    const unit = text.charCodeAt(i);
    // サロゲートペアは 1 つに数える。
    if (unit >= 0xd800 && unit <= 0xdbff) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) i++;
    }
  }
  return n;
}

/**
 * エディタの主の選択範囲を、本文なしのメッセージの `selection`（docs/spec/chat.md の「選んでいる範囲」）にする。
 * 範囲が空（カーソルだけ）なら null。行は 1 から、列はその行の先頭からの Unicode のコードポイントの数で 1 から数え、
 * 後ろから前へ選んだときも前の端を `start` にする。範囲の文字が 10000 文字を超えるときは `text` を null にする。
 */
export function selectionOf(state: EditorState): ChatSelection | null {
  const { from, to } = state.selection.main;
  if (from === to) return null;
  const position = (pos: number) => {
    const line = state.doc.lineAt(pos);
    return { line: line.number, column: codePoints(line.text.slice(0, pos - line.from)) + 1 };
  };
  const start = position(from);
  const end = position(to);
  // コードポイントは UTF-16 の 1〜2 単位なので、長さだけで決まるときは文字を切り出さない。
  const units = to - from;
  let text: string | null = null;
  if (units <= MAX_TEXT_CHARS) text = state.sliceDoc(from, to);
  else if (units <= MAX_TEXT_CHARS * 2) {
    const slice = state.sliceDoc(from, to);
    text = codePoints(slice) <= MAX_TEXT_CHARS ? slice : null;
  }
  return {
    startLine: start.line,
    startColumn: start.column,
    endLine: end.line,
    endColumn: end.column,
    text,
  };
}

/** 本文なしのメッセージ（「エージェントに知らせる」で送った、`text` が空の人のメッセージ）か。 */
export function isNotification(message: ChatMessage): boolean {
  return message.author.kind === "human" && message.text === "";
}

/**
 * 履歴に本文の代わりに出す文: `知らせました: {名前}` に、範囲があれば `（{n} 行目を選択）` か
 * `（{start}〜{end} 行目を選択）` を付ける（docs/spec/chat.md の「履歴」）。
 */
export function notifiedText(message: ChatMessage): string {
  const name =
    message.openDocuments?.find((d) => d.documentId === message.focusedDocumentId)?.name ??
    message.focusedDocumentId ??
    "";
  const selection = message.selection;
  const range =
    selection == null
      ? ""
      : selection.startLine === selection.endLine
        ? t("chat.notify.line", { line: selection.startLine })
        : t("chat.notify.lines", { start: selection.startLine, end: selection.endLine });
  return t("chat.notify.text", { name }) + range;
}

/**
 * Cmd+Shift+Enter（メニューの「エージェントに知らせる」のキー）か。入力欄はこのキーを自分の操作（送る・付ける・確定）
 * にせず、メニューに任せる。
 */
export function isNotifyAgentKey(
  event: Pick<KeyboardEvent, "metaKey" | "ctrlKey" | "altKey" | "shiftKey" | "key">,
): boolean {
  return (
    event.key === "Enter" && event.metaKey && event.shiftKey && !event.ctrlKey && !event.altKey
  );
}
