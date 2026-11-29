import { getSearchQuery, SearchQuery, searchPanelOpen, setSearchQuery } from "@codemirror/search";
import { EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import * as Y from "yjs";
import { type EditorHandle, mountEditor } from "./editor";
import {
  countMatches,
  expandReplacement,
  findNextMatch,
  findPreviousMatch,
  MATCH_COUNT_LIMIT,
  matchCountLabel,
  openFind,
  useSelectionForFind,
} from "./search";

const handles: EditorHandle[] = [];

function setup(content: string) {
  const doc = new Y.Doc();
  const ytext = doc.getText("content");
  ytext.insert(0, content);
  const root = document.createElement("div");
  document.body.append(root);
  const handle = mountEditor(root, { ytext, fileName: "a.md" });
  handles.push(handle);
  return { doc, ytext, root, handle, view: handle.view };
}

afterEach(() => {
  for (const handle of handles.splice(0)) {
    handle.view.dom.parentElement?.remove();
    handle.destroy();
  }
});

const field = (root: HTMLElement, name: string) =>
  root.querySelector<HTMLInputElement>(`.cm-search input[name=${name}]`);

/** 欄の入力欄に打ったのと同じく、値を入れて検索に反映させる。 */
function fill(root: HTMLElement, name: string, value: string) {
  const input = field(root, name)!;
  input.value = value;
  input.dispatchEvent(new Event("change"));
}

function press(target: HTMLElement, key: string, init: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", {
    key,
    keyCode: key === "Enter" ? 13 : key === "Escape" ? 27 : 0,
    bubbles: true,
    cancelable: true,
    ...init,
  });
  target.dispatchEvent(event);
  return event;
}

const countText = (root: HTMLElement) => root.querySelector(".cm-search-count")?.textContent;
const selected = (view: EditorView) => {
  const { from, to } = view.state.selection.main;
  return [from, to];
};

function stateWith(doc: string, search: string) {
  return {
    state: EditorState.create({ doc }),
    query: new SearchQuery({ search, literal: true }),
  };
}

describe("一致の数", () => {
  it("今選んでいる一致の番号と一致の数を出し、一致でなければ ?、一致がなければ一致なし（EDIT-026）", () => {
    const doc = "りんご ".repeat(12);
    const { state, query } = stateWith(doc, "りんご");
    expect(matchCountLabel(countMatches(state, query))).toBe("?/12");
    const third = EditorState.create({ doc, selection: { anchor: 8, head: 11 } });
    expect(matchCountLabel(countMatches(third, query))).toBe("3/12");
    expect(matchCountLabel(countMatches(state, new SearchQuery({ search: "ぶどう" })))).toBe(
      "一致なし",
    );
    expect(matchCountLabel(countMatches(state, new SearchQuery({ search: "" })))).toBe("");
    expect(
      matchCountLabel(countMatches(state, new SearchQuery({ search: "(", regexp: true }))),
    ).toBe("");
  });

  it("9,999 件を超えたら 9999+ と出し、10,000 件目より後ろの一致の番号は ? にする（EDIT-032）", () => {
    const doc = "a".repeat(10_000);
    const { state, query } = stateWith(doc, "a");
    expect(matchCountLabel(countMatches(state, query))).toBe("?/9999+");
    const first = EditorState.create({ doc, selection: { anchor: 0, head: 1 } });
    expect(matchCountLabel(countMatches(first, query))).toBe("1/9999+");
    const last = EditorState.create({ doc, selection: { anchor: 9_999, head: 10_000 } });
    expect(matchCountLabel(countMatches(last, query))).toBe("?/9999+");
    const exact = EditorState.create({ doc: "a".repeat(MATCH_COUNT_LIMIT) });
    expect(matchCountLabel(countMatches(exact, query))).toBe("?/9999");
  });

  it("欄の数は aria-live=polite を持ち、Enter で番号が進み、入力を変えると数え直す（EDIT-026）", () => {
    const { root, view } = setup("りんご\n".repeat(12));
    openFind(view, false);
    const count = root.querySelector(".cm-search-count")!;
    expect(count.getAttribute("aria-live")).toBe("polite");
    expect(count.textContent).toBe("");
    fill(root, "search", "りんご");
    expect(count.textContent).toBe("?/12");
    const input = field(root, "search")!;
    press(input, "Enter");
    press(input, "Enter");
    press(input, "Enter");
    expect(count.textContent).toBe("3/12");
    fill(root, "search", "ぶどう");
    expect(count.textContent).toBe("一致なし");
    fill(root, "search", "");
    expect(count.textContent).toBe("");
  });

  it("エージェントの編集で一致が増えたら数え直す（EDIT-030）", () => {
    const { root, view, doc, ytext } = setup("りんご りんご りんご\n");
    openFind(view, false);
    fill(root, "search", "りんご");
    expect(countText(root)).toBe("?/3");
    doc.transact(() => ytext.insert(ytext.length, "りんご"), "agent");
    expect(countText(root)).toBe("?/4");
  });
});

