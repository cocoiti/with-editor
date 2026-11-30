/**
 * 下端の欄の行と列の要素と改行コードの要素（docs/spec/app.md の「ウィンドウ」）。
 *
 * どちらもボタンにも `role="status"` にもしない、ふつうの文字にする（カーソルが動くたびに読み上げさせないため）。
 */
import type { Text } from "@codemirror/state";
import { t } from "../i18n";

/** 保存するときに書く改行コード（本体の `with_editor_core::document::LineEnding`）。 */
export type LineEnding = "LF" | "CRLF";

/** 文字列の Unicode のコードポイントの数（サロゲートペアを 1 文字に数える）。 */
export function codePointCount(text: string): number {
  let count = text.length;
  for (let i = 0; i < text.length - 1; i += 1) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        count -= 1;
        i += 1;
      }
    }
  }
  return count;
}

/**
 * 選択の終わり `head`（と始まり `anchor`）の行と列の文言。行は 1 から、列は行の始まりからのコードポイントの数に 1 を
 * 足したもの。選択が空でなければ、選択の中のコードポイントの数（改行も 1 文字）を続ける。
 */
export function cursorLabel(doc: Text, anchor: number, head: number): string {
  const line = doc.lineAt(head);
  const column = codePointCount(line.text.slice(0, head - line.from)) + 1;
  const position = t("document.cursor.position", { line: line.number, column });
  if (anchor === head) return position;
  const selected = codePointCount(doc.sliceString(Math.min(anchor, head), Math.max(anchor, head)));
  return t("document.cursor.selected", { position, count: selected });
}

/** 表で表示しているときの、選んでいるセルの番地 `address` の文言。 */
export const cellLabel = (address: string) => t("document.cursor.cell", { address });

/** 下端の欄の 1 つの文字の要素。 */
export interface StatusText {
  readonly element: HTMLElement;
  /** 出す文言。`null` なら要素を隠す。 */
  set(text: string | null): void;
}

function createStatusText(className: string, initial: string | null): StatusText {
  const element = document.createElement("span");
  element.className = className;
  let shown: string | null = null;
  const set = (text: string | null) => {
    if (text === shown) return;
    shown = text;
    element.hidden = text === null;
    element.textContent = text ?? "";
  };
  set(initial);
  return { element, set };
}

/** 下端の欄の行と列の要素を作る（はじめは文書の先頭の `行 1、列 1`）。 */
export const createCursorStatus = (): StatusText =>
  createStatusText("cursor-status", t("document.cursor.position", { line: 1, column: 1 }));

/** 下端の欄の改行コードの要素。 */
export interface LineEndingStatus {
  readonly element: HTMLElement;
  /** 改行コードを出し直す（タブを切り替えたとき・開き直したとき・戻したとき）。分からなければ `LF`。 */
  set(lineEnding: LineEnding | undefined): void;
}

/** 下端の欄の改行コードの要素を作る。 */
export function createLineEndingStatus(): LineEndingStatus {
  const text = createStatusText("line-ending-status", "LF");
  return {
    element: text.element,
    set: (lineEnding) => text.set(lineEnding === "CRLF" ? "CRLF" : "LF"),
  };
}
