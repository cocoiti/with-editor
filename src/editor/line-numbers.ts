import type { Extension } from "@codemirror/state";
import { lineNumbers } from "@codemirror/view";

/**
 * 行番号に出す文字。改行で区切った行ごとに 1 から数え、末尾が改行で終わる文書の最後の空の行にも出す
 * （docs/spec/editor.md の「表示」。下端の欄の `行 {n}` と同じ数え方）。空の文書は 1 行目に `1` を出す。
 */
export function formatLineNumber(lineNo: number): string {
  return String(lineNo);
}

/** 左の行番号。 */
export function editorLineNumbers(): Extension {
  return lineNumbers({ formatNumber: formatLineNumber });
}
