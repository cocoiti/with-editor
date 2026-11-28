import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { formatLineNumber } from "./line-numbers";

function shownNumbers(doc: string): string[] {
  const state = EditorState.create({ doc });
  return Array.from({ length: state.doc.lines }, (_, i) => formatLineNumber(i + 1, state)).filter(
    (label) => label !== "",
  );
}

describe("formatLineNumber", () => {
  it("末尾が改行で終わる文書では、最後の空の行に行番号を出さない", () => {
    expect(shownNumbers("一\n二\n三\n")).toEqual(["1", "2", "3"]);
  });

  it("末尾が改行で終わらない文書では、すべての行に行番号を出す", () => {
    expect(shownNumbers("一\n二\n三")).toEqual(["1", "2", "3"]);
  });

  it("空の文書では 1 行目に 1 を出す", () => {
    expect(shownNumbers("")).toEqual(["1"]);
  });

  it("改行だけの文書では 1 行目だけに出す", () => {
    expect(shownNumbers("\n")).toEqual(["1"]);
  });

  it("途中の空の行には行番号を出す", () => {
    expect(shownNumbers("一\n\n三")).toEqual(["1", "2", "3"]);
  });

  it("文書の行数より大きい番号（行番号の幅の見積もり）でも番号を返す", () => {
    const state = EditorState.create({ doc: "一\n" });
    expect(formatLineNumber(9, state)).toBe("9");
  });
});
