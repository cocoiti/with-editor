import { type CellPosition, cellAt, type Table } from "./table";

/**
 * 表で表示しているときの、エージェントの編集の強調とカーソルのセル（docs/spec/table.md の「エージェントの編集の
 * 見え方（表）」）。位置は本文の位置（`Y.Text` の位置）。
 */

/** 強調する編集の範囲。`order` が大きいほど新しい。 */
export interface EditSpan<E> {
  edit: E;
  from: number;
  to: number;
  order: number;
}

/**
 * セルのテキストの範囲 `start..end` にかかる編集。範囲が 1 文字でも重なるか、テキストが空のセルならその位置が範囲の
 * 中（始まりを含み、終わりを含まない）にあるもの。消しただけの編集（範囲が 1 点）はかからない。古い順。
 */
export function editsOnCell<E>(
  spans: readonly EditSpan<E>[],
  start: number,
  end: number,
): EditSpan<E>[] {
  return spans
    .filter(({ from, to }) => {
      if (from >= to) return false;
      if (start === end) return from <= start && start < to;
      return start < to && from < end;
    })
    .sort((a, b) => a.order - b.order);
}

/**
 * エージェントのカーソルの位置 `pos` を含むセル。行の終わりの `\n` の位置はその行の最後のセル、本文の末尾（最後の
 * `\n` の後ろ）は最後の行の最後のセル、空の文書は A1。
 */
export function cursorCell(table: Table, pos: number): CellPosition {
  const rows = table.rows;
  if (rows.length === 0) return { row: 0, column: 0 };
  const cell = cellAt(table, Math.min(Math.max(pos, 0), table.length));
  if (cell.row < rows.length) return cell;
  const last = rows.length - 1;
  return { row: last, column: rows[last].cells.length - 1 };
}
