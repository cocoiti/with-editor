import { Text } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import {
  cellLabel,
  codePointCount,
  createCursorStatus,
  createLineEndingStatus,
  cursorLabel,
} from "./cursor-status";

const doc = (content: string) => Text.of(content.split("\n"));

describe("codePointCount", () => {
  it("サロゲートペアを 1 文字に、ほかは UTF-16 の 1 単位を 1 文字に数える", () => {
    expect(codePointCount("")).toBe(0);
    expect(codePointCount("abc")).toBe(3);
    expect(codePointCount("\t😀x")).toBe(3);
    expect(codePointCount("😀😀")).toBe(2);
    // 対にならないサロゲートも 1 文字。
    expect(codePointCount("\ud83d")).toBe(1);
    expect(codePointCount("\ud83da")).toBe(2);
  });
});

describe("cursorLabel", () => {
  it("行は 1 から、列は行の始まりからの文字の数に 1 を足す（APP-089）", () => {
    const text = doc("一\n二三\n");
    expect(cursorLabel(text, 4, 4)).toBe("行 2、列 3");
    expect(cursorLabel(text, 0, 0)).toBe("行 1、列 1");
    // 末尾の改行のあとの空の行。
    expect(cursorLabel(text, 5, 5)).toBe("行 3、列 1");
  });

  it("タブと絵文字も 1 文字に数える（APP-091）", () => {
    const text = doc("\t😀x");
    expect(cursorLabel(text, text.length, text.length)).toBe("行 1、列 4");
  });

  it("選択が空でなければ選択の終わりの位置と、改行も 1 文字に数えた選択の文字の数を出す（APP-091）", () => {
    const text = doc("あいう\nえお");
    expect(cursorLabel(text, 0, text.length)).toBe("行 2、列 3（6 文字を選択）");
    // 後ろから選んだときは、選択の終わり（head）の位置。
    expect(cursorLabel(text, text.length, 0)).toBe("行 1、列 1（6 文字を選択）");
  });
});

describe("下端の欄の要素", () => {
  it("行と列の要素はふつうの文字で、null なら隠す", () => {
    const status = createCursorStatus();
    expect(status.element.tagName).toBe("SPAN");
    expect(status.element.getAttribute("role")).toBeNull();
    expect(status.element.textContent).toBe("行 1、列 1");
    status.set(cellLabel("B2"));
    expect(status.element.textContent).toBe("セル B2");
    status.set(null);
    expect(status.element.hidden).toBe(true);
    status.set("行 2、列 1");
    expect(status.element.hidden).toBe(false);
    expect(status.element.textContent).toBe("行 2、列 1");
  });

  it("改行コードの要素は LF か CRLF を出し、分からなければ LF", () => {
    const status = createLineEndingStatus();
    expect(status.element.getAttribute("role")).toBeNull();
    expect(status.element.textContent).toBe("LF");
    status.set("CRLF");
    expect(status.element.textContent).toBe("CRLF");
    status.set(undefined);
    expect(status.element.textContent).toBe("LF");
  });
});
