/**
 * 表の文書（docs/spec/table.md）の、テキストから表をどう読むか・表を変える操作をテキストにどう書くか。
 * 本体の `crates/with-editor-core/src/table.rs` と同じ規則を画面の側にも書き、同じ例
 * （`crates/with-editor-core/tests/fixtures/table/`）で確かめる（docs/adr/2026-11-30-table-as-text-view.md）。
 * 位置は本文（LF の文字列）の UTF-16 のオフセット（`Y.Text` の位置と同じ）。
 */

/** 区切り文字。`.csv` は `,`、`.tsv` はタブ。 */
export type Delimiter = "," | "\t";

/** ファイル名の拡張子（大文字・小文字は区別しない）から区切り文字を決める。表の文書でなければ `null`。 */
export function delimiterForName(name: string): Delimiter | null {
  const match = /\.([^./\\]+)$/.exec(name);
  // `.csv` のように拡張子だけの名前は、拡張子のないファイル（本体の `Path::extension` と同じ）。
  if (!match || match.index === 0 || /[/\\]$/.test(name.slice(0, match.index))) return null;
  const extension = match[1].toLowerCase();
  if (extension === "csv") return ",";
  if (extension === "tsv") return "\t";
  return null;
}

/** 1 つのセル。 */
export interface Cell {
  /** セルのテキスト（引用符を含む）の始まり。 */
  readonly start: number;
  /** セルのテキストの終わり（含まない）。区切り文字か行の終わりの `\n` の手前。 */
  readonly end: number;
  /** セルの値（引用符を外し、`""` を `"` にしたもの）。 */
  readonly value: string;
}

/** 表の 1 つの行。セルは 1 つ以上ある。 */
export interface Row {
  /** 行のテキストの始まり。 */
  readonly start: number;
  /** 行のテキストの終わり（含まない）。行の終わりの `\n` の位置か、本文の末尾。 */
  readonly end: number;
  /** 次の行の始まり。最後の行で本文が `\n` で終わらなければ `end` と同じ。 */
  readonly next: number;
  readonly cells: readonly Cell[];
}

/** テキストから読んだ表。 */
export interface Table {
  readonly delimiter: Delimiter;
  readonly rows: readonly Row[];
  /** いちばんセルの多い行のセルの数。0 行の表は 0。 */
  readonly columnCount: number;
  /** 閉じない引用符の開きの `"` があるテキストの行番号（1 から）。形が正しい表では `null`。 */
  readonly unclosedQuoteLine: number | null;
  /** 本文の長さ。 */
  readonly length: number;
}

/** 本文の `start..end` を `insert` に置き換える変更。1 回の操作の変更は重ならず、位置の順に並ぶ。 */
export interface Change {
  start: number;
  end: number;
  insert: string;
}

/** 表の操作ができない（行・列の番号が範囲の外、列がすべて消える）。 */
export class TableError extends Error {}

const countNewlines = (text: string, end: number) => {
  let count = 0;
  for (let i = text.indexOf("\n"); i >= 0 && i < end; i = text.indexOf("\n", i + 1)) count += 1;
  return count;
};

/** 本文を `delimiter` で表として読む（docs/spec/table.md の「表の読み方」）。閉じない引用符もエラーにしない。 */
export function parseTable(content: string, delimiter: Delimiter): Table {
  const length = content.length;
  const rows: Row[] = [];
  let unclosedQuoteLine: number | null = null;
  let pos = 0;
  while (pos < length) {
    const rowStart = pos;
    const cells: Cell[] = [];
    for (;;) {
      const cellStart = pos;
      let value = "";
      if (content[pos] === '"') {
        pos += 1;
        for (;;) {
          const quote = content.indexOf('"', pos);
          if (quote < 0) {
            value += content.slice(pos);
            pos = length;
            unclosedQuoteLine = 1 + countNewlines(content, cellStart);
            break;
          }
          value += content.slice(pos, quote);
          if (content[quote + 1] === '"') {
            value += '"';
            pos = quote + 2;
          } else {
            pos = quote + 1;
            break;
          }
        }
      }
      // 引用符付きでないセル、または閉じの `"` の後ろ（寛容に読む）。
      let stop = pos;
      while (stop < length && content[stop] !== delimiter && content[stop] !== "\n") stop += 1;
      value += content.slice(pos, stop);
      pos = stop;
      cells.push({ start: cellStart, end: pos, value });
      if (content[pos] === delimiter) {
        pos += 1;
        continue;
      }
      break;
    }
    const rowEnd = pos;
    // 引用符の外の `\n`。
    if (pos < length) pos += 1;
    rows.push({ start: rowStart, end: rowEnd, next: pos, cells });
  }
  const columnCount = rows.reduce((max, row) => Math.max(max, row.cells.length), 0);
  return { delimiter, rows, columnCount, unclosedQuoteLine, length };
}

