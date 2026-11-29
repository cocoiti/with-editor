/**
 * `Y.Text` の変更（`Y.YTextEvent` の `delta`）で、変更の前の本文の位置が変更の後のどこになるかを求める。
 * 表で表示しているときに、ほかの変更のあとも同じ行（同じレコード）を選び続けるのに使う（docs/spec/table.md の「同時の変更」）。
 */

/** `Y.YTextEvent` の `delta` の 1 つ。 */
export interface DeltaOp {
  insert?: unknown;
  retain?: number;
  delete?: number;
}

const insertLength = (insert: unknown) => (typeof insert === "string" ? insert.length : 1);

/**
 * 変更の前の位置 `pos` の、変更の後の位置。ちょうど `pos` に入った文字は、`assoc` が正なら `pos` の前に
 * （位置は後ろへずれる）、負なら後ろに置く。消された範囲の中の位置は、消された所にする。
 */
export function mapPosition(delta: readonly DeltaOp[], pos: number, assoc: 1 | -1 = 1): number {
  let oldIndex = 0;
  let newIndex = 0;
  for (const op of delta) {
    if (op.retain !== undefined) {
      if (pos < oldIndex + op.retain) return newIndex + (pos - oldIndex);
      oldIndex += op.retain;
      newIndex += op.retain;
    } else if (op.insert !== undefined) {
      if (oldIndex === pos && assoc < 0) return newIndex;
      newIndex += insertLength(op.insert);
    } else if (op.delete !== undefined) {
      if (pos < oldIndex + op.delete) return newIndex;
      oldIndex += op.delete;
    }
  }
  return newIndex + (pos - oldIndex);
}

/** 変更の前の範囲 `from..to` の文字が、すべて消されたか。空の範囲は消されない。 */
export function rangeDeleted(delta: readonly DeltaOp[], from: number, to: number): boolean {
  if (to <= from) return false;
  let oldIndex = 0;
  let deleted = 0;
  for (const op of delta) {
    if (oldIndex >= to) break;
    if (op.retain !== undefined) oldIndex += op.retain;
    else if (op.delete !== undefined) {
      deleted += Math.max(0, Math.min(to, oldIndex + op.delete) - Math.max(from, oldIndex));
      oldIndex += op.delete;
    }
  }
  return deleted === to - from;
}

/** 変更の後の本文で、変わった範囲の始まり。何も変わっていなければ `null`。 */
export function firstChange(delta: readonly DeltaOp[]): number | null {
  let index = 0;
  for (const op of delta) {
    if (op.retain !== undefined) index += op.retain;
    else return index;
  }
  return null;
}
