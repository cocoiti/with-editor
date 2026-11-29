import { describe, expect, it } from "vitest";
import { afterDelete, contextMenuChanges, contextMenuEntries } from "./context-menu";
import { applyChanges, parseTable } from "./table";

const FRUITS = "名前,数\nりんご,3\n";
const table = parseTable(FRUITS, ",");

describe("contextMenuEntries", () => {
  it("行・列には挿入の 2 つと削除、足すための行・列には挿入の 2 つだけ", () => {
    expect(contextMenuEntries(table, { kind: "row", index: 0 }).map((e) => e.action)).toEqual([
      "insert-row-above",
      "insert-row-below",
      "delete-row",
    ]);
    expect(contextMenuEntries(table, { kind: "row", index: 2 }).map((e) => e.action)).toEqual([
      "insert-row-above",
      "insert-row-below",
    ]);
    expect(contextMenuEntries(table, { kind: "column", index: 1 }).map((e) => e.action)).toEqual([
      "insert-column-left",
      "insert-column-right",
      "delete-column",
    ]);
    expect(contextMenuEntries(table, { kind: "column", index: 2 }).map((e) => e.action)).toEqual([
      "insert-column-left",
      "insert-column-right",
    ]);
  });

  it("1 列の表の「列を削除」と、空の文書のすべての項目は押せない", () => {
    const one = parseTable("a\nb\n", ",");
    expect(contextMenuEntries(one, { kind: "column", index: 0 }).map((e) => e.enabled)).toEqual([
      true,
      true,
      false,
    ]);
    const empty = parseTable("", ",");
    for (const kind of ["row", "column"] as const) {
      expect(contextMenuEntries(empty, { kind, index: 0 }).every((e) => !e.enabled)).toBe(true);
    }
  });
});

describe("contextMenuChanges", () => {
  const run = (
    target: Parameters<typeof contextMenuChanges>[1],
    action: Parameters<typeof contextMenuChanges>[2],
    source = table,
    content = FRUITS,
  ) => {
    const result = contextMenuChanges(source, target, action)!;
    return { text: applyChanges(content, result.changes), index: result.index };
  };

  it("行を入れる・消す（TABLE-031・TABLE-034・TABLE-035）", () => {
    expect(run({ kind: "row", index: 0 }, "insert-row-below")).toEqual({
      text: "名前,数\n,\nりんご,3\n",
      index: 1,
    });
    expect(run({ kind: "row", index: 0 }, "insert-row-above")).toEqual({
      text: ",\n名前,数\nりんご,3\n",
      index: 0,
    });
    for (const action of ["insert-row-above", "insert-row-below"] as const) {
      expect(run({ kind: "row", index: 2 }, action)).toEqual({
        text: "名前,数\nりんご,3\n,\n",
        index: 2,
      });
    }
    expect(run({ kind: "row", index: 1 }, "delete-row").text).toBe("名前,数\n");
  });

  it("列を入れる・消す（TABLE-032・TABLE-033・TABLE-034）", () => {
    expect(run({ kind: "column", index: 0 }, "insert-column-right")).toEqual({
      text: "名前,,数\nりんご,,3\n",
      index: 1,
    });
    expect(run({ kind: "column", index: 0 }, "insert-column-left")).toEqual({
      text: ",名前,数\n,りんご,3\n",
      index: 0,
    });
    for (const action of ["insert-column-left", "insert-column-right"] as const) {
      expect(run({ kind: "column", index: 2 }, action)).toEqual({
        text: "名前,数,\nりんご,3,\n",
        index: 2,
      });
    }
    expect(run({ kind: "column", index: 0 }, "delete-column").text).toBe("数\n3\n");
  });

  it("本文が `\\n` で終わらない表の末尾に行を入れ、最後の行を消す", () => {
    const source = parseTable("a,b\nc,d", ",");
    expect(run({ kind: "row", index: 2 }, "insert-row-below", source, "a,b\nc,d").text).toBe(
      "a,b\nc,d\n,\n",
    );
    expect(run({ kind: "row", index: 1 }, "delete-row", source, "a,b\nc,d").text).toBe("a,b");
  });

  it("押せない項目・出さない項目は null", () => {
    const one = parseTable("a\nb\n", ",");
    expect(contextMenuChanges(one, { kind: "column", index: 0 }, "delete-column")).toBeNull();
    expect(contextMenuChanges(table, { kind: "row", index: 2 }, "delete-row")).toBeNull();
    expect(contextMenuChanges(table, { kind: "column", index: 2 }, "delete-column")).toBeNull();
    const empty = parseTable("", ",");
    expect(contextMenuChanges(empty, { kind: "row", index: 0 }, "insert-row-above")).toBeNull();
  });
});

describe("afterDelete", () => {
  it("同じ番号、なくなったら 1 つ前、0 になったら 0", () => {
    expect(afterDelete(1, 3)).toBe(1);
    expect(afterDelete(2, 2)).toBe(1);
    expect(afterDelete(0, 0)).toBe(0);
  });
});
