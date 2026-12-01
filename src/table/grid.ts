import type * as Y from "yjs";
import { highlightColor } from "../agent-edits/colors";
import { createTooltipContent } from "../agent-edits/decorations";
import type { AgentCursor, AgentEdit, AgentEditsStore } from "../agent-edits/store";
import { cursorCell, type EditSpan, editsOnCell } from "./agent-cells";
import {
  afterDelete,
  CONTEXT_MENU_LABELS,
  type ContextMenuAction,
  type ContextMenuTarget,
  contextMenuChanges,
  contextMenuEntries,
  type ShowContextMenu,
} from "./context-menu";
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
import { t } from "../i18n";
import { isNotifyAgentKey } from "../chat/notify";

/** 表の大きさ（docs/spec/table.md の「表の表示」）。 */
export const HEADER_HEIGHT = 24;
export const ROW_HEADER_WIDTH = 48;
export const ROW_HEIGHT = 28;
export const DEFAULT_COLUMN_WIDTH = 120;
export const MIN_COLUMN_WIDTH = 40;
export const MAX_COLUMN_WIDTH = 800;
/** 列の最初の幅の下限・上限と、測る先頭の行の数（docs/spec/table.md の「列の幅」）。 */
export const MIN_INITIAL_COLUMN_WIDTH = 60;
export const MAX_INITIAL_COLUMN_WIDTH = 320;
export const INITIAL_WIDTH_ROWS = 100;
/** セルの左右の余白の合計。 */
const CELL_PADDING = 16;
/** セルの文字（docs/spec/table.md の「表の表示」）。 */
export const CELL_FONT = "13px -apple-system, BlinkMacSystemFont, sans-serif";

/** 見える範囲の外にも描いておく行と列の数（スクロールしたときに空白が見えないように）。 */
const OVERSCAN = 4;
/** 大きさを測れないとき（描く前・単体テスト）の、見えている範囲の大きさ。 */
const FALLBACK_VIEWPORT = { width: 1200, height: 800 };

/** 人間が表で編集した変更の出どころ。人間の取り消しの履歴（`Y.UndoManager`）はこれも追う。 */
export const TABLE_ORIGIN = "with-editor:table";

/** 人間が編集しているセルの行がほかの変更で消えたときの知らせ（docs/spec/table.md の「同時の変更」）。 */
export const EDITED_ROW_DELETED_MESSAGE = t("table.editedRowDeleted");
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
  /** 表を描いたときに、選んでいるセル（{@link TableView.selected}）が前に描いたときから変わっていたら呼ぶ。 */
  onSelectedChange?(position: CellPosition): void;
  /**
   * 行の番号・列の見出しのメニューを出す（docs/spec/table.md の「行・列の挿入と削除」）。選ばれた項目は
   * {@link TableView.chooseContextMenuItem} で受け取る。渡さなければメニューを出さない。
   */
  showContextMenu?: ShowContextMenu;
  /** エージェントの編集の強調・カーソル・浮かぶ枠を出す（docs/spec/table.md の「エージェントの編集の見え方（表）」）。 */
  agentEdits?: {
    store: AgentEditsStore;
    revert(editId: string): void;
    /** 確認済みにする（読み上げも出す）。省略したら記録だけを変える。 */
    confirm?(editId: string): void;
  };
  /**
   * 文字列をセルの文字（{@link CELL_FONT}）で 1 行で描いたときの幅（px）。列の幅を中身に合わせるときに使う。
   * 省略したら、セルと同じ文字の見えない要素を置いて DOM で測る（測れなければ canvas）。
   */
  measureText?(text: string): number;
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
  /** 列の幅を、表のすべての行のその列の値に合わせる（境目のダブルクリック）。 */
  fitColumn(column: number): void;
  /**
   * 列の最初の幅を今の中身で決め直す（開いた直後に正本の内容が届いたとき）。まだ表を出していないとき・列の幅を
   * ドラッグやダブルクリックで変えたあとは何もしない。
   */
  refitInitialWidths(): void;
  /** 人間の取り消し。編集している間は入力欄の文字の取り消しにする。 */
  undo(): void;
  redo(): void;
  /** 行の番号・列の見出しのメニューで選ばれた項目（`ContextMenuItem` の `id`）の操作をする。 */
  chooseContextMenuItem(id: string): void;
  destroy(): void;
}

const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), max);

