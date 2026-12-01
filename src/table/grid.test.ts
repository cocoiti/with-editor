import { afterEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { createAgentEditsStore } from "../agent-edits/store";
import { agentEdit, session } from "../agent-edits/test-support";
import { createHumanUndoManager } from "../editor/editor";
import type { ContextMenuItem } from "./context-menu";
import { parseTable } from "./table";
import {
  createTableView,
  EDITED_ROW_DELETED_MESSAGE,
  EDITED_ROW_DELETED_MS,
  DEFAULT_COLUMN_WIDTH,
  MAX_COLUMN_WIDTH,
  MAX_INITIAL_COLUMN_WIDTH,
  MIN_COLUMN_WIDTH,
  MIN_INITIAL_COLUMN_WIDTH,
  type TableView,
  widestValue,
} from "./grid";

const FRUITS = "名前,数\nりんご,3\n";
/** 本体（エージェント・外部の変更）から入った変更の出どころ。 */
const AGENT = "with-editor:backend";

const views: TableView[] = [];

/** 単体テストの文字の幅: 1 文字 10px（canvas のない環境の代わり）。 */
const CHAR_WIDTH = 10;
const measureText = (text: string) => [...text].length * CHAR_WIDTH;

function setup(content = FRUITS, delimiter: "," | "\t" = ",") {
  const doc = new Y.Doc();
  const ytext = doc.getText("content");
  ytext.insert(0, content);
  const undoManager = createHumanUndoManager(ytext);
  const notify = vi.fn();
  const onUnclosedQuoteChange = vi.fn();
  const menus: ContextMenuItem[][] = [];
  const showContextMenu = vi.fn(async (items: readonly ContextMenuItem[]) => {
    menus.push([...items]);
  });
  const store = createAgentEditsStore(doc);
  store.load({ sessions: [], edits: [] });
  const revert = vi.fn();
  const view = createTableView({
    ytext,
    delimiter,
    undoManager,
    notify,
    onUnclosedQuoteChange,
    showContextMenu,
    agentEdits: { store, revert },
    measureText,
  });
  document.body.append(view.element);
  views.push(view);
  view.show();
  view.activate();
  const input = view.element.querySelector<HTMLTextAreaElement>(".table-input")!;
  const cell = (address: string) =>
    view.element.querySelector<HTMLElement>(`.table-cell[data-cell="${address}"]`);
  const key = (key: string, init: KeyboardEventInit = {}) =>
    input.dispatchEvent(
      new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }),
    );
  /** 入力欄に文字を打つ（編集していなければ、選んでいた値を置き換える）。 */
  const type = (text: string) => {
    const start = input.selectionStart;
    input.value = input.value.slice(0, start) + text + input.value.slice(input.selectionEnd);
    input.setSelectionRange(start + text.length, start + text.length);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const agent = (change: () => void) => doc.transact(change, AGENT);
  const selectedAddress = () =>
    view.element.querySelector<HTMLElement>('.table-cell[aria-selected="true"]')?.dataset.cell;
  const clipboard = (type: "copy" | "cut" | "paste", text = "") => {
    const data = new Map<string, string>([["text/plain", text]]);
    const event = new Event(type, { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", {
      value: {
        getData: (t: string) => data.get(t) ?? "",
        setData: (t: string, v: string) => data.set(t, v),
      },
    });
    input.dispatchEvent(event);
    return data.get("text/plain");
  };
  const header = (kind: "row" | "column", label: string) =>
    [
      ...view.element.querySelectorAll<HTMLElement>(
        kind === "row" ? ".table-row-header" : ".table-column-header",
      ),
    ].find((h) => h.textContent === label)!;
  /** 行の番号・列の見出しを右クリックし、出たメニューの項目（名前, 押せるか, 前に区切り）を返す。 */
  const rightClick = (kind: "row" | "column", label: string, init: MouseEventInit = {}) => {
    const target = header(kind, label);
    target.dispatchEvent(
      new MouseEvent("mousedown", { bubbles: true, cancelable: true, button: 2, ...init }),
    );
    target.dispatchEvent(
      new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2, ...init }),
    );
    return menus.at(-1)!;
  };
  /** 最後に出たメニューの `label` の項目を選ぶ（本体がイベントで送ってきたことにする）。 */
  const choose = (label: string) => {
    const item = menus.at(-1)!.find((i) => i.label === label)!;
    view.chooseContextMenuItem(item.id);
  };
  return {
    doc,
    ytext,
    undoManager,
    notify,
    menus,
    showContextMenu,
    store,
    revert,
    header,
    rightClick,
    choose,
    onUnclosedQuoteChange,
    view,
    input,
    cell,
    key,
    type,
    agent,
    selectedAddress,
    clipboard,
    text: () => ytext.toString(),
  };
}

afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
  document.body.replaceChildren();
});

describe("表の表示", () => {
  it("列の見出しと行の番号（足すための行・列を含む）の表にセルの値を出し、A1 を選ぶ（TABLE-011）", () => {
    const { view, cell, selectedAddress } = setup();
    const headers = [...view.element.querySelectorAll(".table-column-header")];
    expect(headers.map((h) => h.textContent)).toEqual(["A", "B", "C"]);
    expect(headers[2].getAttribute("data-extra")).toBe("true");
    const rows = [...view.element.querySelectorAll(".table-row-header")];
    expect(rows.map((r) => r.textContent)).toEqual(["1", "2", "3"]);
    expect(rows[2].getAttribute("data-extra")).toBe("true");
    expect(cell("A1")?.textContent).toBe("名前");
    expect(cell("B1")?.textContent).toBe("数");
    expect(cell("A2")?.textContent).toBe("りんご");
    expect(cell("B2")?.textContent).toBe("3");
    expect(cell("A3")?.textContent).toBe("");
    expect(cell("C1")?.textContent).toBe("");
    expect(selectedAddress()).toBe("A1");
    expect(cell("A1")?.getAttribute("aria-selected")).toBe("true");
  });

  it("役割と読み上げの名前を付ける", () => {
    const { view, cell } = setup();
    expect(view.element.querySelector(".table-scroll")?.getAttribute("role")).toBe("grid");
    expect(cell("A1")?.getAttribute("role")).toBe("gridcell");
    expect(cell("A1")?.getAttribute("aria-label")).toBe("A1 名前");
    expect(cell("C1")?.getAttribute("aria-label")).toBe("C1");
    expect(view.element.querySelector(".table-column-header")?.getAttribute("role")).toBe(
      "columnheader",
    );
    expect(view.element.querySelector(".table-row-header")?.getAttribute("role")).toBe("rowheader");
  });

  it("値の中の改行は空白 1 つとして出す", () => {
    const { cell } = setup('"赤い\n甘い",3\n');
    expect(cell("A1")?.textContent).toBe("赤い 甘い");
  });

  it("空の文書では A1 だけを出す（TABLE-030）", () => {
    const { view, cell, selectedAddress } = setup("");
    expect(view.element.querySelectorAll(".table-cell")).toHaveLength(1);
    expect(cell("A1")).not.toBeNull();
    expect(selectedAddress()).toBe("A1");
  });

  it("10,000 行×20 列の表は見える範囲だけを描き、2 秒以内に出す（TABLE-022）", () => {
    const line = Array.from({ length: 20 }, (_, c) => `値${c}`).join(",");
    const content = `${Array.from({ length: 10_000 }, () => line).join("\n")}\n`;
    const started = performance.now();
    const { view, selectedAddress } = setup(content);
    expect(performance.now() - started).toBeLessThan(2000);
    expect(view.table.rows).toHaveLength(10_000);
    expect(view.element.querySelectorAll(".table-row").length).toBeLessThan(100);
    expect(selectedAddress()).toBe("A1");
  });

  it("列の幅のドラッグは 40〜800px に収める（TABLE-029）", () => {
    const { view } = setup();
    const handle = () =>
      view.element.querySelector<HTMLElement>('.table-column-resize[data-column="0"]')!;
    const drag = (dx: number) => {
      handle().dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, clientX: 168 }));
      handle().dispatchEvent(new MouseEvent("pointermove", { bubbles: true, clientX: 168 + dx }));
      handle().dispatchEvent(new MouseEvent("pointerup", { bubbles: true, clientX: 168 + dx }));
    };
    drag(-200);
    expect(view.columnWidth(0)).toBe(MIN_COLUMN_WIDTH);
    drag(1000);
    expect(view.columnWidth(0)).toBe(MAX_COLUMN_WIDTH);
  });
});

