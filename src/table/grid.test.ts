import { afterEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { createHumanUndoManager } from "../editor/editor";
import {
  createTableView,
  EDITED_ROW_DELETED_MESSAGE,
  EDITED_ROW_DELETED_MS,
  MAX_COLUMN_WIDTH,
  MIN_COLUMN_WIDTH,
  type TableView,
} from "./grid";

const FRUITS = "名前,数\nりんご,3\n";
/** 本体（エージェント・外部の変更）から入った変更の出どころ。 */
const AGENT = "with-editor:backend";

const views: TableView[] = [];

function setup(content = FRUITS, delimiter: "," | "\t" = ",") {
  const doc = new Y.Doc();
  const ytext = doc.getText("content");
  ytext.insert(0, content);
  const undoManager = createHumanUndoManager(ytext);
  const notify = vi.fn();
  const onUnclosedQuoteChange = vi.fn();
  const view = createTableView({ ytext, delimiter, undoManager, notify, onUnclosedQuoteChange });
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
  return {
    doc,
    ytext,
    undoManager,
    notify,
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
