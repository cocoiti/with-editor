import type { EditorView } from "@codemirror/view";

/**
 * プレビューに描いたブロックの要素の、文書の中の元の行の範囲 [start, end)（0 から）と、欄の中身の先頭からの
 * 上端・下端の位置（px）。
 */
export interface BlockPosition {
  start: number;
  end: number;
  top: number;
  bottom: number;
}

/** 文書の行の数と、欄の中身の高さ（px）。要素のない先頭と末尾の端にする。 */
export interface Extent {
  lines: number;
  height: number;
}

/** 補間の端の点（行番号と位置）。 */
interface Point {
  line: number;
  pos: number;
}

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));

/** `value` を `from`〜`to` の中の割合にし、`fromOut`〜`toOut` の同じ割合のところを返す（範囲の外は端にする）。 */
const interpolate = (value: number, from: number, to: number, fromOut: number, toOut: number) =>
  to > from
    ? fromOut + ((clamp(value, from, to) - from) / (to - from)) * (toOut - fromOut)
    : fromOut;

/**
 * `contains` を満たす要素のうちいちばん内側のもの（範囲の行数がいちばん少ないもの。同じなら後ろ（内側）のもの）を
 * 端にし、その中で `contains` を満たさない要素から、前と後ろのいちばん近い端を選ぶ。含む要素がなければ、
 * 文書の先頭（0 行・位置 0）と末尾（行の数・中身の高さ）の間で選ぶ。
 */
function bounds(
  blocks: readonly BlockPosition[],
  extent: Extent,
  contains: (b: BlockPosition) => boolean,
  isBefore: (b: BlockPosition) => boolean,
  isAfter: (b: BlockPosition) => boolean,
): { lower: Point; upper: Point } {
  let container: BlockPosition | null = null;
  for (const b of blocks) {
    if (b.end <= b.start || !contains(b)) continue;
    if (!container || b.end - b.start <= container.end - container.start) container = b;
  }
  let lower: Point = container
    ? { line: container.start, pos: container.top }
    : { line: 0, pos: 0 };
  let upper: Point = container
    ? { line: container.end, pos: container.bottom }
    : { line: extent.lines, pos: extent.height };
  const minLine = lower.line;
  const maxLine = upper.line;
  for (const b of blocks) {
    if (b === container || b.end <= b.start || contains(b)) continue;
    if (b.start < minLine || b.end > maxLine) continue;
    if (isBefore(b)) {
      // 同じ行で終わる要素が重なっていれば、外側（下端がいちばん下）のもの。
      if (b.end > lower.line || (b.end === lower.line && b.bottom > lower.pos)) {
        lower = { line: b.end, pos: b.bottom };
      }
    } else if (isAfter(b)) {
      // 同じ行で始まる要素が重なっていれば、外側（上端がいちばん上）のもの。
      if (b.start < upper.line || (b.start === upper.line && b.top < upper.pos)) {
        upper = { line: b.start, pos: b.top };
      }
    }
  }
  return { lower, upper };
}

/**
 * 小数の行番号 `line` に当たる、欄の中身の先頭からの位置（docs/spec/preview.md の「行の対応」）。
 * その行を範囲に含む要素があれば要素の中を、なければ前の要素の下端と次の要素の上端の間を、行番号で線形に補間する。
 */
export function positionForLine(
  blocks: readonly BlockPosition[],
  line: number,
  extent: Extent,
): number {
  const { lower, upper } = bounds(
    blocks,
    extent,
    (b) => b.start <= line && line < b.end,
    (b) => b.end <= line,
    (b) => b.start > line,
  );
  return interpolate(line, lower.line, upper.line, lower.pos, upper.pos);
}

/** 欄の中身の先頭からの位置 `pos` に当たる小数の行番号。{@link positionForLine} の逆。 */
export function lineForPosition(
  blocks: readonly BlockPosition[],
  pos: number,
  extent: Extent,
): number {
  const { lower, upper } = bounds(
    blocks,
    extent,
    (b) => b.top <= pos && pos < b.bottom,
    (b) => b.bottom <= pos,
    (b) => b.top > pos,
  );
  return interpolate(pos, lower.pos, upper.pos, lower.line, upper.line);
}

/** スクロールできる要素が先頭にあるか。 */
export const atStart = (el: Element) => el.scrollTop <= 0;
/** スクロールできる要素が末尾まで動いているか（先頭にいない場合だけ）。 */
export const atEnd = (el: Element) =>
  el.scrollTop > 0 && el.scrollTop >= el.scrollHeight - el.clientHeight - 1;

/** エディタのスクロールのうち、連動で使う部分。 */
export interface EditorScroller {
  /** スクロールの知らせ（`scroll`）を出し、スクロールの位置を持つ要素。 */
  readonly element: HTMLElement;
  /** 上端の小数の行番号（0 から）。 */
  topLine(): number;
  /** 小数の行番号 `line` を上端にする。スクロールの位置だけを動かし、カーソルと選択範囲は動かさない。 */
  scrollToLine(line: number): void;
}