describe("列の幅", () => {
  /** 値の幅（1 文字 10px ＋左右の余白 16px）。 */
  const valueWidth = (value: string) => [...value].length * CHAR_WIDTH + 16;
  const handle = (view: TableView, column: number) =>
    view.element.querySelector<HTMLElement>(`.table-column-resize[data-column="${column}"]`)!;
  const doubleClick = (view: TableView, column: number) =>
    handle(view, column).dispatchEvent(
      new MouseEvent("dblclick", { bubbles: true, cancelable: true, detail: 2 }),
    );

  it("値の幅は 1 行にした値の幅に余白の 16px を足して切り上げ、空でない値がなければ null", () => {
    const table = parseTable("a\tb\nx\ny\nz\n", "\t");
    expect(widestValue(table, 0, 100, () => 10.2)).toBe(27);
    expect(widestValue(table, 1, 100, measureText)).toBe(valueWidth("b"));
    expect(widestValue(table, 2, 100, measureText)).toBeNull();
    // 改行は空白 1 つとして測る。
    const multiline = parseTable('"ab\ncd"\n', ",");
    expect(widestValue(multiline, 0, 100, measureText)).toBe(valueWidth("ab cd"));
  });

  it("開いたときの幅は先頭の値の幅を 60〜320px に収め、値のない列と足すための列は 120px（TABLE-040）", () => {
    const long = "とても長い日本語の商品の名前です";
    const { view, cell } = setup(`商品\t数\tメモ\n${long}\t1\t\n`, "\t");
    expect(view.columnWidth(0)).toBe(valueWidth(long));
    expect(view.columnWidth(1)).toBe(MIN_INITIAL_COLUMN_WIDTH);
    expect(view.columnWidth(2)).toBe(MIN_INITIAL_COLUMN_WIDTH);
    expect(view.columnWidth(3)).toBe(DEFAULT_COLUMN_WIDTH);
    expect(cell("A2")!.style.width).toBe(`${valueWidth(long)}px`);
  });

  it("320px を超える値の列は 320px、値の空でない行がない列は 120px にする（TABLE-040）", () => {
    const { view } = setup(`${"あ".repeat(50)}\t\tx\n`, "\t");
    expect(view.columnWidth(0)).toBe(MAX_INITIAL_COLUMN_WIDTH);
    expect(view.columnWidth(1)).toBe(DEFAULT_COLUMN_WIDTH);
  });

  it("最初の幅は先頭の 100 行だけで決め、境目のダブルクリックですべての行に合わせる（TABLE-041）", () => {
    const rows = Array.from({ length: 200 }, (_, i) => (i === 149 ? "あ".repeat(100) : "x"));
    const { view, selectedAddress, key } = setup(`${rows.join("\n")}\n`, "\t");
    expect(view.columnWidth(0)).toBe(MIN_INITIAL_COLUMN_WIDTH);
    key("ArrowDown");
    doubleClick(view, 0);
    expect(view.columnWidth(0)).toBe(MAX_COLUMN_WIDTH);
    expect(selectedAddress()).toBe("A2");
  });

  it("ダブルクリックは開いたときの幅に戻し、値のない列は 120px にする（TABLE-041）", () => {
    const long = "とても長い日本語の商品の名前です";
    const { view, selectedAddress } = setup(`商品\t数\tメモ\n${long}\t1\t\n`, "\t");
    const opened = view.columnWidth(0);
    view.setColumnWidth(0, MIN_COLUMN_WIDTH);
    doubleClick(view, 0);
    expect(view.columnWidth(0)).toBe(opened);
    view.setColumnWidth(0, 500);
    doubleClick(view, 0);
    expect(view.columnWidth(0)).toBe(opened);
    // B 列は値が短いので、最初の幅の下限（60px）より狭い 40px になる。
    doubleClick(view, 1);
    expect(view.columnWidth(1)).toBe(MIN_COLUMN_WIDTH);
    view.setColumnWidth(3, 300);
    doubleClick(view, 3);
    expect(view.columnWidth(3)).toBe(DEFAULT_COLUMN_WIDTH);
    expect(selectedAddress()).toBe("A1");
  });

  it("ダブルクリックの幅は 40px より狭くしない", () => {
    const { view } = setup("a\n", "\t");
    doubleClick(view, 0);
    expect(view.columnWidth(0)).toBe(MIN_COLUMN_WIDTH);
  });

  it("最初の幅を決めたあとは、セルの編集・エージェントの編集で値が変わっても幅を変えない", () => {
    const { view, agent, ytext, type, key } = setup("名前,数\nりんご,3\n");
    type("とても長い名前のセルの値");
    key("Enter");
    agent(() => ytext.insert(ytext.length, `${"い".repeat(40)},1\n`));
    expect(view.columnWidth(0)).toBe(MIN_INITIAL_COLUMN_WIDTH);
    view.refitInitialWidths();
    expect(view.columnWidth(0)).toBe(MAX_INITIAL_COLUMN_WIDTH);
  });

  it("開いた直後に内容が届いたら最初の幅を決め直し、幅を変えたあとは決め直さない", () => {
    const { view, agent, ytext } = setup("");
    expect(view.columnWidth(0)).toBe(DEFAULT_COLUMN_WIDTH);
    agent(() => ytext.insert(0, "名前,数\nりんご,3\n"));
    view.refitInitialWidths();
    expect(view.columnWidth(0)).toBe(MIN_INITIAL_COLUMN_WIDTH);
    view.setColumnWidth(0, 200);
    view.refitInitialWidths();
    expect(view.columnWidth(0)).toBe(200);
  });

  it("テキストで表示から表で表示に戻しても幅を保つ", () => {
    const { view } = setup();
    view.setColumnWidth(1, 222);
    view.hide();
    view.show();
    expect(view.columnWidth(1)).toBe(222);
  });

  it("列を消してから足したとき、新しく出た列は 120px にする", () => {
    const { view, agent, ytext } = setup("a,b,c\n");
    view.setColumnWidth(2, 300);
    view.setColumnWidth(3, 250);
    agent(() => {
      ytext.delete(0, ytext.length);
      ytext.insert(0, "a\n");
    });
    agent(() => {
      ytext.delete(0, ytext.length);
      ytext.insert(0, "a,b,c,d\n");
    });
    expect(view.columnWidth(2)).toBe(DEFAULT_COLUMN_WIDTH);
    expect(view.columnWidth(3)).toBe(DEFAULT_COLUMN_WIDTH);
  });
});