/** セルに出す値（改行は空白 1 つ）。 */
const displayValue = (value: string) => value.replace(/\r\n|\n|\r/g, " ");

/** canvas で文字の幅を測る。測れない環境（canvas のない単体テスト）では 0 にする。 */
function canvasMeasurer(): (text: string) => number {
  let context: CanvasRenderingContext2D | null | undefined;
  return (text) => {
    if (context === undefined) {
      try {
        context = document.createElement("canvas").getContext("2d");
      } catch {
        context = null;
      }
      if (context) context.font = CELL_FONT;
    }
    return context ? context.measureText(text).width : 0;
  };
}

/**
 * セルと同じ文字の見えない要素を置き、DOM の描画で文字の幅を測る。canvas の measureText は、DOM の描画
 * （`lang` による CJK の字体の選び方など）とずれて値が … で切れることがあるので、セルと同じ道で測る（#173）。
 * 文書に置けない・測れない環境（レイアウトのない単体テスト）では canvas で測る。
 */
function domMeasurer(): (text: string) => number {
  const fallback = canvasMeasurer();
  let probe: HTMLSpanElement | null = null;
  return (text) => {
    if (!text) return 0;
    const body = typeof document === "undefined" ? null : document.body;
    if (!body) return fallback(text);
    if (!probe) {
      probe = document.createElement("span");
      probe.setAttribute("aria-hidden", "true");
      probe.style.cssText =
        "position:absolute;left:-10000px;top:0;visibility:hidden;white-space:pre;" +
        "padding:0;border:0;margin:0;width:auto;letter-spacing:normal;";
      probe.style.font = CELL_FONT;
    }
    probe.textContent = text;
    body.append(probe);
    const width = probe.getBoundingClientRect().width;
    probe.remove();
    return width > 0 ? width : fallback(text);
  };
}

/**
 * 列 `column` の値の幅（docs/spec/table.md の「列の幅」）のうち最も大きいもの。`rows` 行の中に空でない値が
 * なければ `null`。
 */