describe("置換の文字", () => {
  it("$1〜$9 を括弧の部分、$& を一致の全体、$$ を $ にする", () => {
    const match = /(り)(ん)?ご/.exec("りご")!;
    expect(expandReplacement("$1-$&", /(り)んご/.exec("りんご")!)).toBe("り-りんご");
    expect(expandReplacement("$2|$$|$3", match)).toBe("|$|$3");
    expect(expandReplacement("$10", /(x)/.exec("x")!)).toBe("x0");
  });
});

describe("検索の欄を出す", () => {
  it("Cmd+Option+F で置換の欄を出し、検索の入力欄にフォーカスを置く。Cmd+F だけでは出さない（EDIT-023）", () => {
    const a = setup("りんご\n");
    openFind(a.view, true);
    expect(field(a.root, "search")?.placeholder).toBe("検索");
    expect(field(a.root, "replace")?.placeholder).toBe("置換");
    const buttons = Array.from(
      a.root.querySelectorAll(".cm-search-replace button"),
      (b) => b.textContent,
    );
    expect(buttons).toEqual(["置換", "すべて置換"]);
    expect(document.activeElement).toBe(field(a.root, "search"));

    const b = setup("りんご\n");
    openFind(b.view, false);
    expect(field(b.root, "search")?.value).toBe("");
    expect(field(b.root, "replace")).toBeNull();
  });

  it("Cmd+F は置換の欄が出ていれば出したままにし、閉じてから開き直すと検索だけにする", () => {
    const { root, view } = setup("りんご\n");
    openFind(view, true);
    openFind(view, false);
    expect(field(root, "replace")).not.toBeNull();
    press(field(root, "search")!, "Escape");
    expect(searchPanelOpen(view.state)).toBe(false);
    openFind(view, false);
    expect(field(root, "replace")).toBeNull();
  });

  it("1 行の中の選択は検索の入力に入れて全体を選び、複数の行の選択では入力を変えない（EDIT-029）", () => {
    const { root, view } = setup("みかん\nりんご\n");
    view.dispatch({ selection: { anchor: 0, head: 3 } });
    openFind(view, false);
    const input = field(root, "search")!;
    expect(input.value).toBe("みかん");
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, 3]);

    view.focus();
    view.dispatch({ selection: { anchor: 1, head: 6 } });
    openFind(view, false);
    expect(input.value).toBe("みかん");
  });

  it("選択の文字の \\n は読み替えず、書いたとおりに探す", () => {
    const { view } = setup("a\\nb\n");
    view.dispatch({ selection: { anchor: 0, head: 4 } });
    openFind(view, false);
    expect(getSearchQuery(view.state).search).toBe("a\\nb");
    view.dispatch({ selection: { anchor: 5 } });
    findNextMatch(view);
    expect(selected(view)).toEqual([0, 4]);
  });
});