describe("セルを選ぶ・動く", () => {
  it("矢印・Tab・Shift+Tab・Shift+Enter・Cmd+矢印で動き、表の外へは動かない（TABLE-025）", () => {
    const { key, selectedAddress } = setup();
    key("ArrowRight");
    expect(selectedAddress()).toBe("B1");
    key("ArrowDown");
    expect(selectedAddress()).toBe("B2");
    key("Tab");
    expect(selectedAddress()).toBe("C2");
    key("Tab");
    expect(selectedAddress()).toBe("C2");
    key("Tab", { shiftKey: true });
    expect(selectedAddress()).toBe("B2");
    key("Enter", { shiftKey: true });
    expect(selectedAddress()).toBe("B1");
    key("ArrowLeft");
    expect(selectedAddress()).toBe("A1");
    key("ArrowLeft");
    key("ArrowUp");
    expect(selectedAddress()).toBe("A1");
    key("ArrowDown", { metaKey: true });
    expect(selectedAddress()).toBe("A2");
    key("ArrowRight", { metaKey: true });
    expect(selectedAddress()).toBe("B2");
    key("ArrowUp", { metaKey: true });
    expect(selectedAddress()).toBe("B1");
  });

  it("空の文書では Cmd+矢印でも A1 のまま", () => {
    const { key, selectedAddress } = setup("");
    key("ArrowDown", { metaKey: true });
    key("ArrowRight", { metaKey: true });
    expect(selectedAddress()).toBe("A1");
  });

  it("セルを押すとそのセルを選ぶ", () => {
    const { cell, selectedAddress } = setup();
    cell("B2")!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(selectedAddress()).toBe("B2");
  });
});

describe("セルの編集", () => {
  it("打った文字で値を置き換え、Enter で確定して下へ動く（TABLE-012）", () => {
    const { view, key, type, text, selectedAddress } = setup();
    view.select({ row: 1, column: 1 });
    type("5");
    expect(view.editing).toBe(true);
    key("Enter");
    expect(view.editing).toBe(false);
    expect(selectedAddress()).toBe("B3");
    expect(text()).toBe("名前,数\nりんご,5\n");
  });

  it("編集していないときの Home・End・PageUp・PageDown・Shift／Option 付きの矢印のあとも、打った文字で値を置き換える（TABLE-012）", () => {
    for (const [name, init] of [
      ["Home", {}],
      ["End", {}],
      ["PageUp", {}],
      ["PageDown", {}],
      ["ArrowLeft", { shiftKey: true }],
      ["ArrowRight", { altKey: true }],
      ["ArrowLeft", { metaKey: true, shiftKey: true }],
    ] as const) {
      const { view, input, key, type, text, selectedAddress } = setup();
      view.select({ row: 1, column: 0 });
      const notPrevented = key(name, init);
      // jsdom はキャレットを動かさないので、止められなかったときは WebView の既定の動きを真似る。
      if (notPrevented) input.setSelectionRange(0, 0);
      expect(selectedAddress()).toBe("A2");
      type("x");
      expect(view.editing).toBe(true);
      key("Enter");
      expect(text()).toBe("名前,数\nx,3\n");
      view.destroy();
    }
  });

  it("区切り文字を含む値は引用符で囲み、Option+Enter で改行を入れる（TABLE-013）", () => {
    const first = setup();
    first.view.select({ row: 1, column: 0 });
    first.type("赤い, 甘い");
    first.key("Enter");
    expect(first.text()).toBe('名前,数\n"赤い, 甘い",3\n');

    const second = setup();
    second.view.select({ row: 1, column: 0 });
    second.type("赤い");
    second.key("Enter", { altKey: true });
    second.type("甘い");
    second.key("Enter");
    expect(second.text()).toBe('名前,数\n"赤い\n甘い",3\n');
    expect(second.cell("A2")?.textContent).toBe("赤い 甘い");
  });

  it("ダブルクリックの 2 回目の押し下げで、描き直したセルでも今の値を残したまま編集を始める（TABLE-014）", () => {
    const { cell, input, type, view } = setup();
    const press = (detail: number) =>
      cell("A2")!.dispatchEvent(
        new MouseEvent("mousedown", { bubbles: true, cancelable: true, detail }),
      );
    press(1);
    expect(view.editing).toBe(false);
    press(2);
    expect(view.editing).toBe(true);
    expect(input.value).toBe("りんご");
    // 行き先がセルでない dblclick は何もしない。
    view.element.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    type("x");
    expect(input.value).toBe("りんごx");
  });

  it("ダブルクリック・F2・Enter は今の値を残したまま始める。Esc でやめると文書は変わらない（TABLE-014）", () => {
    const { cell, input, key, type, text, view } = setup();
    cell("A2")!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(view.editing).toBe(true);
    expect(input.value).toBe("りんご");
    type("x");
    expect(input.value).toBe("りんごx");
    key("Escape");
    expect(view.editing).toBe(false);
    expect(cell("A2")?.textContent).toBe("りんご");
    expect(text()).toBe(FRUITS);

    key("F2");
    expect(input.value).toBe("りんご");
    key("Escape");
    key("Enter");
    expect(view.editing).toBe(true);
    expect(input.value).toBe("りんご");
  });

  it("足すための行に書くと行を足し、空のまま確定しても変わらない（TABLE-015）", () => {
    const { view, key, type, text, selectedAddress } = setup();
    view.select({ row: 2, column: 0 });
    key("Enter");
    key("Enter");
    expect(text()).toBe(FRUITS);
    view.select({ row: 2, column: 0 });
    type("みかん");
    key("Enter");
    expect(text()).toBe("名前,数\nりんご,3\nみかん,\n");
    expect(selectedAddress()).toBe("A4");
    expect(view.element.querySelectorAll(".table-row-header")).toHaveLength(4);
  });

  it("足すための列に書くと区切り文字を足す", () => {
    const { view, type, key, text } = setup();
    view.select({ row: 1, column: 2 });
    type("x");
    key("Tab");
    expect(text()).toBe("名前,数\nりんご,3,x\n");
  });

  it("空の文書の A1 に書くと 1 行の文書になる（TABLE-030）", () => {
    const { type, key, text, view } = setup("");
    type("x");
    key("Enter");
    expect(text()).toBe("x\n");
    expect(view.element.querySelectorAll(".table-row-header")).toHaveLength(2);
    expect(view.element.querySelectorAll(".table-column-header")).toHaveLength(2);
  });

  it("値が同じなら何も入れない", () => {
    const { key, undoManager } = setup();
    key("Enter");
    key("Enter");
    expect(undoManager.undoStack).toHaveLength(0);
  });

  it("IME の変換中の Enter では確定しない（TABLE-023）", () => {
    const { input, key, type, text, view } = setup();
    input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    expect(view.editing).toBe(true);
    type("りんご");
    key("Enter", { isComposing: true });
    expect(view.editing).toBe(true);
    expect(text()).toBe(FRUITS);
    key("Enter");
    expect(text()).toBe("りんご,数\nりんご,3\n");
  });

  it("Delete で値を空にし、Cmd+C・Cmd+V で 1 セルの値を写す（TABLE-026）", () => {
    const { view, key, clipboard, text } = setup();
    view.select({ row: 1, column: 1 });
    key("Delete");
    expect(text()).toBe("名前,数\nりんご,\n");
    view.select({ row: 1, column: 0 });
    expect(clipboard("copy")).toBe("りんご");
    view.select({ row: 0, column: 1 });
    clipboard("paste", "りんご");
    expect(text()).toBe("名前,りんご\nりんご,\n");
    view.select({ row: 0, column: 0 });
    clipboard("paste", "x\ty");
    expect(text()).toBe("x\ty,りんご\nりんご,\n");
    expect(view.table.rows[0].cells[0].value).toBe("x\ty");
  });

  it("Cmd+X は値を書いてから空にし、空のクリップボードのペーストでは何もしない", () => {
    const { view, clipboard, text } = setup();
    view.select({ row: 1, column: 0 });
    expect(clipboard("cut")).toBe("りんご");
    expect(text()).toBe("名前,数\n,3\n");
    clipboard("paste", "");
    expect(text()).toBe("名前,数\n,3\n");
  });
});

