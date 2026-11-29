import type * as Y from "yjs";
import { type DeltaOp, firstChange, mapPosition, rangeDeleted } from "./delta";
import {
  type CellPosition,
  type Change,
  cellAddress,
  cellAt,
  cellStart,
  cellValue,
  columnName,
  type Delimiter,
  insertRow,
  parseTable,
  setCell,
  type Table,
} from "./table";

/** 表の大きさ（docs/spec/table.md の「表の表示」）。 */
export const HEADER_HEIGHT = 24;
export const ROW_HEADER_WIDTH = 48;
export const ROW_HEIGHT = 28;
export const DEFAULT_COLUMN_WIDTH = 120;
export const MIN_COLUMN_WIDTH = 40;
export const MAX_COLUMN_WIDTH = 800;

/** 見える範囲の外にも描いておく行と列の数（スクロールしたときに空白が見えないように）。 */
const OVERSCAN = 4;
/** 大きさを測れないとき（描く前・単体テスト）の、見えている範囲の大きさ。 */
const FALLBACK_VIEWPORT = { width: 1200, height: 800 };

/** 人間が表で編集した変更の出どころ。人間の取り消しの履歴（`Y.UndoManager`）はこれも追う。 */
export const TABLE_ORIGIN = "with-editor:table";

/** 人間が編集しているセルの行がほかの変更で消えたときの知らせ（docs/spec/table.md の「同時の変更」）。 */
export const EDITED_ROW_DELETED_MESSAGE = "編集していた行がほかの変更で消えました";
export const EDITED_ROW_DELETED_MS = 3000;

export interface TableViewOptions {
  /** 文書の内容。表はこのテキストを読むたびに作る。 */
  ytext: Y.Text;
  delimiter: Delimiter;
  /** 人間の取り消しの履歴（テキストのエディタと同じもの）。 */
  undoManager: Y.UndoManager;
  /** ウィンドウの右下に知らせを出す。 */
  notify(message: string, ms: number): void;
  /** 閉じない引用符の行（なければ `null`）が変わったとき。 */
  onUnclosedQuoteChange?(line: number | null): void;
}

export interface TableView {
  readonly element: HTMLElement;
  /** 今の表。 */
  readonly table: Table;
  /** 選んでいるセル（0 から数えた行と列）。 */
  readonly selected: CellPosition;
  /** セルを編集しているか。 */
  readonly editing: boolean;
  /** 表で表示している（`show` から `hide` まで）か。 */
  readonly visible: boolean;
  /** 表を出す。`offset` を渡したら、その位置を含むセルを選ぶ。 */
  show(offset?: number): void;
  /** 表を隠す（テキストで表示にする）。編集していればやめる。 */
  hide(): void;
  /** タブを選んだ・表を出したあとに呼ぶ。覚えたスクロールの位置に戻し、フォーカスを置く。 */
  activate(): void;
  /** タブを選ぶのをやめる前に呼ぶ。スクロールの位置を覚える。 */
  deactivate(): void;
  /** セルを選び、見えるところまでスクロールする。範囲の外なら端に寄せる。 */
  select(position: CellPosition): void;
  /** 本文の位置 `offset` を含むセルを選ぶ。 */
  selectAt(offset: number): void;
  /** 選んでいるセルのテキストの始まり。 */
  selectedOffset(): number;
  /** 区切り文字が変わった（「別の場所に保存」で `.csv` と `.tsv` が変わった）。 */
  setDelimiter(delimiter: Delimiter): void;
  /** 列の幅（px）。 */
  columnWidth(column: number): number;
  /** 列の幅を変える（40〜800px に収める）。 */
  setColumnWidth(column: number, width: number): void;
  /** 人間の取り消し。編集している間は入力欄の文字の取り消しにする。 */
  undo(): void;
  redo(): void;
  destroy(): void;
}

const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), max);

/** セルに出す値（改行は空白 1 つ）。 */
const displayValue = (value: string) => value.replace(/\r\n|\n|\r/g, " ");

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, className: string) => {
  const element = document.createElement(tag);
  element.className = className;
  return element;
};