export function widestValue(
  table: Table,
  column: number,
  rows: number,
  measure: (text: string) => number,
): number | null {
  let widest: number | null = null;
  const end = Math.min(rows, table.rows.length);
  for (let r = 0; r < end; r += 1) {
    const value = table.rows[r].cells[column]?.value;
    if (!value) continue;
    const width = Math.ceil(measure(displayValue(value)) + CELL_PADDING);
    if (widest === null || width > widest) widest = width;
  }
  return widest;
}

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
  onSelectedChange,
  showContextMenu,
  agentEdits,
  measureText = domMeasurer(),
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
  /**
   * 列の幅の決まり方: まだ決めていない・最初の幅のまま・人間がドラッグかダブルクリックで変えた
   * （docs/spec/table.md の「列の幅」）。
   */
  let widthsState: "unset" | "initial" | "changed" = "unset";
  let lastUnclosed: number | null = null;
  /** 最後に描いたときに選んでいたセル（{@link TableViewOptions.onSelectedChange}）。 */
  let reported: CellPosition | null = null;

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
  const tooltipElement = el("div", "table-agent-tooltip");
  tooltipElement.hidden = true;
  element.append(scroller, tooltipElement);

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

  /** 強調する編集の範囲。 */
  const agentSpans = () => {
    const spans: EditSpan<AgentEdit>[] = [];
    if (!agentEdits) return spans;
    const { store } = agentEdits;
    for (const edit of store.highlighted()) {
      const range = store.range(edit);
      if (range && range.from < range.to) spans.push({ edit, ...range, order: edit.order });
    }
    return spans;
  };

  /** カーソルのあるセル（`行:列` ごとに、後で動いたものが後ろ）。 */
  const agentCursors = () => {
    const cursors = new Map<string, AgentCursor[]>();
    if (!agentEdits) return cursors;
    for (const cursor of [...agentEdits.store.cursors()].sort((a, b) => a.order - b.order)) {
      const { row, column } = cursorCell(table, cursor.pos);
      const key = `${row}:${column}`;
      cursors.set(key, [...(cursors.get(key) ?? []), cursor]);
    }
    return cursors;
  };

  /** セルの背景を編集の色にする。複数の編集がかかるときは新しい編集の色を上に重ねる。 */
  const paintHighlight = (cell: HTMLElement, edits: readonly EditSpan<AgentEdit>[]) => {
    const colors = edits.map(({ edit }) => highlightColor(edit.color));
    cell.style.backgroundColor = colors[0];
    // 背景の画像は先に書いたものが上に来る。
    const layers = colors
      .slice(1)
      .reverse()
      .map((color) => `linear-gradient(${color}, ${color})`);
    if (layers.length > 0) cell.style.backgroundImage = layers.join(", ");
    cell.dataset.agentEdit = edits[edits.length - 1].edit.editId;
  };

  /** エージェントのカーソルの枠と名前の札。1 行目では札をセルの内側の上端に出す。 */
  const cursorFrame = (cursor: AgentCursor, row: number, left: number, column: number) => {
    const frame = el("div", "table-agent-cursor");
    frame.setAttribute("aria-hidden", "true");
    frame.dataset.cell = cellAddress(row, column);
    frame.style.left = `${left}px`;
    frame.style.width = `${columnWidth(column)}px`;
    frame.style.borderColor = cursor.color;
    const label = el("span", "table-agent-cursor-label");
    label.textContent = cursor.name;
    label.style.backgroundColor = cursor.color;
    if (row === 0) label.dataset.inside = "true";
    frame.append(label);
    return frame;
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
    const spans = agentSpans();
    const cursors = agentCursors();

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
        const text = cells?.[c];
        const edits = text && spans.length > 0 ? editsOnCell(spans, text.start, text.end) : [];
        if (edits.length > 0) paintHighlight(cell, edits);
        rowElement.append(cell);
        const here = cursors.get(`${r}:${c}`);
        if (here) {
          cell.dataset.agentCursor = "true";
          for (const cursor of here) rowElement.append(cursorFrame(cursor, r, lefts[c], c));
        }
      }
      rowElements.push(rowElement);
    }
    body.replaceChildren(...rowElements);
    positionInput();
    refreshTooltip();
    if (!reported || reported.row !== selected.row || reported.column !== selected.column) {
      reported = { ...selected };
      onSelectedChange?.(selected);
    }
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
    // 列が減ったら、足すための列より右の幅を忘れる（あとで列が増えたら、新しく出た列は既定の幅にする）。
    for (const column of widths.keys()) if (column > table.columnCount) widths.delete(column);
  };

  /** 列の最初の幅を決める（docs/spec/table.md の「列の幅」）。足すための列は既定の幅のまま。 */
  const fitInitialWidths = () => {
    widths.clear();
    for (let c = 0; c < table.columnCount; c += 1) {
      const widest = widestValue(table, c, INITIAL_WIDTH_ROWS, measureText);
      if (widest !== null)
        widths.set(c, clamp(widest, MIN_INITIAL_COLUMN_WIDTH, MAX_INITIAL_COLUMN_WIDTH));
    }
    widthsState = "initial";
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
    // Cmd+Shift+Enter はメニューの「エージェントに知らせる」に任せる（編集中の値を確定しない）。
    if (isNotifyAgentKey(event)) return;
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

  // 強調したセルの浮かぶ枠（docs/spec/table.md の「エージェントの編集の見え方（表）」）。
  let tooltip: {
    position: CellPosition;
    edit: AgentEdit;
    render(): void;
  } | null = null;

  /** セルにかかる、強調する編集のうちいちばん新しいもの。 */
  const newestEditOn = (position: CellPosition): AgentEdit | null => {
    const text = table.rows[position.row]?.cells[position.column];
    if (!text) return null;
    const edits = editsOnCell(agentSpans(), text.start, text.end);
    return edits[edits.length - 1]?.edit ?? null;
  };

  const hideTooltip = () => {
    tooltip = null;
    tooltipElement.hidden = true;
    tooltipElement.replaceChildren();
  };

  const showTooltip = (position: CellPosition, cell: HTMLElement) => {
    if (!agentEdits) return;
    const edit = newestEditOn(position);
    if (!edit) {
      hideTooltip();
      return;
    }
    const same =
      tooltip?.edit === edit &&
      tooltip.position.row === position.row &&
      tooltip.position.column === position.column;
    if (same) return;
    const { revert } = agentEdits;
    const content = createTooltipContent(edit, {
      onConfirm: () => {
        if (agentEdits.confirm) agentEdits.confirm(edit.editId);
        else agentEdits.store.confirm(edit.editId);
        hideTooltip();
      },
      onRevert: () => {
        revert(edit.editId);
        hideTooltip();
      },
    });
    content.dom.dataset.editId = edit.editId;
    tooltipElement.replaceChildren(content.dom);
    tooltipElement.hidden = false;
    tooltip = { position, edit, render: content.render };
    // セルの上に、セルの左端にそろえて出す。上に入らなければ下に出す。
    const box = element.getBoundingClientRect();
    const rect = cell.getBoundingClientRect();
    const top = rect.top - box.top - tooltipElement.offsetHeight;
    tooltipElement.style.left = `${Math.max(0, rect.left - box.left)}px`;
    tooltipElement.style.top = `${top >= 0 ? top : rect.bottom - box.top}px`;
  };

  /** 描き直したあと、浮かぶ枠の編集がまだそのセルにかかっていれば中身を出し直し、かかっていなければ閉じる。 */
  const refreshTooltip = () => {
    if (!tooltip) return;
    if (editing || newestEditOn(tooltip.position) !== tooltip.edit) hideTooltip();
    else tooltip.render();
  };

  const onMouseMove = (event: MouseEvent) => {
    if (!agentEdits || tooltipElement.contains(event.target as Node)) return;
    const cell =
      event.target instanceof Element ? event.target.closest<HTMLElement>(".table-cell") : null;
    // 編集しているセルの入力欄の上（ポインタは入力欄に当たる）や、セルの外では出さない。
    const position = cellOf(cell);
    if (!cell || !position) {
      if (tooltip) hideTooltip();
      return;
    }
    showTooltip(position, cell);
  };
  const onMouseLeave = (event: MouseEvent) => {
    if (!tooltip) return;
    const to = event.relatedTarget;
    if (to instanceof Node && (tooltipElement.contains(to) || scroller.contains(to))) return;
    hideTooltip();
  };

  // 行の番号・列の見出しのメニュー（docs/spec/table.md の「行・列の挿入と削除」）。
  let menuToken = 0;
  let pendingMenu: { token: number; target: ContextMenuTarget } | null = null;

  const headerTarget = (target: EventTarget | null): ContextMenuTarget | null => {
    if (!(target instanceof Element)) return null;
    const row = target.closest<HTMLElement>(".table-row-header");
    if (row) return { kind: "row", index: Number(row.dataset.row) };
    const column = target.closest<HTMLElement>(".table-column-header");
    if (column) return { kind: "column", index: Number(column.dataset.column) };
    return null;
  };

  const onContextMenu = (event: MouseEvent) => {
    // セル・表のほかの場所では、WebView のメニューも出さない。
    event.preventDefault();
    const target = headerTarget(event.target);
    if (!target || !showContextMenu || !visible) return;
    commit();
    if (target.kind === "row") select({ row: target.index, column: selected.column });
    else select({ row: selected.row, column: target.index });
    focusInput();
    menuToken += 1;
    pendingMenu = { token: menuToken, target };
    const items = contextMenuEntries(table, target).map(({ action, enabled }) => ({
      id: `${menuToken}:${action}`,
      label: CONTEXT_MENU_LABELS[action],
      enabled,
      separatorBefore: action === "delete-row" || action === "delete-column",
    }));
    showContextMenu(items).catch((error: unknown) =>
      console.error("表のメニューを出せません", error),
    );
  };

  const chooseContextMenuItem = (id: string) => {
    const separator = id.indexOf(":");
    const token = Number(id.slice(0, separator));
    const action = id.slice(separator + 1) as ContextMenuAction;
    if (!pendingMenu || pendingMenu.token !== token || !visible) return;
    const { target } = pendingMenu;
    pendingMenu = null;
    commit();
    if (stale) readTable();
    const result = contextMenuChanges(table, target, action);
    if (!result) return;
    applyChanges(result.changes);
    const { index, deleted } = result;
    if (target.kind === "row") {
      const rows = table.rows.length;
      if (deleted && rows === 0) select({ row: 0, column: 0 });
      else select({ row: deleted ? afterDelete(index, rows) : index, column: selected.column });
    } else {
      const column = deleted ? afterDelete(index, table.columnCount) : index;
      select({ row: selected.row, column });
    }
    focusInput();
  };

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
    // 列の見出しの境目のダブルクリックは、その列の幅を中身に合わせる。選んでいるセルは変えない。
    const handle =
      event.target instanceof Element
        ? event.target.closest<HTMLElement>(".table-column-resize")
        : null;
    if (handle) {
      event.preventDefault();
      fitColumn(Number(handle.dataset.column));
      focusInput();
      return;
    }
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
    widthsState = "changed";
    if (visible) render();
  };
  /** 列の幅を、表のすべての行のその列の値に合わせる。空でない値がなければ既定の幅にする。 */
  const fitColumn = (column: number) => {
    if (stale) readTable();
    const widest = widestValue(table, column, table.rows.length, measureText);
    setColumnWidth(column, widest ?? DEFAULT_COLUMN_WIDTH);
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
    // 浮かぶ枠はセルの位置に合わせて出しているので、スクロールしたら閉じる。
    hideTooltip();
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

  /**
   * メニューを出している間に届いた変更のあとも、右クリックした行・列（同じレコード・同じ列）を指すように
   * メニューの行・列の番号を写す。その行・列が消えていたら、メニューの項目を効かなくする。
   */
  const followPendingMenu = (before: Table, delta: readonly DeltaOp[]) => {
    if (!pendingMenu) return;
    const { target } = pendingMenu;
    const index =
      target.kind === "row"
        ? mapMenuRow(before, delta, target.index)
        : mapMenuColumn(before, delta, target.index);
    pendingMenu =
      index === "deleted" ? null : { ...pendingMenu, target: { kind: target.kind, index } };
  };
  const mapMenuRow = (before: Table, delta: readonly DeltaOp[], row: number) => {
    const record = before.rows[row];
    // 足すための行（いちばん下の空の行）は、変更のあとも足すための行。
    if (!record) return table.rows.length;
    if (rangeDeleted(delta, record.start, record.next)) return "deleted";
    return Math.min(cellAt(table, mapPosition(delta, record.start)).row, table.rows.length);
  };
  const mapMenuColumn = (before: Table, delta: readonly DeltaOp[], column: number) => {
    // 足すための列（いちばん右の空の列）は、変更のあとも足すための列。
    if (column >= before.columnCount) return table.columnCount;
    // その列のセルがある行で、セルのテキストとそれに付く区切り文字（1 列目は後ろ、ほかは前）を見る。
    // 値の入ったセルがあればそれで決める（空のセルだけだと、隣の列の削除と見分けられない）。
    let reference: { from: number; to: number; start: number } | null = null;
    for (const row of before.rows) {
      const cell = row.cells[column];
      if (!cell) continue;
      const from = column === 0 ? cell.start : row.cells[column - 1].end;
      const to = column === 0 ? (row.cells[1]?.start ?? cell.end) : cell.end;
      if (cell.end > cell.start) {
        reference = { from: cell.start, to: cell.end, start: cell.start };
        break;
      }
      if (!reference && to > from) reference = { from, to, start: cell.start };
    }
    if (!reference) return column;
    if (rangeDeleted(delta, reference.from, reference.to)) return "deleted";
    return cellAt(table, mapPosition(delta, reference.start)).column;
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
    followPendingMenu(before, delta);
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
  scroller.addEventListener("mousemove", onMouseMove);
  scroller.addEventListener("mouseleave", onMouseLeave);
  tooltipElement.addEventListener("mouseleave", onMouseLeave);
  element.addEventListener("contextmenu", onContextMenu);
  headerRow.addEventListener("pointerdown", onPointerDown);
  const unsubscribeAgentEdits = agentEdits?.store.subscribe(() => {
    if (visible) render();
  });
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
      // 列の最初の幅は、表で表示する 1 回目だけ決める。
      if (widthsState === "unset") fitInitialWidths();
      if (offset !== undefined) selected = clampPosition(cellAt(table, offset));
      else selected = clampPosition(selected);
      render();
      scrollIntoView(selected);
      render();
    },
    hide() {
      cancel();
      hideTooltip();
      pendingMenu = null;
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
    fitColumn,
    refitInitialWidths() {
      if (widthsState !== "initial") return;
      if (stale) readTable();
      fitInitialWidths();
      if (visible) render();
    },
    undo,
    redo,
    chooseContextMenuItem,
    destroy() {
      ytext.unobserve(observer);
      unsubscribeAgentEdits?.();
      onPointerUp();
      undoManager.removeTrackedOrigin(TABLE_ORIGIN);
      element.remove();
    },
  };
}