describe("人間の取り消し", () => {
  it("確定 1 回が Cmd+Z 1 回で戻り、戻したセルを選ぶ。エージェントの行は残る（TABLE-016）", () => {
    const { view, key, type, agent, ytext, text, selectedAddress } = setup();
    view.select({ row: 1, column: 1 });
    type("5");
    key("Enter");
    agent(() => ytext.insert(ytext.length, "ぶどう,1\n"));
    key("z", { metaKey: true });
    expect(text()).toBe("名前,数\nりんご,3\nぶどう,1\n");
    expect(selectedAddress()).toBe("B2");
    key("z", { metaKey: true, shiftKey: true });
    expect(text()).toBe("名前,数\nりんご,5\nぶどう,1\n");
  });

  it("続けて確定しても 1 回ずつ戻る", () => {
    const { view, key, type, text } = setup();
    view.select({ row: 1, column: 0 });
    type("a");
    key("Enter");
    view.select({ row: 1, column: 1 });
    type("b");
    key("Enter");
    view.undo();
    expect(text()).toBe("名前,数\na,3\n");
  });
});

describe("同時の変更", () => {
  it("上に行が入っても同じ行を選び続ける（TABLE-017）", () => {
    const { view, agent, ytext, selectedAddress } = setup();
    view.select({ row: 1, column: 0 });
    agent(() => ytext.insert(0, "x,y\n"));
    expect(selectedAddress()).toBe("A3");
    expect(view.selected).toEqual({ row: 2, column: 0 });
  });

  it("空の表を開いたあとに内容が届いても A1 を選んだまま（TABLE-011）", () => {
    const { view, agent, ytext, selectedAddress } = setup("");
    agent(() => ytext.insert(0, FRUITS));
    expect(view.selected).toEqual({ row: 0, column: 0 });
    expect(selectedAddress()).toBe("A1");
  });

  it("編集しているセルが書き換えられても入力は残り、確定で人間の値、Esc でほかの変更のあとの値（TABLE-018）", () => {
    const enter = setup();
    enter.view.select({ row: 1, column: 1 });
    enter.type("7");
    enter.agent(() => {
      enter.ytext.delete(9, 1);
      enter.ytext.insert(9, "9");
    });
    expect(enter.input.value).toBe("7");
    enter.key("Enter");
    expect(enter.text()).toBe("名前,数\nりんご,7\n");

    const escape = setup();
    escape.view.select({ row: 1, column: 1 });
    escape.type("7");
    escape.agent(() => {
      escape.ytext.delete(9, 1);
      escape.ytext.insert(9, "9");
    });
    escape.key("Escape");
    expect(escape.cell("B2")?.textContent).toBe("9");
    expect(escape.text()).toBe("名前,数\nりんご,9\n");
  });

  it("編集している行が消えたら入力欄を閉じて知らせる（TABLE-019）", () => {
    const { view, type, agent, ytext, notify, text } = setup();
    view.select({ row: 1, column: 0 });
    type("x");
    agent(() => ytext.delete(5, 6));
    expect(view.editing).toBe(false);
    expect(notify).toHaveBeenCalledWith(EDITED_ROW_DELETED_MESSAGE, EDITED_ROW_DELETED_MS);
    expect(text()).toBe("名前,数\n");
  });

  it("選んでいる行が消えたら同じ番号の行、なければ最後の行を選ぶ", () => {
    const { view, agent, ytext } = setup("a\nb\nc\n");
    view.select({ row: 1, column: 0 });
    agent(() => ytext.delete(2, 2));
    expect(view.selected).toEqual({ row: 1, column: 0 });
    agent(() => ytext.delete(2, 2));
    expect(view.selected).toEqual({ row: 0, column: 0 });
  });

  it("閉じない引用符の行を知らせ、なくなったら null を知らせる", () => {
    const { onUnclosedQuoteChange, agent, ytext } = setup('a,b\n"c,d\n');
    expect(onUnclosedQuoteChange).toHaveBeenLastCalledWith(2);
    agent(() => ytext.insert(ytext.length, '"'));
    expect(onUnclosedQuoteChange).toHaveBeenLastCalledWith(null);
  });
});

