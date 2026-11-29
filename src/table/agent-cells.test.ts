import { describe, expect, it } from "vitest";
import { cursorCell, editsOnCell } from "./agent-cells";
import { parseTable } from "./table";

describe("editsOnCell", () => {
  const span = (from: number, to: number, order: number) => ({ edit: order, from, to, order });

  it("セルのテキストの範囲と 1 文字でも重なる編集を古い順に返す", () => {
    const spans = [span(3, 6, 1), span(0, 2, 0), span(6, 8, 2)];
    expect(editsOnCell(spans, 5, 7).map((s) => s.edit)).toEqual([1, 2]);
    expect(editsOnCell(spans, 2, 3)).toEqual([]);
  });

  it("テキストが空のセルは、位置が範囲の中（始まりを含み、終わりを含まない）にあればかかる", () => {
    const spans = [span(3, 6, 0)];
    expect(editsOnCell(spans, 3, 3)).toHaveLength(1);
    expect(editsOnCell(spans, 5, 5)).toHaveLength(1);
    expect(editsOnCell(spans, 6, 6)).toEqual([]);
  });

  it("消しただけの編集（範囲が 1 点）はかからない", () => {
    expect(editsOnCell([span(4, 4, 0)], 4, 4)).toEqual([]);
    expect(editsOnCell([span(4, 4, 0)], 3, 5)).toEqual([]);
  });
});

describe("cursorCell", () => {
  const table = parseTable("名前,数\nりんご,3\n", ",");

  it("位置を含むセル。行の終わりの `\\n` の位置はその行の最後のセル", () => {
    expect(cursorCell(table, 0)).toEqual({ row: 0, column: 0 });
    expect(cursorCell(table, 3)).toEqual({ row: 0, column: 1 });
    expect(cursorCell(table, 4)).toEqual({ row: 0, column: 1 });
    expect(cursorCell(table, 8)).toEqual({ row: 1, column: 0 });
  });

  it("本文の末尾（最後の `\\n` の後ろ）は最後の行の最後のセル、空の文書は A1", () => {
    expect(cursorCell(table, table.length)).toEqual({ row: 1, column: 1 });
    expect(cursorCell(parseTable("a,b,c\nd\n", ","), 8)).toEqual({ row: 1, column: 0 });
    expect(cursorCell(parseTable("", ","), 0)).toEqual({ row: 0, column: 0 });
  });
});