describe("次を検索・前を検索・選択部分を検索に使用", () => {
  it("欄を閉じたあとも最後の入力で次・前に移り、端では反対の端に回る（EDIT-027）", () => {
    const { root, view } = setup("りんご a りんご b りんご\n");
    openFind(view, false);
    fill(root, "search", "りんご");
    press(field(root, "search")!, "Enter");
    expect(selected(view)).toEqual([0, 3]);
    press(field(root, "search")!, "Escape");
    expect(searchPanelOpen(view.state)).toBe(false);
    findNextMatch(view);
    expect(selected(view)).toEqual([6, 9]);
    findPreviousMatch(view);
    expect(selected(view)).toEqual([0, 3]);
    findPreviousMatch(view);
    expect(selected(view)).toEqual([12, 15]);
    expect(searchPanelOpen(view.state)).toBe(false);
  });

  it("まだ検索していないときは選択範囲を変えず、欄も出さない（EDIT-027）", () => {
    const { view } = setup("りんご a りんご\n");
    view.dispatch({ selection: { anchor: 2 } });
    findNextMatch(view);
    findPreviousMatch(view);
    expect(selected(view)).toEqual([2, 2]);
    expect(searchPanelOpen(view.state)).toBe(false);
  });

  it("Cmd+E は欄を出さずに選択の文字を検索の入力にし、空の選択では変えない（EDIT-028）", () => {
    const { root, view } = setup("ばなな x ばなな\n");
    view.dispatch({ selection: { anchor: 0, head: 3 } });
    useSelectionForFind(view);
    expect(searchPanelOpen(view.state)).toBe(false);
    findNextMatch(view);
    expect(selected(view)).toEqual([6, 9]);
    view.dispatch({ selection: { anchor: 1 } });
    useSelectionForFind(view);
    expect(getSearchQuery(view.state).search).toBe("ばなな");
    openFind(view, false);
    expect(field(root, "search")?.value).toBe("ばなな");
  });

  it("Cmd+E は欄が出ていれば入力欄の中身を変える", () => {
    const { root, view } = setup("ばなな x\n");
    openFind(view, false);
    view.dispatch({ selection: { anchor: 0, head: 3 } });
    useSelectionForFind(view);
    expect(field(root, "search")?.value).toBe("ばなな");
  });
});