describe("表示の切り替え", () => {
  it("テキストの位置を含むセルを選び、選んでいるセルのテキストの始まりを返す", () => {
    const { view } = setup();
    view.hide();
    view.show(4);
    expect(view.selected).toEqual({ row: 0, column: 1 });
    expect(view.selectedOffset()).toBe(3);
  });

  it("区切り文字が変わったら読み直す", () => {
    const { view } = setup("a\tb\n");
    expect(view.table.columnCount).toBe(1);
    view.setDelimiter("\t");
    expect(view.table.columnCount).toBe(2);
  });
});

describe("キーの状態機械", () => {
  type Init = KeyboardEventInit;
  const META: Init = { metaKey: true };
  const SHIFT: Init = { shiftKey: true };
  const ALT: Init = { altKey: true };
  const META_SHIFT: Init = { metaKey: true, shiftKey: true };
  const EDITED = "名前,数\nりんご,\n";

  // [キー, 修飾, 選ぶセル, 編集しているか, 既定の動きを止めるか, 文書]（どれも B2 を選び、編集していないところから）
  const idle: [string, Init, string, boolean, boolean, string][] = [
    ["ArrowUp", {}, "B1", false, true, FRUITS],
    ["ArrowDown", {}, "B3", false, true, FRUITS],
    ["ArrowLeft", {}, "A2", false, true, FRUITS],
    ["ArrowRight", {}, "C2", false, true, FRUITS],
    ["ArrowUp", SHIFT, "B2", false, true, FRUITS],
    ["ArrowDown", SHIFT, "B2", false, true, FRUITS],
    ["ArrowLeft", SHIFT, "B2", false, true, FRUITS],
    ["ArrowRight", SHIFT, "B2", false, true, FRUITS],
    ["ArrowLeft", ALT, "B2", false, true, FRUITS],
    ["ArrowRight", ALT, "B2", false, true, FRUITS],
    ["ArrowUp", META, "B1", false, true, FRUITS],
    ["ArrowDown", META, "B2", false, true, FRUITS],
    ["ArrowLeft", META, "A2", false, true, FRUITS],
    ["ArrowRight", META, "B2", false, true, FRUITS],
    ["ArrowUp", META_SHIFT, "B2", false, true, FRUITS],
    ["ArrowLeft", META_SHIFT, "B2", false, true, FRUITS],
    ["Home", {}, "B2", false, true, FRUITS],
    ["End", {}, "B2", false, true, FRUITS],
    ["PageUp", {}, "B2", false, true, FRUITS],
    ["PageDown", {}, "B2", false, true, FRUITS],
    ["Home", SHIFT, "B2", false, true, FRUITS],
    ["End", SHIFT, "B2", false, true, FRUITS],
    ["PageUp", SHIFT, "B2", false, true, FRUITS],
    ["Home", META, "B2", false, true, FRUITS],
    ["Tab", {}, "C2", false, true, FRUITS],
    ["Tab", SHIFT, "A2", false, true, FRUITS],
    ["Enter", {}, "B2", true, true, FRUITS],
    ["Enter", SHIFT, "B1", false, true, FRUITS],
    ["F2", {}, "B2", true, true, FRUITS],
    ["Escape", {}, "B2", false, true, FRUITS],
    ["Delete", {}, "B2", false, true, EDITED],
    ["Backspace", {}, "B2", false, true, EDITED],
    ["a", META, "B2", false, true, FRUITS],
    // Cmd+C・Cmd+X・Cmd+V はコピー・カット・ペーストのイベントに任せる。
    ["c", META, "B2", false, false, FRUITS],
    ["v", META, "B2", false, false, FRUITS],
    // 文字のキーは入力欄に任せ、入った文字（input）で編集を始める。
    ["x", {}, "B2", false, false, FRUITS],
    ["X", SHIFT, "B2", false, false, FRUITS],
    [" ", {}, "B2", false, false, FRUITS],
  ];

  it.each(idle)(
    "編集していないとき %s %o: %s を選び、編集 %s、既定の動きを止める %s",
    (name, init, address, editing, prevented, content) => {
      const { view, key, text, selectedAddress } = setup();
      view.select({ row: 1, column: 1 });
      expect(key(name, init)).toBe(!prevented);
      expect(selectedAddress()).toBe(address);
      expect(view.editing).toBe(editing);
      expect(text()).toBe(content);
    },
  );

  it("IME の変換中のキーは扱わない", () => {
    const { view, key, selectedAddress } = setup();
    view.select({ row: 1, column: 1 });
    for (const name of ["Enter", "ArrowDown", "Tab", "Home", "PageUp", "Escape"]) {
      expect(key(name, { isComposing: true })).toBe(true);
      expect(selectedAddress()).toBe("B2");
      expect(view.editing).toBe(false);
    }
  });

  // [キー, 修飾, 選ぶセル, 編集しているか, 既定の動きを止めるか, 文書]（B2 を Enter で編集し、値を `5` にしたところから）
  const editing: [string, Init, string, boolean, boolean, string][] = [
    ["Enter", {}, "B3", false, true, "名前,数\nりんご,5\n"],
    ["Enter", SHIFT, "B1", false, true, "名前,数\nりんご,5\n"],
    ["Enter", ALT, "B2", true, true, FRUITS],
    ["Tab", {}, "C2", false, true, "名前,数\nりんご,5\n"],
    ["Tab", SHIFT, "A2", false, true, "名前,数\nりんご,5\n"],
    ["Escape", {}, "B2", false, true, FRUITS],
    // 入力欄のキャレット・選択を動かすキーは WebView に任せる。
    ["ArrowUp", {}, "B2", true, false, FRUITS],
    ["ArrowLeft", {}, "B2", true, false, FRUITS],
    ["ArrowLeft", SHIFT, "B2", true, false, FRUITS],
    ["ArrowRight", META, "B2", true, false, FRUITS],
    ["ArrowLeft", META_SHIFT, "B2", true, false, FRUITS],
    ["Home", {}, "B2", true, false, FRUITS],
    ["End", SHIFT, "B2", true, false, FRUITS],
    ["PageUp", {}, "B2", true, false, FRUITS],
    ["PageDown", {}, "B2", true, false, FRUITS],
    ["F2", {}, "B2", true, false, FRUITS],
    ["Delete", {}, "B2", true, false, FRUITS],
    ["Backspace", {}, "B2", true, false, FRUITS],
    ["a", META, "B2", true, false, FRUITS],
    ["x", {}, "B2", true, false, FRUITS],
    // 編集している間の Cmd+Z は入力欄の文字の取り消し（文書は変えない）。
    ["z", META, "B2", true, true, FRUITS],
    ["z", META_SHIFT, "B2", true, true, FRUITS],
  ];

  it.each(editing)(
    "編集しているとき %s %o: %s を選び、編集 %s、既定の動きを止める %s",
    (name, init, address, stillEditing, prevented, content) => {
      const { view, key, input, text, selectedAddress } = setup();
      view.select({ row: 1, column: 1 });
      key("Enter");
      input.value = "5";
      input.dispatchEvent(new Event("input"));
      expect(key(name, init)).toBe(!prevented);
      expect(view.editing).toBe(stillEditing);
      expect(text()).toBe(content);
      if (!stillEditing) expect(selectedAddress()).toBe(address);
      else expect(view.selected).toEqual({ row: 1, column: 1 });
    },
  );

  it("行・列のメニューで挿入・削除したあとも、Home・PageUp・Shift+矢印のあとに打った文字で値を置き換える", () => {
    for (const [name, init] of [
      ["Home", {}],
      ["End", {}],
      ["PageUp", {}],
      ["PageDown", {}],
      ["ArrowUp", SHIFT],
      ["ArrowRight", ALT],
      ["ArrowDown", META_SHIFT],
      ["Home", SHIFT],
    ] as const) {
      const { view, input, key, type, text, selectedAddress, rightClick, choose } = setup();
      rightClick("row", "1");
      choose("下に 1 行挿入");
      expect(selectedAddress()).toBe("A2");
      const notPrevented = key(name, init);
      if (notPrevented) input.setSelectionRange(0, 0);
      expect(selectedAddress()).toBe("A2");
      type("x");
      expect(view.editing).toBe(true);
      key("Enter");
      expect(text()).toBe("名前,数\nx,\nりんご,3\n");
      expect(selectedAddress()).toBe("A3");
      rightClick("column", "B");
      choose("列を削除");
      expect(text()).toBe("名前\nx\nりんご\n");
      expect(selectedAddress()).toBe("A3");
      key("ArrowUp");
      expect(selectedAddress()).toBe("A2");
      view.destroy();
    }
  });
});

