import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import {
  applyChanges,
  type Change,
  cellAddress,
  cellAt,
  cellStart,
  columnName,
  type Delimiter,
  delimiterForName,
  deleteColumn,
  deleteRow,
  encodeValue,
  insertColumn,
  insertRow,
  parseTable,
  rowAt,
  setCell,
  tableValues,
} from "./table";

/** 本体と同じ読み方・書き方の例（docs/adr/2026-11-28-table-as-text-view.md）。 */
const DIR = join(import.meta.dirname, "../../crates/with-editor-core/tests/fixtures/table");
const cases = <T>(name: string): T[] => JSON.parse(readFileSync(join(DIR, name), "utf8")) as T[];

interface ReadCase {
  name: string;
  delimiter: Delimiter;
  content: string;
  rows: string[][];
  columnCount: number;
  unclosedQuoteLine: number | null;
}

interface WriteCase {
  name: string;
  delimiter: Delimiter;
  content: string;
  op: { type: string; row?: number; column?: number; value?: string; values?: string[] };
  expected: string | null;
}

describe("本体と同じ例", () => {
  it("読み方の例", () => {
    const all = cases<ReadCase>("read.json");
    expect(all.length).toBeGreaterThan(0);
    for (const c of all) {
      const table = parseTable(c.content, c.delimiter);
      expect(tableValues(table), c.name).toEqual(c.rows);
      expect(table.rows.length, c.name).toBe(c.rows.length);
      expect(table.columnCount, c.name).toBe(c.columnCount);
      expect(table.unclosedQuoteLine, c.name).toBe(c.unclosedQuoteLine);
    }
  });

  it("書き方の例", () => {
    const all = cases<WriteCase>("write.json");
    expect(all.length).toBeGreaterThan(0);
    for (const c of all) {
      const table = parseTable(c.content, c.delimiter);
      const { op } = c;
      const run = (): Change[] => {
        switch (op.type) {
          case "setCell":
            return setCell(table, op.row as number, op.column as number, op.value as string);
          case "insertRow":
            return insertRow(table, op.row as number, op.values ?? []);
          case "deleteRow":
            return deleteRow(table, op.row as number);
          case "insertColumn":
            return insertColumn(table, op.column as number, op.values ?? []);
          case "deleteColumn":
            return deleteColumn(table, op.column as number);
          default:
            throw new Error(`${c.name}: 操作 ${op.type}`);
        }
      };
      if (c.expected === null) expect(run, c.name).toThrow();
      else expect(applyChanges(c.content, run()), c.name).toBe(c.expected);
    }
  });
});

describe("encodeValue", () => {
  it("区切り文字・引用符・改行を含む値だけを引用符で囲む", () => {
    expect(encodeValue("abc", ",")).toBe("abc");
    expect(encodeValue("a,b", ",")).toBe('"a,b"');
    expect(encodeValue("a\tb", ",")).toBe("a\tb");
    expect(encodeValue("a\tb", "\t")).toBe('"a\tb"');
    expect(encodeValue('d"e', ",")).toBe('"d""e"');
    expect(encodeValue("a\r\nb", ",")).toBe('"a\nb"');
    expect(encodeValue("a\rb", ",")).toBe('"a\rb"');
    expect(encodeValue(" a ", ",")).toBe(" a ");
    expect(encodeValue("", ",")).toBe("");
  });
});

describe("delimiterForName", () => {
  it("拡張子だけで決め、大文字・小文字は区別しない", () => {
    expect(delimiterForName("a.csv")).toBe(",");
    expect(delimiterForName("A.CSV")).toBe(",");
    expect(delimiterForName("b.Tsv")).toBe("\t");
    for (const name of ["a.md", "a.txt", "csv", ".csv", "a.csv.md"]) {
      expect(delimiterForName(name), name).toBeNull();
    }
  });
});

describe("番地", () => {
  it("列の見出しは A〜Z のあと AA から続く", () => {
    expect(columnName(0)).toBe("A");
    expect(columnName(25)).toBe("Z");
    expect(columnName(26)).toBe("AA");
    expect(columnName(27)).toBe("AB");
    expect(columnName(701)).toBe("ZZ");
    expect(columnName(702)).toBe("AAA");
    expect(cellAddress(9, 26)).toBe("AA10");
  });
});

describe("cellAt", () => {
  const table = parseTable("名前,数\nりんご,3\n", ",");

  it("位置を含むセルを返し、行の終わりの改行はその行の最後のセル", () => {
    expect(cellAt(table, 0)).toEqual({ row: 0, column: 0 });
    expect(cellAt(table, 3)).toEqual({ row: 0, column: 1 });
    // 1 行目の終わりの `\n`。
    expect(cellAt(table, 4)).toEqual({ row: 0, column: 1 });
    expect(cellAt(table, 5)).toEqual({ row: 1, column: 0 });
    expect(cellAt(table, 9)).toEqual({ row: 1, column: 1 });
    // 本文の末尾の `\n` の後ろは足すための行。
    expect(cellAt(table, 11)).toEqual({ row: 2, column: 0 });
  });

  it("改行で終わらない本文の末尾は最後の行", () => {
    const t = parseTable("a\nb", ",");
    expect(rowAt(t, 3)).toBe(1);
    expect(rowAt(parseTable("", ","), 0)).toBe(0);
  });

  it("セルの始まりは足りない列なら行の末尾、足すための行なら本文の末尾", () => {
    expect(cellStart(table, { row: 1, column: 1 })).toBe(9);
    expect(cellStart(table, { row: 1, column: 2 })).toBe(10);
    expect(cellStart(table, { row: 2, column: 0 })).toBe(11);
  });
});
