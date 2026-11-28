import type { EditorState, Extension } from "@codemirror/state";
import { lineNumbers } from "@codemirror/view";

/**
 * 行番号に出す文字。MCP の `read_document` と同じ数え方にするため、
 * 末尾が改行で終わる文書の最後の空の行には出さない（docs/spec/editor.md の「表示」）。
 * 空の文書は 1 行目に `1` を出す。
 */
export function formatLineNumber(lineNo: number, state: EditorState): string {
  const doc = state.doc;
  if (lineNo > 1 && lineNo === doc.lines && doc.line(lineNo).length === 0) {
    return "";
  }
  return String(lineNo);
}

/** 左の行番号。 */
export function editorLineNumbers(): Extension {
  return lineNumbers({ formatNumber: formatLineNumber });
}