/** 各行のセルの値を `columnCount` まで空の値で埋めたもの。 */
export function tableValues(table: Table): string[][] {
  return table.rows.map((row) => {
    const values = row.cells.map((cell) => cell.value);
    while (values.length < table.columnCount) values.push("");
    return values;
  });
}

/**
 * セルの値のテキスト（docs/spec/table.md の「セルの値の書き方」）。値の中の `\r\n` は `\n` にしてから書く。
 * 区切り文字・`"`・`\n`・`\r` のどれかを含むときは `"` で囲み、中の `"` を `""` にする。
 */
export function encodeValue(value: string, delimiter: Delimiter): string {
  const text = value.replaceAll("\r\n", "\n");
  if (text.includes(delimiter) || /["\n\r]/.test(text)) return `"${text.replaceAll('"', '""')}"`;
  return text;
}

const requireRow = (table: Table, row: number): Row => {
  const target = Number.isInteger(row) && row >= 1 ? table.rows[row - 1] : undefined;
  if (!target) throw new TableError(`行 ${row} は範囲の外です（${table.rows.length} 行）`);
  return target;
};

/**
 * 各 `[row, column, value]`（番号はどれも操作の前の表で、1 から）のセルの値を `value` にする変更。
 * 同じセルを 2 回指したときは後のものにする。セルが足りない行は、行の末尾に足りない分の区切り文字を足して書く。
 */
export function setCells(
  table: Table,
  cells: readonly (readonly [number, number, string])[],
): Change[] {
  const byRow = new Map<number, Map<number, string>>();
  for (const [row, column, value] of cells) {
    requireRow(table, row);
    if (!Number.isInteger(column) || column < 1)
      throw new TableError(`列 ${column} は範囲の外です`);
    let columns = byRow.get(row);
    if (!columns) byRow.set(row, (columns = new Map()));
    columns.set(column, value);
  }
  const changes: Change[] = [];
  for (const row of [...byRow.keys()].sort((a, b) => a - b)) {
    const columns = byRow.get(row) as Map<number, string>;
    const target = table.rows[row - 1];
    const count = target.cells.length;
    const sorted = [...columns.keys()].sort((a, b) => a - b);
    for (const column of sorted) {
      if (column > count) break;
      const cell = target.cells[column - 1];
      changes.push({
        start: cell.start,
        end: cell.end,
        insert: encodeValue(columns.get(column) as string, table.delimiter),
      });
    }
    // セルの足りない列: 行の末尾に、いちばん右の列までの区切り文字と値をまとめて足す。
    const last = sorted[sorted.length - 1];
    if (last > count) {
      let insert = "";
      for (let column = count + 1; column <= last; column += 1) {
        insert += table.delimiter;
        const value = columns.get(column);
        if (value !== undefined) insert += encodeValue(value, table.delimiter);
      }
      changes.push({ start: target.end, end: target.end, insert });
    }
  }
  return changes;
}

/** `row` 行目・`column` 列目（どちらも 1 から）のセルの値を `value` にする変更。 */
export function setCell(table: Table, row: number, column: number, value: string): Change[] {
  return setCells(table, [[row, column, value]]);
}

/**
 * 入れた行の最初が `row` 行目（1 から、`rowCount + 1` まで）になるように、`rows` を上から順に入れる変更。
 * 各行は `columnCount` まで（0 行の表では、入れる行のうち最も長い行のセルの数まで）空のセルで埋める。
 */
export function insertRows(
  table: Table,
  row: number,
  rows: readonly (readonly string[])[],
): Change[] {
  const count = table.rows.length;
  if (!Number.isInteger(row) || row < 1 || row > count + 1)
    throw new TableError(`行 ${row} は範囲の外です（${count} 行）`);
  const width = Math.max(table.columnCount, ...rows.map((values) => values.length));
  let text = "";
  for (const values of rows) {
    const cells = values.map((value) => encodeValue(value, table.delimiter));
    while (cells.length < Math.max(width, 1)) cells.push("");
    text += `${cells.join(table.delimiter)}\n`;
  }
  if (row <= count) {
    const at = table.rows[row - 1].start;
    return [{ start: at, end: at, insert: text }];
  }
  // 本文の末尾に入れる。最後の行が `\n` で終わらなければ、前に `\n` を足す。
  const lastRow = table.rows[count - 1];
  if (lastRow && lastRow.next === lastRow.end) text = `\n${text}`;
  return [{ start: table.length, end: table.length, insert: text }];
}

/** 新しい行が `row` 行目になるように、セルの値が `values` の行を入れる変更。 */
export function insertRow(table: Table, row: number, values: readonly string[]): Change[] {
  return insertRows(table, row, [values]);
}

/** `rows`（番号はどれも操作の前の表で、1 から）の行をすべて消す変更。隣り合う行の変更は 1 つにまとめる。 */
export function deleteRows(table: Table, rows: readonly number[]): Change[] {
  for (const row of rows) requireRow(table, row);
  const sorted = [...new Set(rows)].sort((a, b) => a - b);
  const changes: Change[] = [];
  for (const row of sorted) {
    const target = table.rows[row - 1];
    const last = changes[changes.length - 1];
    if (last && last.end === target.start) last.end = target.next;
    else changes.push({ start: target.start, end: target.next, insert: "" });
  }
  // 最後の行で本文が `\n` で終わらない: 消す範囲の前の（残る）行の終わりの `\n` も消す。
  const last = changes[changes.length - 1];
  const lastRow = table.rows[table.rows.length - 1];
  if (last && last.end === table.length && last.start > 0 && lastRow.next === lastRow.end)
    last.start -= 1;
  return changes;
}

/** `row` 行目（1 から）を消す変更。 */
export function deleteRow(table: Table, row: number): Change[] {
  return deleteRows(table, [row]);
}

/**
 * 入れた列の最初が `column` 列目（1 から、`columnCount + 1` まで）になるように、`columns` を左から順に入れる変更。
 * 各列は行ごとの値（上から。足りない行は空の値）。
 */
export function insertColumns(
  table: Table,
  column: number,
  columns: readonly (readonly string[])[],
): Change[] {
  const max = table.columnCount + 1;
  if (!Number.isInteger(column) || column < 1 || column > max)
    throw new TableError(`列 ${column} は範囲の外です（${max} 列まで）`);
  const d = table.delimiter;
  const changes: Change[] = [];
  table.rows.forEach((row, index) => {
    const texts = columns.map((values) => encodeValue(values[index] ?? "", d));
    const cells = row.cells.length;
    if (cells >= column) {
      const at = row.cells[column - 1].start;
      changes.push({ start: at, end: at, insert: texts.map((t) => `${t}${d}`).join("") });
      return;
    }
    // 行の末尾に足す。セルがちょうど column - 1 個の行は空の値も書き、それより少ない行は
    // 空でない値のいちばん右までを書く（すべて空なら触らない）。
    let written = texts.length;
    if (cells !== column - 1) {
      written = 0;
      texts.forEach((t, i) => {
        if (t !== "") written = i + 1;
      });
    }
    if (written === 0) return;
    let insert = d.repeat(column - 1 - cells);
    for (const text of texts.slice(0, written)) insert += d + text;
    changes.push({ start: row.end, end: row.end, insert });
  });
  return changes;
}

/** 新しい列が `column` 列目になるように列を入れる変更。`values` は行ごとの値。 */
export function insertColumn(table: Table, column: number, values: readonly string[]): Change[] {
  return insertColumns(table, column, [values]);
}

/** `columns`（番号はどれも操作の前の表で、1 から）の列をすべて消す変更。列がすべて消えるときは消せない。 */
export function deleteColumns(table: Table, columns: readonly number[]): Change[] {
  for (const column of columns) {
    if (!Number.isInteger(column) || column < 1 || column > table.columnCount)
      throw new TableError(`列 ${column} は範囲の外です（${table.columnCount} 列）`);
  }
  const sorted = [...new Set(columns)].sort((a, b) => a - b);
  if (sorted.length >= table.columnCount) throw new TableError("列がすべて消えるため消せません");
  const changes: Change[] = [];
  const push = (change: Change) => {
    const last = changes[changes.length - 1];
    if (last && last.end === change.start) last.end = change.end;
    else changes.push(change);
  };
  for (const row of table.rows) {
    const cells = row.cells;
    const deleted = sorted.filter((column) => column <= cells.length);
    // 1 列目から続けて消す列は、そのセルのテキストと後ろの区切り文字を消す。
    let prefix = 0;
    while (prefix < deleted.length && deleted[prefix] === prefix + 1) prefix += 1;
    if (prefix > 0) {
      const end = cells[prefix] ? cells[prefix].start : cells[prefix - 1].end;
      push({ start: cells[0].start, end, insert: "" });
    }
    // ほかの列は、そのセルのテキストとその前の区切り文字を消す。
    for (const column of deleted.slice(prefix)) {
      push({ start: cells[column - 2].end, end: cells[column - 1].end, insert: "" });
    }
  }
  return changes;
}

/** `column` 列目（1 から）を消す変更。 */
export function deleteColumn(table: Table, column: number): Change[] {
  return deleteColumns(table, [column]);
}

/** `changes` を `content` に当てた後の本文。 */
export function applyChanges(content: string, changes: readonly Change[]): string {
  let edited = content;
  for (const change of [...changes].reverse()) {
    edited = edited.slice(0, change.start) + change.insert + edited.slice(change.end);
  }
  return edited;
}

/** 列の見出し（0 から数えた列の番号を `A`・`B` … `Z`・`AA` … にしたもの）。 */
export function columnName(index: number): string {
  let name = "";
  for (let n = index + 1; n > 0; n = Math.floor((n - 1) / 26)) {
    name = String.fromCharCode(65 + ((n - 1) % 26)) + name;
  }
  return name;
}

/** セルの番地（0 から数えた行と列）。 */
export function cellAddress(row: number, column: number): string {
  return `${columnName(column)}${row + 1}`;
}

/** 0 から数えた行と列。 */
export interface CellPosition {
  row: number;
  column: number;
}

/** 本文の位置 `pos` を含む行の番号（0 から）。どの行にも入らない（本文の末尾の `\n` の後ろ）なら `rowCount`。 */
export function rowAt(table: Table, pos: number): number {
  const rows = table.rows;
  // 行の始まりから次の行の始まりの手前までが、その行。次の行の始まりが `pos` より後ろの最初の行を探す。
  let low = 0;
  let high = rows.length;
  while (low < high) {
    const mid = (low + high) >> 1;
    if (rows[mid].next <= pos) low = mid + 1;
    else high = mid;
  }
  // 本文が `\n` で終わらないときの本文の末尾は、最後の行。
  const last = rows[rows.length - 1];
  if (low === rows.length && last && last.next === last.end && pos === last.end) return low - 1;
  return low;
}

/**
 * 本文の位置 `pos` を含むセル。行の終わりの `\n` の位置なら、その行の最後のセル。どの行にも入らなければ
 * 足すための行の 1 列目。
 */
export function cellAt(table: Table, pos: number): CellPosition {
  const row = rowAt(table, pos);
  const target = table.rows[row];
  if (!target) return { row: table.rows.length, column: 0 };
  let column = 0;
  while (column + 1 < target.cells.length && target.cells[column + 1].start <= pos) column += 1;
  return { row, column };
}

/** セルのテキストの始まり。足すための行・足りない列のセルは、行の末尾（足すための行は本文の末尾）。 */
export function cellStart(table: Table, { row, column }: CellPosition): number {
  const target = table.rows[row];
  if (!target) return table.length;
  return target.cells[column]?.start ?? target.end;
}

/** セルの値。足すための行・足りない列のセルは空。 */
export function cellValue(table: Table, { row, column }: CellPosition): string {
  return table.rows[row]?.cells[column]?.value ?? "";
}