/**
 * CodeMirror のエディタの {@link EditorScroller}。行の高さは CodeMirror の高さの表から求め、折り返した行は
 * 折り返した見た目の行を合わせた 1 行の高さの中の割合で数える。
 */
export function editorScroller(view: EditorView): EditorScroller {
  /** スクロールの欄の上端の、文書の先頭の行の上端からの高さ。 */
  const heightAtTop = () => view.scrollDOM.getBoundingClientRect().top - view.documentTop;
  return {
    element: view.scrollDOM,
    topLine() {
      const height = heightAtTop();
      const block = view.lineBlockAtHeight(height);
      const line = view.state.doc.lineAt(block.from).number - 1;
      return line + (block.height > 0 ? clamp((height - block.top) / block.height, 0, 1) : 0);
    },
    scrollToLine(line) {
      const doc = view.state.doc;
      const index = clamp(Math.floor(line), 0, doc.lines - 1);
      const block = view.lineBlockAt(doc.line(index + 1).from);
      const target = block.top + clamp(line - index, 0, 1) * block.height;
      view.scrollDOM.scrollTop += target - heightAtTop();
    },
  };
}

/**
 * 連動で動かした側のスクロールの知らせを、連動のもとにしない（動かし返さない）ための見張り。
 * 動かした要素は、次の描画のフレームが終わるまでと、そのあとも動かした位置のままの知らせを見送る。
 */
export interface EchoGuard {
  /** 連動で `el` のスクロールの位置を変えた。 */
  mark(el: Element): void;
  /** `el` のスクロールの知らせが、連動で動かしたことによるものか。 */
  isEcho(el: Element): boolean;
}

export function createEchoGuard(
  requestFrame: (callback: () => void) => unknown = (callback) => requestAnimationFrame(callback),
): EchoGuard {
  const state = new Map<Element, { top: number; locked: boolean }>();
  return {
    mark(el) {
      const entry = { top: el.scrollTop, locked: true };
      state.set(el, entry);
      requestFrame(() => {
        entry.locked = false;
      });
    },
    isEcho(el) {
      const entry = state.get(el);
      if (!entry) return false;
      if (entry.locked || Math.abs(el.scrollTop - entry.top) < 1) return true;
      state.delete(el);
      return false;
    },
  };
}

/**
 * 連動で動かしたエディタを、測り直しが落ち着くまで動かした先に留める見張り。CodeMirror は、見積もりの高さで
 * スクロールしたあとの描画のフレームで行の高さを測り直し、スクロールの位置を自分で直す。その直しの知らせを
 * 連動のもとにすると、もう一方を動かし返してしまう。見張っている間のスクロールの知らせは連動のもとにせず、
 * 動かした先（`apply`）に動かし直す。スクロールの位置が続けて `stableFrames` フレームの間変わらなくなるか、
 * `maxFrames` フレームたつか、人がその要素を操作（ホイール・ポインタ・キー・タッチ）したら見張りをやめる。
 */
export interface Follower {
  /** 連動で動かした。`apply` は動かした先に動かし直す（同じ位置なら何もしない）。 */
  start(apply: () => void): void;
  /** スクロールの知らせ。見張っている間なら動かした先に動かし直し、true を返す（連動のもとにしない）。 */
  onScroll(): boolean;
  /** 見張りをやめる。 */
  stop(): void;
  readonly active: boolean;
  /** 人の操作の知らせを外す。 */
  dispose(): void;
}

const USER_INPUT_EVENTS = ["wheel", "pointerdown", "keydown", "touchstart"] as const;

export function createFollower(
  el: HTMLElement,
  requestFrame: (callback: () => void) => unknown = (callback) => requestAnimationFrame(callback),
  { stableFrames = 3, maxFrames = 60 }: { stableFrames?: number; maxFrames?: number } = {},
): Follower {
  let current: { apply: () => void; last: number; quiet: number; frames: number } | null = null;
  const tick = (entry: NonNullable<typeof current>) => {
    if (current !== entry) return;
    const top = el.scrollTop;
    entry.quiet = Math.abs(top - entry.last) < 1 ? entry.quiet + 1 : 0;
    entry.last = top;
    entry.frames++;
    if (entry.quiet >= stableFrames || entry.frames >= maxFrames) current = null;
    else requestFrame(() => tick(entry));
  };
  const stop = () => {
    current = null;
  };
  for (const type of USER_INPUT_EVENTS) el.addEventListener(type, stop, { passive: true });
  return {
    start(apply) {
      const entry = { apply, last: el.scrollTop, quiet: 0, frames: 0 };
      current = entry;
      requestFrame(() => tick(entry));
    },
    onScroll() {
      if (!current) return false;
      current.apply();
      return true;
    },
    stop,
    get active() {
      return current !== null;
    },
    dispose() {
      stop();
      for (const type of USER_INPUT_EVENTS) el.removeEventListener(type, stop);
    },
  };
}