describe("置換", () => {
  it("「すべて置換」は全部を置き換えて 1 回の取り消しで戻り、カーソルは最後の箇所の後ろ（EDIT-024）", () => {
    const { root, view, ytext, handle } = setup("りんご a りんご b りんご\n");
    openFind(view, true);
    fill(root, "search", "りんご");
    fill(root, "replace", "みかん");
    root.querySelector<HTMLButtonElement>(".cm-search button[name=replaceAll]")!.click();
    expect(ytext.toString()).toBe("みかん a みかん b みかん\n");
    expect(selected(view)).toEqual([15, 15]);
    expect(countText(root)).toBe("一致なし");
    handle.undo();
    expect(ytext.toString()).toBe("りんご a りんご b りんご\n");
  });

  it("置換の入力欄の Cmd+Enter でもすべて置換する（EDIT-024）", () => {
    const { root, view, ytext } = setup("りんご りんご りんご\n");
    openFind(view, true);
    fill(root, "search", "りんご");
    fill(root, "replace", "みかん");
    press(field(root, "replace")!, "Enter", { metaKey: true });
    expect(ytext.toString()).toBe("みかん みかん みかん\n");
  });

  it("「置換」は一致を 1 つずつ置き換えて次を選び、1 回ごとに取り消せる。正規表現の参照も入れる（EDIT-025）", () => {
    const { root, view, ytext, handle } = setup("りんご りんご りんご\n");
    openFind(view, true);
    fill(root, "search", "りんご");
    fill(root, "replace", "みかん");
    root.querySelector<HTMLButtonElement>(".cm-search button[name=replace]")!.click();
    expect(ytext.toString()).toBe("みかん りんご りんご\n");
    expect(selected(view)).toEqual([4, 7]);
    press(field(root, "replace")!, "Enter");
    expect(ytext.toString()).toBe("みかん みかん りんご\n");
    expect(selected(view)).toEqual([8, 11]);
    handle.undo();
    expect(ytext.toString()).toBe("みかん りんご りんご\n");

    root.querySelector<HTMLInputElement>(".cm-search input[name=re]")!.click();
    fill(root, "search", "(り)んご");
    fill(root, "replace", "$1-$&");
    press(field(root, "replace")!, "Enter", { ctrlKey: true });
    expect(ytext.toString()).toBe("みかん り-りんご り-りんご\n");
  });

  it("選択が一致でなければ選択の後ろの最初の一致を、なければ先頭からの最初の一致を置き換える", () => {
    const { view, ytext } = setup("ab x ab\n");
    view.dispatch({
      selection: { anchor: 3 },
      effects: setSearchQuery.of(new SearchQuery({ search: "ab", replace: "Z", literal: true })),
    });
    openFind(view, true);
    root(view).querySelector<HTMLButtonElement>("button[name=replace]")!.click();
    expect(ytext.toString()).toBe("ab x Z\n");
    expect(selected(view)).toEqual([0, 2]);
    root(view).querySelector<HTMLButtonElement>("button[name=replace]")!.click();
    expect(ytext.toString()).toBe("Z x Z\n");
    // 一致がなくなったら、置き換えた箇所の後ろにカーソルを置く。
    expect(selected(view)).toEqual([1, 1]);
  });

  it("正規表現でなければ置換の入力をそのまま入れ、空なら一致を消す", () => {
    const { root: r, view, ytext } = setup("a.b a.b\n");
    openFind(view, true);
    fill(r, "search", "a.b");
    fill(r, "replace", "$&\\n");
    r.querySelector<HTMLButtonElement>("button[name=replaceAll]")!.click();
    expect(ytext.toString()).toBe("$&\\n $&\\n\n");
    fill(r, "search", "$&\\n");
    fill(r, "replace", "");
    r.querySelector<HTMLButtonElement>("button[name=replaceAll]")!.click();
    expect(ytext.toString()).toBe(" \n");
  });

  it("続けて打った文字と置換は別々に取り消す", () => {
    const { root: r, view, ytext, handle } = setup("りんご\n");
    view.dispatch({ changes: { from: 0, insert: "x" }, userEvent: "input.type" });
    openFind(view, true);
    fill(r, "search", "りんご");
    fill(r, "replace", "みかん");
    r.querySelector<HTMLButtonElement>("button[name=replaceAll]")!.click();
    expect(ytext.toString()).toBe("xみかん\n");
    handle.undo();
    expect(ytext.toString()).toBe("xりんご\n");
  });

  it("検索の入力が空・一致がないときは何もしない", () => {
    const { root: r, view, ytext } = setup("りんご\n");
    openFind(view, true);
    fill(r, "replace", "みかん");
    r.querySelector<HTMLButtonElement>("button[name=replaceAll]")!.click();
    r.querySelector<HTMLButtonElement>("button[name=replace]")!.click();
    fill(r, "search", "ぶどう");
    r.querySelector<HTMLButtonElement>("button[name=replaceAll]")!.click();
    expect(ytext.toString()).toBe("りんご\n");
  });

  it("IME の変換中の Enter では置換しない", () => {
    const { root: r, view, ytext } = setup("りんご\n");
    openFind(view, true);
    fill(r, "search", "りんご");
    fill(r, "replace", "みかん");
    const event = press(field(r, "replace")!, "Enter", { keyCode: 229 });
    expect(event.defaultPrevented).toBe(false);
    expect(ytext.toString()).toBe("りんご\n");
  });
});

function root(view: EditorView): HTMLElement {
  return view.dom;
}