describe("行・列の挿入と削除", () => {
  const items = (menu: ContextMenuItem[]) =>
    menu.map((i) => [i.label, i.enabled, i.separatorBefore]);

  it("行の番号のメニューは「上に 1 行挿入」「下に 1 行挿入」・区切り・「行を削除」、列の見出しは列の 3 つ", () => {
    const { rightClick } = setup();
    expect(items(rightClick("row", "1"))).toEqual([
      ["上に 1 行挿入", true, false],
      ["下に 1 行挿入", true, false],
      ["行を削除", true, true],
    ]);
    expect(items(rightClick("column", "A"))).toEqual([
      ["左に 1 列挿入", true, false],
      ["右に 1 列挿入", true, false],
      ["列を削除", true, true],
    ]);
  });

  it("「下に 1 行挿入」は確かめずに空の行を入れて A2 を選び、Cmd+Z 1 回で戻る（TABLE-031）", () => {
    const { key, text, selectedAddress, rightClick, choose } = setup();
    rightClick("row", "1");
    choose("下に 1 行挿入");
    expect(text()).toBe("名前,数\n,\nりんご,3\n");
    expect(selectedAddress()).toBe("A2");
    key("z", { metaKey: true });
    expect(text()).toBe(FRUITS);
  });

  it("「上に 1 行挿入」は右クリックした行の上に入れる", () => {
    const { text, selectedAddress, rightClick, choose, view } = setup();
    view.select({ row: 0, column: 1 });
    rightClick("row", "2");
    expect(selectedAddress()).toBe("B2");
    choose("上に 1 行挿入");
    expect(text()).toBe("名前,数\n,\nりんご,3\n");
    expect(selectedAddress()).toBe("B2");
  });

  it("「列を削除」で A1 を選び、1 列の表では「列を削除」を押せない（TABLE-032）", () => {
    const { text, selectedAddress, rightClick, choose } = setup();
    rightClick("column", "A");
    choose("列を削除");
    expect(text()).toBe("数\n3\n");
    expect(selectedAddress()).toBe("A1");
    expect(items(rightClick("column", "A"))).toEqual([
      ["左に 1 列挿入", true, false],
      ["右に 1 列挿入", true, false],
      ["列を削除", false, true],
    ]);
    choose("列を削除");
    expect(text()).toBe("数\n3\n");
  });

  it("「右に 1 列挿入」は空の列を入れて B1 を選ぶ（TABLE-033）", () => {
    const { text, selectedAddress, rightClick, choose } = setup();
    rightClick("column", "A");
    choose("右に 1 列挿入");
    expect(text()).toBe("名前,,数\nりんご,,3\n");
    expect(selectedAddress()).toBe("B1");
  });

  it("「左に 1 列挿入」は右クリックした列の左に入れる", () => {
    const { text, selectedAddress, rightClick, choose } = setup();
    rightClick("column", "B");
    choose("左に 1 列挿入");
    expect(text()).toBe("名前,,数\nりんご,,3\n");
    expect(selectedAddress()).toBe("B1");
  });

  it("足すための行・列には挿入だけを出し、どちらも末尾・最後の列の右に入れる（TABLE-034）", () => {
    const first = setup();
    expect(items(first.rightClick("row", "3"))).toEqual([
      ["上に 1 行挿入", true, false],
      ["下に 1 行挿入", true, false],
    ]);
    expect(first.selectedAddress()).toBe("A3");
    first.choose("上に 1 行挿入");
    expect(first.text()).toBe("名前,数\nりんご,3\n,\n");
    expect(first.selectedAddress()).toBe("A3");
    expect(items(first.rightClick("column", "C"))).toEqual([
      ["左に 1 列挿入", true, false],
      ["右に 1 列挿入", true, false],
    ]);
    first.view.destroy();

    const second = setup();
    second.rightClick("row", "3");
    second.choose("下に 1 行挿入");
    expect(second.text()).toBe("名前,数\nりんご,3\n,\n");
    expect(second.selectedAddress()).toBe("A3");
    second.rightClick("column", "C");
    second.choose("左に 1 列挿入");
    expect(second.text()).toBe("名前,数,\nりんご,3,\n,,\n");
    expect(second.selectedAddress()).toBe("C3");
  });

  it("「行を削除」で同じ番号の行がなくなったら 1 つ前の行の同じ列を選ぶ（TABLE-035）", () => {
    const { view, text, selectedAddress, rightClick, choose } = setup();
    view.select({ row: 1, column: 1 });
    rightClick("row", "2");
    choose("行を削除");
    expect(text()).toBe("名前,数\n");
    expect(selectedAddress()).toBe("B1");
  });

  it("行を削除して同じ番号の行が残れば、その行を選ぶ。表が 0 行になったら A1", () => {
    const { view, text, selectedAddress, rightClick, choose } = setup("a,b\nc,d\ne,f\n");
    view.select({ row: 2, column: 1 });
    rightClick("row", "2");
    choose("行を削除");
    expect(text()).toBe("a,b\ne,f\n");
    expect(selectedAddress()).toBe("B2");
    rightClick("row", "1");
    choose("行を削除");
    rightClick("row", "1");
    choose("行を削除");
    expect(text()).toBe("");
    expect(selectedAddress()).toBe("A1");
  });

  it("列を削除して同じ番号の列がなくなったら 1 つ前の列を選ぶ", () => {
    const { view, text, selectedAddress, rightClick, choose } = setup();
    view.select({ row: 1, column: 0 });
    rightClick("column", "B");
    choose("列を削除");
    expect(text()).toBe("名前\nりんご\n");
    expect(selectedAddress()).toBe("A2");
  });

  it("空の文書ではメニューのどの項目も押せない", () => {
    const { text, rightClick, choose } = setup("");
    expect(items(rightClick("row", "1"))).toEqual([
      ["上に 1 行挿入", false, false],
      ["下に 1 行挿入", false, false],
    ]);
    choose("上に 1 行挿入");
    expect(items(rightClick("column", "A"))).toEqual([
      ["左に 1 列挿入", false, false],
      ["右に 1 列挿入", false, false],
    ]);
    choose("右に 1 列挿入");
    expect(text()).toBe("");
  });

  it("編集している間に右クリックしたら、先に確定する", () => {
    const { view, type, text, selectedAddress, rightClick } = setup();
    view.select({ row: 1, column: 1 });
    type("5");
    rightClick("row", "1");
    expect(view.editing).toBe(false);
    expect(text()).toBe("名前,数\nりんご,5\n");
    expect(selectedAddress()).toBe("B1");
  });

  it("メニューを閉じただけなら文書は変わらず、選んだセルはそのまま。古いメニューの項目は効かない", () => {
    const { text, selectedAddress, rightClick, menus, view } = setup();
    rightClick("row", "2");
    const stale = menus.at(-1)!.find((i) => i.label === "行を削除")!;
    rightClick("column", "B");
    expect(text()).toBe(FRUITS);
    expect(selectedAddress()).toBe("B2");
    view.chooseContextMenuItem(stale.id);
    expect(text()).toBe(FRUITS);
  });

  it("メニューを出したあとに上へ行が入っても、右クリックした行を消す・その隣に入れる", () => {
    const remove = setup();
    remove.rightClick("row", "2");
    remove.agent(() => remove.ytext.insert(5, "x,y\n"));
    remove.choose("行を削除");
    expect(remove.ytext.toString()).toBe("名前,数\nx,y\n");

    const below = setup();
    below.rightClick("row", "2");
    below.agent(() => below.ytext.insert(5, "x,y\n"));
    below.choose("下に 1 行挿入");
    expect(below.ytext.toString()).toBe("名前,数\nx,y\nりんご,3\n,\n");
    expect(below.selectedAddress()).toBe("A4");
  });

  it("メニューを出したあとに左へ列が入っても、右クリックした列を消す・その隣に入れる", () => {
    const remove = setup();
    remove.rightClick("column", "B");
    remove.agent(() => {
      remove.ytext.insert(9, "z,");
      remove.ytext.insert(3, "x,");
    });
    expect(remove.ytext.toString()).toBe("名前,x,数\nりんご,z,3\n");
    remove.choose("列を削除");
    expect(remove.ytext.toString()).toBe("名前,x\nりんご,z\n");

    const left = setup();
    left.rightClick("column", "B");
    left.agent(() => {
      left.ytext.insert(9, "z,");
      left.ytext.insert(3, "x,");
    });
    left.choose("左に 1 列挿入");
    expect(left.ytext.toString()).toBe("名前,x,,数\nりんご,z,,3\n");
    expect(left.selectedAddress()).toBe("C1");
  });

  it("メニューを出したあとに右クリックした行・列が消されたら、メニューの項目は効かない", () => {
    const row = setup();
    row.rightClick("row", "2");
    row.agent(() => row.ytext.delete(5, 6));
    row.choose("上に 1 行挿入");
    expect(row.ytext.toString()).toBe("名前,数\n");

    const column = setup();
    column.rightClick("column", "B");
    column.agent(() => {
      column.ytext.delete(8, 2);
      column.ytext.delete(2, 2);
    });
    expect(column.ytext.toString()).toBe("名前\nりんご\n");
    column.choose("列を削除");
    expect(column.ytext.toString()).toBe("名前\nりんご\n");
  });

  it("セル・表の角ではメニューを出さず、WebView のメニューも止める", () => {
    const { view, cell, showContextMenu } = setup();
    const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    expect(cell("A1")!.dispatchEvent(event)).toBe(false);
    view.element
      .querySelector(".table-corner")!
      .dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    expect(showContextMenu).not.toHaveBeenCalled();
  });

  it("挿入・削除は表のツールと同じテキストになる（TSV・引用符・セルの足りない行）", () => {
    const { text, rightClick, choose } = setup('a\t"b\tc"\nd\n', "\t");
    rightClick("column", "A");
    choose("右に 1 列挿入");
    expect(text()).toBe('a\t\t"b\tc"\nd\t\n');
    rightClick("row", "2");
    choose("行を削除");
    expect(text()).toBe('a\t\t"b\tc"\n');
  });
});