/** 入力欄に文字を入れる。WebView の取り消しの履歴に残るよう、できれば execCommand を使う。 */
function insertText(input: HTMLTextAreaElement, text: string) {
  const inserted =
    typeof document.execCommand === "function" && document.execCommand("insertText", false, text);
  if (!inserted) {
    input.setRangeText(text, input.selectionStart, input.selectionEnd, "end");
    input.dispatchEvent(new Event("input"));
  }
}

/**
 * 表の文書を表のセルで出し、人間がセルを選んで編集できるようにする（docs/spec/table.md の「表の表示」
 * 「セルを選ぶ・動く」「セルの編集」「同時の変更」）。正本は `ytext` のままで、セルの編集は、そのセルの
 * テキストの範囲だけを書き換える 1 回の変更（出どころ {@link TABLE_ORIGIN}）として入れる。
 *
 * 見える範囲の行と列だけを描く。フォーカスはいつも 1 つの入力欄（`textarea`）に置き、編集していない間は
 * 選んでいるセルの上に見えないように重ねておく。打った文字・IME の変換はその入力欄にそのまま入るので、
 * 変換の途中でフォーカスを移さずに編集を始められる。
 */
export function createTableView({
  ytext,
  delimiter: initialDelimiter,
  undoManager,
  notify,
  onUnclosedQuoteChange,
}: TableViewOptions): TableView {
  let delimiter = initialDelimiter;
  let table = parseTable(ytext.toString(), delimiter);
  /** 表を隠している間に変わり、読み直していない。 */
  let stale = false;
  let visible = false;
  let selected: CellPosition = { row: 0, column: 0 };
  let editing: { row: number; column: number } | null = null;
  let scroll = { top: 0, left: 0 };
  const widths = new Map<number, number>();
  let lastUnclosed: number | null = null;

  undoManager.addTrackedOrigin(TABLE_ORIGIN);

  const element = el("div", "table-view");
  const scroller = el("div", "table-scroll");
  scroller.setAttribute("role", "grid");
  scroller.setAttribute("aria-multiselectable", "false");
  const canvas = el("div", "table-canvas");
  const headerRow = el("div", "table-header-row");
  headerRow.setAttribute("role", "row");
  headerRow.setAttribute("aria-rowindex", "1");
  const corner = el("div", "table-corner");
  corner.setAttribute("role", "presentation");
  headerRow.append(corner);
  const body = el("div", "table-body");
  const input = el("textarea", "table-input");
  input.rows = 1;
  input.spellcheck = false;
  input.autocomplete = "off";
  input.setAttribute("autocorrect", "off");
  input.setAttribute("autocapitalize", "off");
  canvas.append(headerRow, body, input);
  scroller.append(canvas);
  element.append(scroller);

  const rowSlots = () => table.rows.length + 1;
  const columnSlots = () => table.columnCount + 1;
  const columnWidth = (column: number) => widths.get(column) ?? DEFAULT_COLUMN_WIDTH;
  const columnLeft = (column: number) => {
    let x = ROW_HEADER_WIDTH;
    for (let c = 0; c < column; c += 1) x += columnWidth(c);
    return x;
  };
  const rowTop = (row: number) => HEADER_HEIGHT + row * ROW_HEIGHT;
  const viewport = () => ({
    width: scroller.clientWidth || FALLBACK_VIEWPORT.width,
    height: scroller.clientHeight || FALLBACK_VIEWPORT.height,
  });

  const reportUnclosed = () => {
    if (table.unclosedQuoteLine === lastUnclosed) return;
    lastUnclosed = table.unclosedQuoteLine;
    onUnclosedQuoteChange?.(lastUnclosed);
  };

  const clampPosition = ({ row, column }: CellPosition): CellPosition => ({
    row: clamp(row, 0, rowSlots() - 1),
    column: clamp(column, 0, columnSlots() - 1),
  });

  const positionInput = () => {
    const at = editing ?? selected;
    input.style.left = `${columnLeft(at.column)}px`;
    input.style.top = `${rowTop(at.row)}px`;
    input.style.width = `${columnWidth(at.column)}px`;
    if (!editing) {
      input.style.height = `${ROW_HEIGHT}px`;
      const address = cellAddress(selected.row, selected.column);
      const value = cellValue(table, selected);
      input.setAttribute("aria-label", value ? `${address} ${value}` : address);
      // 編集していない間も選んでいるセルの値を選んでおく。メニューの「コピー」「カット」が押せ、打った文字・IME の
      // 変換はその値を置き換える。
      if (input.value !== value) input.value = value;
      if (input.selectionStart !== 0 || input.selectionEnd !== value.length) input.select();
      return;
    }
    input.setAttribute("aria-label", cellAddress(editing.row, editing.column));
    // 複数行の値は、すべての行が見える高さまで伸ばす（最大で表の見えている高さまで）。
    input.style.height = `${ROW_HEIGHT}px`;
    const max = Math.max(ROW_HEIGHT, viewport().height - HEADER_HEIGHT);
    input.style.height = `${clamp(input.scrollHeight, ROW_HEIGHT, max)}px`;
  };

  const render = () => {
    const rows = rowSlots();
    const columns = columnSlots();
    let totalWidth = ROW_HEADER_WIDTH;
    for (let c = 0; c < columns; c += 1) totalWidth += columnWidth(c);
    canvas.style.width = `${totalWidth}px`;
    canvas.style.height = `${HEADER_HEIGHT + rows * ROW_HEIGHT}px`;
    scroller.setAttribute("aria-rowcount", String(rows + 1));
    scroller.setAttribute("aria-colcount", String(columns + 1));

    const { width, height } = viewport();
    const top = scroller.scrollTop;
    const left = scroller.scrollLeft;
    const firstRow = clamp(Math.floor(top / ROW_HEIGHT) - OVERSCAN, 0, rows - 1);
    const lastRow = clamp(Math.ceil((top + height) / ROW_HEIGHT) + OVERSCAN, 0, rows - 1);
    let firstColumn = 0;
    let x = ROW_HEADER_WIDTH;
    while (firstColumn < columns - 1 && x + columnWidth(firstColumn) < left) {
      x += columnWidth(firstColumn);
      firstColumn += 1;
    }
    let lastColumn = firstColumn;
    while (lastColumn < columns - 1 && x + columnWidth(lastColumn) < left + width) {
      x += columnWidth(lastColumn);
      lastColumn += 1;
    }
    firstColumn = Math.max(0, firstColumn - OVERSCAN);
    lastColumn = Math.min(columns - 1, lastColumn + OVERSCAN);
    const lefts: number[] = [];
    for (let c = firstColumn, cx = columnLeft(firstColumn); c <= lastColumn; c += 1) {
      lefts[c] = cx;
      cx += columnWidth(c);
    }
    const shown = editing ?? selected;

    const headers: HTMLElement[] = [corner];
    for (let c = firstColumn; c <= lastColumn; c += 1) {
      const header = el("div", "table-column-header");
      header.setAttribute("role", "columnheader");
      header.setAttribute("aria-colindex", String(c + 2));
      header.dataset.column = String(c);
      if (c === columns - 1) header.dataset.extra = "true";
      if (c === shown.column) header.dataset.selected = "true";
      header.style.left = `${lefts[c]}px`;
      header.style.width = `${columnWidth(c)}px`;
      const label = el("span", "table-header-label");
      label.textContent = columnName(c);
      const handle = el("div", "table-column-resize");
      handle.dataset.column = String(c);
      header.append(label, handle);
      headers.push(header);
    }
    headerRow.replaceChildren(...headers);

    const rowElements: HTMLElement[] = [];
    for (let r = firstRow; r <= lastRow; r += 1) {
      const rowElement = el("div", "table-row");
      rowElement.setAttribute("role", "row");
      rowElement.setAttribute("aria-rowindex", String(r + 2));
      rowElement.style.top = `${rowTop(r)}px`;
      const header = el("div", "table-row-header");
      header.setAttribute("role", "rowheader");
      header.dataset.row = String(r);
      if (r === rows - 1) header.dataset.extra = "true";
      if (r === shown.row) header.dataset.selected = "true";
      const label = el("span", "table-header-label");
      label.textContent = String(r + 1);
      header.append(label);
      rowElement.append(header);
      const cells = table.rows[r]?.cells;
      for (let c = firstColumn; c <= lastColumn; c += 1) {
        const cell = el("div", "table-cell");
        const address = cellAddress(r, c);
        const value = cells?.[c]?.value ?? "";
        cell.setAttribute("role", "gridcell");
        cell.setAttribute("aria-colindex", String(c + 2));
        const isSelected = r === selected.row && c === selected.column;
        cell.setAttribute("aria-selected", String(isSelected));
        cell.setAttribute("aria-label", value ? `${address} ${value}` : address);
        cell.dataset.cell = address;
        cell.dataset.row = String(r);
        cell.dataset.column = String(c);
        cell.style.left = `${lefts[c]}px`;
        cell.style.width = `${columnWidth(c)}px`;
        cell.textContent = displayValue(value);
        rowElement.append(cell);
      }
      rowElements.push(rowElement);
    }
    body.replaceChildren(...rowElements);
    positionInput();
  };

  /** 選んでいるセルが見えるところまでスクロールする。 */
  const scrollIntoView = (position: CellPosition) => {
    const { width, height } = viewport();
    const top = rowTop(position.row);
    const left = columnLeft(position.column);
    const cellWidth = columnWidth(position.column);
    // 上は列の見出しの行、左は行の番号の列に隠れない所まで。
    if (top - HEADER_HEIGHT < scroller.scrollTop) scroller.scrollTop = top - HEADER_HEIGHT;
    else if (top + ROW_HEIGHT > scroller.scrollTop + height)
      scroller.scrollTop = top + ROW_HEIGHT - height;
    if (left - ROW_HEADER_WIDTH < scroller.scrollLeft)
      scroller.scrollLeft = left - ROW_HEADER_WIDTH;
    else if (left + cellWidth > scroller.scrollLeft + width)
      scroller.scrollLeft = left + cellWidth - width;
    scroll = { top: scroller.scrollTop, left: scroller.scrollLeft };
  };

  const select = (position: CellPosition) => {
    selected = clampPosition(position);
    if (visible) {
      render();
      scrollIntoView(selected);
      render();
    }
  };

  const readTable = () => {
    table = parseTable(ytext.toString(), delimiter);
    stale = false;
    reportUnclosed();
  };

  /** 変更を 1 回の変更（1 回の取り消し）として正本に入れる。 */
  const applyChanges = (changes: Change[]) => {
    if (changes.length === 0) return;
    undoManager.stopCapturing();
    const doc = ytext.doc;
    const write = () => {
      for (const change of [...changes].reverse()) {
        if (change.end > change.start) ytext.delete(change.start, change.end - change.start);
        if (change.insert) ytext.insert(change.start, change.insert);
      }
    };
    if (doc) doc.transact(write, TABLE_ORIGIN);
    else write();
    undoManager.stopCapturing();
  };

  /** セルの値を `value` にする（docs/spec/table.md の「セルの編集」の確定）。値が同じなら何も入れない。 */
  const writeCell = ({ row, column }: CellPosition, value: string) => {
    const target = table.rows[row];
    if (!target) {
      // 足すための行: 表の末尾に行を入れ、その列に値を書く。
      if (value === "") return;
      const values = Array.from({ length: column + 1 }, (_, c) => (c === column ? value : ""));
      applyChanges(insertRow(table, table.rows.length + 1, values));
      return;
    }
    const cell = target.cells[column];
    if (cell ? cell.value === value : value === "") return;
    applyChanges(setCell(table, row + 1, column + 1, value));
  };

  const finishEditing = () => {
    editing = null;
    element.removeAttribute("data-editing");
    if (visible) render();
  };

  const beginEditing = (keepValue: boolean) => {
    if (editing) return;
    editing = { ...selected };
    element.dataset.editing = "true";
    if (keepValue) {
      input.value = cellValue(table, selected);
      input.setSelectionRange(input.value.length, input.value.length);
    }
    // 打った文字・IME の変換で始めたときは、入力欄の選んでいた値がその文字に置き換わっている。
    render();
  };

  const commit = () => {
    if (!editing) return;
    const at = editing;
    const value = input.value;
    finishEditing();
    if (!stale) writeCell(at, value);
  };

  const cancel = () => {
    if (!editing) return;
    finishEditing();
  };

  const move = (rows: number, columns: number) => {
    select({ row: selected.row + rows, column: selected.column + columns });
  };

  /** その向きの表の端のセル（足すための行・列の手前。左・上は 1 列目・1 行目）。 */
  const moveToEdge = (rows: number, columns: number) => {
    const lastRow = Math.max(0, table.rows.length - 1);
    const lastColumn = Math.max(0, table.columnCount - 1);
    select({
      row: rows < 0 ? 0 : rows > 0 ? lastRow : selected.row,
      column: columns < 0 ? 0 : columns > 0 ? lastColumn : selected.column,
    });
  };

  const ARROWS: Record<string, [number, number]> = {
    ArrowUp: [-1, 0],
    ArrowDown: [1, 0],
    ArrowLeft: [0, -1],
    ArrowRight: [0, 1],
  };

  /** 編集していないときに既定の動き（キャレット・選択の移動）を止めるキー。 */
  const CARET_KEYS = new Set(["Home", "End", "PageUp", "PageDown"]);

  const undo = () => {
    if (editing) {
      if (typeof document.execCommand === "function") document.execCommand("undo");
      return;
    }
    undoManager.undo();
  };
  const redo = () => {
    if (editing) {
      if (typeof document.execCommand === "function") document.execCommand("redo");
      return;
    }
    undoManager.redo();
  };

  const onKeyDown = (event: KeyboardEvent) => {
    // IME の変換中のキー（確定の Enter など）は IME に任せる。
    if (event.isComposing || event.keyCode === 229) return;
    const handled = () => {
      event.preventDefault();
      event.stopPropagation();
    };
    const mod = event.metaKey || event.ctrlKey;
    const key = event.key.toLowerCase();
    if (mod && !event.altKey && key === "z") {
      handled();
      if (event.shiftKey) redo();
      else undo();
      return;
    }
    if (editing) {
      if (event.key === "Enter") {
        handled();
        if (event.altKey) {
          insertText(input, "\n");
          positionInput();
          return;
        }
        commit();
        move(event.shiftKey ? -1 : 1, 0);
      } else if (event.key === "Tab") {
        handled();
        commit();
        move(0, event.shiftKey ? -1 : 1);
      } else if (event.key === "Escape") {
        handled();
        cancel();
      }
      return;
    }
    // 編集していない間、入力欄は選んでいるセルの値の全体を選んでいる。キャレット・選択を動かすキーを WebView に
    // 任せると、次に打った文字が値を置き換えず値に挿入されるため、扱わないものも含めて既定の動きを止める。
    const arrow = ARROWS[event.key];
    if (arrow) {
      handled();
      if (event.altKey || event.shiftKey) return;
      if (event.metaKey) moveToEdge(...arrow);
      else move(...arrow);
      return;
    }
    if (CARET_KEYS.has(event.key)) {
      handled();
      return;
    }
    if (mod) {
      // Cmd+A（すべてを選択）は、編集していないときは何もしない。
      if (key === "a") handled();
      return;
    }
    // ほかの理由で選択が崩れていても、打った文字・IME の変換が値の全体を置き換えるように選び直す。
    positionInput();
    switch (event.key) {
      case "Tab":
        handled();
        move(0, event.shiftKey ? -1 : 1);
        return;
      case "Enter":
        handled();
        if (event.shiftKey) move(-1, 0);
        else beginEditing(true);
        return;
      case "F2":
        handled();
        beginEditing(true);
        return;
      case "Delete":
      case "Backspace":
        handled();
        writeCell(selected, "");
        return;
      case "Escape":
        handled();
        return;
    }
  };

  // 編集していないときに打った文字・始めた IME の変換は、その文字で値を置き換えて編集を始める。
  const onInput = () => {
    if (!editing) beginEditing(false);
    else positionInput();
  };
  const onCompositionStart = () => {
    if (!editing) beginEditing(false);
  };

  const onCopy = (event: ClipboardEvent) => {
    if (editing) return;
    event.preventDefault();
    event.clipboardData?.setData("text/plain", cellValue(table, selected));
  };
  const onCut = (event: ClipboardEvent) => {
    if (editing) return;
    event.preventDefault();
    event.clipboardData?.setData("text/plain", cellValue(table, selected));
    writeCell(selected, "");
  };
  const onPaste = (event: ClipboardEvent) => {
    if (editing) return;
    event.preventDefault();
    const text = event.clipboardData?.getData("text/plain") ?? "";
    if (text !== "") writeCell(selected, text);
  };

  const cellOf = (target: EventTarget | null): CellPosition | null => {
    const cell = target instanceof Element ? target.closest<HTMLElement>(".table-cell") : null;
    if (!cell) return null;
    return { row: Number(cell.dataset.row), column: Number(cell.dataset.column) };
  };

  const focusInput = () => input.focus({ preventScroll: true });

  const onMouseDown = (event: MouseEvent) => {
    // 入力欄の中と、スクロールバー（表のスクロールの欄そのもの）は WebView に任せる。
    if (event.target === input || event.target === scroller) return;
    // フォーカスは入力欄から動かさない。
    event.preventDefault();
    const position = cellOf(event.target);
    if (position) {
      // ダブルクリックの 2 回目の押し下げで編集を始める。1 回目でセルを描き直しているため、dblclick の
      // 行き先はセルにならないことがある。
      const sameCell = position.row === selected.row && position.column === selected.column;
      if (event.detail >= 2 && sameCell && !editing) {
        beginEditing(true);
        focusInput();
        return;
      }
      commit();
      select(position);
    }
    focusInput();
  };
  const onDoubleClick = (event: MouseEvent) => {
    if (editing) return;
    const position = cellOf(event.target);
    if (!position) return;
    select(position);
    beginEditing(true);
    focusInput();
  };

  // 列の幅のドラッグ。
  let resizing: { column: number; startX: number; startWidth: number } | null = null;
  const setColumnWidth = (column: number, width: number) => {
    widths.set(column, clamp(Math.round(width), MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH));
    if (visible) render();
  };
  // ドラッグの間は列の見出しを描き直すので、動きはウィンドウで受け取る。
  const onPointerMove = (event: PointerEvent) => {
    if (!resizing) return;
    setColumnWidth(resizing.column, resizing.startWidth + event.clientX - resizing.startX);
  };
  const onPointerUp = () => {
    resizing = null;
    window.removeEventListener("pointermove", onPointerMove);
    window.removeEventListener("pointerup", onPointerUp);
    window.removeEventListener("pointercancel", onPointerUp);
  };
  const onPointerDown = (event: PointerEvent) => {
    const handle =
      event.target instanceof Element
        ? event.target.closest<HTMLElement>(".table-column-resize")
        : null;
    if (!handle) return;
    event.preventDefault();
    const column = Number(handle.dataset.column);
    resizing = { column, startX: event.clientX, startWidth: columnWidth(column) };
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", onPointerUp);
  };

  const onScroll = () => {
    scroll = { top: scroller.scrollTop, left: scroller.scrollLeft };
    if (visible) render();
  };

  /**
   * ほかの変更のあとも同じ行（同じレコード）の同じ列を選び続け、見えている行が画面の同じ高さに留まるように
   * スクロールの位置をずらす。行が消えたら同じ番号の行を選ぶ。編集しているセルの行が消えたら、編集をやめて知らせる。
   */
  const followChange = (before: Table, delta: readonly DeltaOp[]) => {
    const mapRow = (row: number): number | "deleted" => {
      const target = before.rows[row];
      if (!target) return table.rows.length;
      if (rangeDeleted(delta, target.start, target.next)) return "deleted";
      return Math.min(cellAt(table, mapPosition(delta, target.start)).row, table.rows.length);
    };
    const fallback = (row: number) => clamp(row, 0, Math.max(0, table.rows.length - 1));
    if (editing) {
      const row = mapRow(editing.row);
      if (row === "deleted") {
        finishEditing();
        notify(EDITED_ROW_DELETED_MESSAGE, EDITED_ROW_DELETED_MS);
      } else editing = { row, column: editing.column };
    }
    // 空の表（行が 1 つもない）に内容が入ったとき（開いた直後に内容が届いたときなど）は、追う行がないので
    // 同じ位置（開いたときは A1）を選んだままにする。
    const row = before.rows.length === 0 ? selected.row : mapRow(selected.row);
    selected = clampPosition({
      row: row === "deleted" ? fallback(selected.row) : row,
      column: selected.column,
    });
    if (editing) selected = { ...editing };
    // 見えている先頭の行が同じ高さに留まるように。
    const topRow = Math.floor(scroll.top / ROW_HEIGHT);
    const mappedTop = mapRow(topRow);
    if (mappedTop !== "deleted" && mappedTop !== topRow && topRow < before.rows.length) {
      scroll = { ...scroll, top: Math.max(0, scroll.top + (mappedTop - topRow) * ROW_HEIGHT) };
      if (visible && element.isConnected) scroller.scrollTop = scroll.top;
    }
  };

  const observer = (event: Y.YTextEvent, transaction: Y.Transaction) => {
    if (!visible) {
      // テキストで表示している間は読み直さない（表で表示にするとき、カーソルの位置から選ぶ）。
      stale = true;
      return;
    }
    const before = table;
    readTable();
    const delta = event.delta as DeltaOp[];
    if (transaction.origin === undoManager) {
      // 戻した・やり直した範囲の始まりを含むセルを選ぶ。
      const at = firstChange(delta);
      if (editing) finishEditing();
      if (at !== null) {
        select(cellAt(table, at));
        return;
      }
    } else if (transaction.origin !== TABLE_ORIGIN) followChange(before, delta);
    render();
  };
  ytext.observe(observer);

  input.addEventListener("keydown", onKeyDown);
  input.addEventListener("input", onInput);
  input.addEventListener("compositionstart", onCompositionStart);
  input.addEventListener("copy", onCopy);
  input.addEventListener("cut", onCut);
  input.addEventListener("paste", onPaste);
  scroller.addEventListener("mousedown", onMouseDown);
  scroller.addEventListener("dblclick", onDoubleClick);
  scroller.addEventListener("scroll", onScroll);
  headerRow.addEventListener("pointerdown", onPointerDown);
  element.hidden = true;

  return {
    element,
    get table() {
      return table;
    },
    get selected() {
      return selected;
    },
    get editing() {
      return editing !== null;
    },
    get visible() {
      return visible;
    },
    show(offset) {
      if (stale || !visible) readTable();
      visible = true;
      element.hidden = false;
      if (offset !== undefined) selected = clampPosition(cellAt(table, offset));
      else selected = clampPosition(selected);
      render();
      scrollIntoView(selected);
      render();
    },
    hide() {
      cancel();
      visible = false;
      element.hidden = true;
      onUnclosedQuoteChange?.(null);
      lastUnclosed = null;
    },
    activate() {
      if (!visible) return;
      scroller.scrollTop = scroll.top;
      scroller.scrollLeft = scroll.left;
      render();
      focusInput();
    },
    deactivate() {
      if (visible) scroll = { top: scroller.scrollTop, left: scroller.scrollLeft };
    },
    select,
    selectAt(offset) {
      select(cellAt(table, offset));
    },
    selectedOffset: () => cellStart(table, selected),
    setDelimiter(next) {
      if (next === delimiter) return;
      delimiter = next;
      cancel();
      readTable();
      select(selected);
    },
    columnWidth,
    setColumnWidth,
    undo,
    redo,
    destroy() {
      ytext.unobserve(observer);
      onPointerUp();
      undoManager.removeTrackedOrigin(TABLE_ORIGIN);
      element.remove();
    },
  };
}