describe("エージェントの編集の見え方（表）", () => {
  const hover = (element: Element) =>
    element.dispatchEvent(new MouseEvent("mousemove", { bubbles: true }));
  const tooltip = (view: TableView) =>
    view.element.querySelector<HTMLElement>(".table-agent-tooltip");
  const frames = (view: TableView, address: string) => [
    ...view.element.querySelectorAll<HTMLElement>(`.table-agent-cursor[data-cell="${address}"]`),
  ];

  it("replace_text で変えたセルを強調し、枠と札を出し、ポインタを置くと浮かぶ枠を出す（TABLE-036）", () => {
    const { view, ytext, store, cell } = setup();
    store.sessionStarted(session("s1", "claude-code"));
    store.editAdded(
      agentEdit(ytext, 5, 3, "みかん", { tool: "replace_text", at: "2026-11-28T00:05:00.000Z" }),
    );
    expect(cell("A2")?.textContent).toBe("みかん");
    expect(cell("A2")?.style.backgroundColor).toBe(
      "rgba(37, 99, 235, var(--agent-highlight-alpha, 0.18))",
    );
    expect(cell("B2")?.style.backgroundColor).toBe("");
    expect(cell("A1")?.style.backgroundColor).toBe("");
    const [frame] = frames(view, "A2");
    expect(frame.style.borderColor).toBe("rgb(37, 99, 235)");
    expect(frame.querySelector(".table-agent-cursor-label")?.textContent).toBe("claude-code");
    expect(frames(view, "B2")).toHaveLength(0);

    hover(cell("A2")!);
    const shown = tooltip(view)!;
    expect(shown.hidden).toBe(false);
    const time = new Date("2026-11-28T00:05:00.000Z");
    const hhmm = `${String(time.getHours()).padStart(2, "0")}:${String(time.getMinutes()).padStart(2, "0")}`;
    expect(shown.querySelector(".agent-edit-tooltip-title")?.textContent).toBe(
      `claude-code · ${hhmm} · replace_text`,
    );
    expect([...shown.querySelectorAll("button")].map((b) => b.textContent)).toEqual([
      "確認済みにする",
      "取り消す",
    ]);
    hover(cell("B1")!);
    expect(tooltip(view)!.hidden).toBe(true);
  });

  it("浮かぶ枠の「確認済みにする」で強調が消え、「取り消す」は取り消しを頼む", () => {
    const { view, ytext, store, cell, revert } = setup();
    store.sessionStarted(session("s1"));
    const payload = agentEdit(ytext, 5, 3, "みかん", { tool: "replace_text" });
    store.editAdded(payload);
    hover(cell("A2")!);
    [...tooltip(view)!.querySelectorAll("button")][1].click();
    expect(revert).toHaveBeenCalledWith(payload.editId);
    hover(cell("A2")!);
    tooltip(view)!.querySelector("button")!.click();
    expect(tooltip(view)!.hidden).toBe(true);
    expect(cell("A2")?.style.backgroundColor).toBe("");
    // カーソルは確認済みにしても残る。
    expect(frames(view, "A2")).toHaveLength(1);
  });

  it("編集している入力欄の上では浮かぶ枠を出さない", () => {
    const { view, ytext, store, cell, input, key } = setup();
    store.sessionStarted(session("s1"));
    store.editAdded(agentEdit(ytext, 5, 3, "みかん", { tool: "replace_text" }));
    view.select({ row: 1, column: 0 });
    key("Enter");
    hover(input);
    expect(tooltip(view)!.hidden).toBe(true);
    hover(cell("A2")!);
    expect(tooltip(view)!.hidden).toBe(false);
    key("Escape");
  });

  it("消しただけの編集はセルを強調せず、枠と札を出し、人間の枠はその内側に出す（TABLE-038）", () => {
    const { view, ytext, store, cell, selectedAddress } = setup();
    view.select({ row: 1, column: 1 });
    store.sessionStarted(session("s1"));
    store.editAdded(agentEdit(ytext, 9, 1, "", { tool: "replace_text" }));
    expect(ytext.toString()).toBe("名前,数\nりんご,\n");
    expect(selectedAddress()).toBe("B2");
    expect(cell("B2")?.style.backgroundColor).toBe("");
    expect(frames(view, "B2")).toHaveLength(1);
    expect(cell("B2")?.dataset.agentCursor).toBe("true");
    expect(cell("A2")?.dataset.agentCursor).toBeUndefined();
  });

  it("1 行目のセルの札はセルの内側に出す", () => {
    const { view, ytext, store } = setup();
    store.sessionStarted(session("s1"));
    store.editAdded(agentEdit(ytext, 0, 2, "氏名", { tool: "replace_text" }));
    const label = frames(view, "A1")[0].querySelector<HTMLElement>(".table-agent-cursor-label")!;
    expect(label.dataset.inside).toBe("true");
  });

  it("複数の編集がかかるセルは新しい編集の色を上に重ね、複数のカーソルは後で動いたものを上にする", () => {
    const { view, ytext, store, cell } = setup();
    store.sessionStarted(session("s1", "a", undefined, "#2563eb"));
    store.sessionStarted(session("s2", "b", undefined, "#dc2626"));
    store.editAdded(
      agentEdit(ytext, 5, 3, "みかん", { sessionId: "s1", agentName: "a", color: "#2563eb" }),
    );
    store.editAdded(
      agentEdit(ytext, 5, 1, "ぽ", { sessionId: "s2", agentName: "b", color: "#dc2626" }),
    );
    const a2 = cell("A2")!;
    expect(a2.style.backgroundColor).toBe("rgba(37, 99, 235, var(--agent-highlight-alpha, 0.18))");
    expect(a2.style.backgroundImage).toContain(
      "rgba(220, 38, 38, var(--agent-highlight-alpha, 0.18))",
    );
    expect(a2.dataset.agentEdit).toBe(store.edits()[0].editId);
    const names = frames(view, "A2").map((f) => f.textContent);
    expect(names).toEqual(["a", "b"]);
  });

  it("行の終わりの位置は行の最後のセル、本文の末尾は最後の行の最後のセルに枠を出す", () => {
    const { view, ytext, store } = setup();
    store.sessionStarted(session("s1"));
    // 1 行目の末尾（`\n` の位置）に入れる。
    store.editAdded(agentEdit(ytext, 4, 0, "x", { tool: "insert_text" }));
    expect(frames(view, "B1")).toHaveLength(1);
    store.editAdded(agentEdit(ytext, ytext.length, 0, "z\n", { tool: "insert_text" }));
    expect(frames(view, "A3")).toHaveLength(1);
    expect(frames(view, "B1")).toHaveLength(0);
  });

  it("セッションが終わったらカーソルの枠を消し、強調は残す", () => {
    const { view, ytext, store, cell } = setup();
    store.sessionStarted(session("s1"));
    store.editAdded(agentEdit(ytext, 5, 3, "みかん", { tool: "replace_text" }));
    store.sessionEnded(session("s1"));
    expect(frames(view, "A2")).toHaveLength(0);
    expect(cell("A2")?.style.backgroundColor).toBe(
      "rgba(37, 99, 235, var(--agent-highlight-alpha, 0.18))",
    );
  });
});
