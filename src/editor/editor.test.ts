import { forceParsing } from "@codemirror/language";
import { openSearchPanel } from "@codemirror/search";
import type { EditorView } from "@codemirror/view";
import { type Tag, tags } from "@lezer/highlight";
import { afterEach, describe, expect, it } from "vitest";
import * as Y from "yjs";
import { DEFAULT_EDITOR_DISPLAY, type EditorDisplay } from "./display";
import { type EditorHandle, mountEditor } from "./editor";
import { listMarkTag, markdownHighlightStyle } from "./markdown";

const handles: EditorHandle[] = [];

function setup(content: string, fileName = "a.md", display?: EditorDisplay) {
  const doc = new Y.Doc();
  const ytext = doc.getText("content");
  ytext.insert(0, content);
  const root = document.createElement("div");
  document.body.append(root);
  const handle = mountEditor(root, { ytext, fileName, display });
  handles.push(handle);
  return { doc, ytext, root, handle, view: handle.view };
}

/** 人間が打ったのと同じ形で、カーソルの位置に文字を入れる。 */
function type(view: EditorView, text: string) {
  const pos = view.state.selection.main.head;
  view.dispatch({
    changes: { from: pos, insert: text },
    selection: { anchor: pos + text.length },
    userEvent: "input.type",
  });
}

const isMac = /Mac/.test(navigator.platform);
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/**
 * 構文の解析を文書の終わりまで済ませ、ハイライトを描き直させる。
 * CodeMirror は開いた直後の解析に 20 ミリ秒の予算しか使わず、残りは後から少しずつ解析する。
 * 負荷が高いと開いた直後は文書の途中までしか解析されていないため、ハイライトを確かめる前に呼ぶ。
 * 時間の予算は解析が済むまでの上限で、済めばすぐに戻る。
 */
function parseAll(view: EditorView) {
  expect(forceParsing(view, view.state.doc.length, 10_000)).toBe(true);
}

function classOf(tag: Tag) {
  const cls = markdownHighlightStyle.style([tag]);
  if (!cls) throw new Error("ハイライトのクラスがない");
  return cls;
}

afterEach(() => {
  for (const handle of handles.splice(0)) handle.destroy();
  document.body.replaceChildren();
});

describe("mountEditor の表示", () => {
  const content =
    "# 見出し1\n## 見出し2\n本文 **強調** *斜体*\n- 項目\n\n`code` [リンク](https://example.com)\n";

  it.each(["a.md", "A.MD", "b.markdown"])("%s では Markdown の書式をハイライトする", (fileName) => {
    const { root, view } = setup(content, fileName);
    parseAll(view);
    const textOf = (tag: Tag) =>
      Array.from(root.querySelectorAll(`.${classOf(tag)}`), (el) => el.textContent).join("");

    expect(textOf(tags.heading1)).toContain("見出し1");
    expect(textOf(tags.heading2)).toContain("見出し2");
    expect(textOf(tags.strong)).toContain("強調");
    expect(textOf(tags.emphasis)).toContain("斜体");
    expect(textOf(listMarkTag)).toBe("-");
    expect(textOf(tags.monospace)).toContain("code");
    expect(textOf(tags.link)).toContain("リンク");
  });

  it("c.txt ではハイライトしない", () => {
    const { root } = setup(content, "c.txt");
    expect(root.querySelector(`.${classOf(tags.heading1)}`)).toBeNull();
    expect(root.querySelector(`.${classOf(tags.strong)}`)).toBeNull();
  });

  it("ファイル名が変わったら、拡張子でハイライトの有無を決め直す", () => {
    const { root, handle, view } = setup(content, "a.csv");
    expect(root.querySelector(`.${classOf(tags.heading1)}`)).toBeNull();
    handle.setFileName("a.md");
    parseAll(view);
    expect(root.querySelector(`.${classOf(tags.heading1)}`)).not.toBeNull();
    handle.setFileName("a.csv");
    expect(root.querySelector(`.${classOf(tags.heading1)}`)).toBeNull();
  });

  it("見出しの大きさは本文に対して h1 1.6 倍・h2 1.4 倍・h3 1.2 倍・h4 1.0 倍で太字", () => {
    const rules = markdownHighlightStyle.module?.getRules() ?? "";
    const rule = (tag: Tag) => rules.split("}").find((r) => r.includes(`.${classOf(tag)}`)) ?? "";
    expect(rule(tags.heading1)).toMatch(/font-size:\s*1\.6em/);
    expect(rule(tags.heading2)).toMatch(/font-size:\s*1\.4em/);
    expect(rule(tags.heading3)).toMatch(/font-size:\s*1\.2em/);
    expect(rule(tags.heading4)).toMatch(/font-size:\s*1em/);
    for (const tag of [tags.heading1, tags.heading2, tags.heading3, tags.heading4]) {
      expect(rule(tag)).toMatch(/font-weight:\s*bold/);
    }
  });

  it("末尾が改行の文書では、最後の改行の後の空の行にも行番号が出て 1・2・3・4 になる", () => {
    const { root } = setup("一\n二\n三\n", "c.txt");
    // 行番号の欄の幅を決める見えない要素（cm-gutterElement の最初の要素）は除く。
    const numbers = Array.from(
      root.querySelectorAll<HTMLElement>(".cm-lineNumbers .cm-gutterElement"),
      (gutter) => gutter.textContent,
    ).filter((text, i) => i > 0 && text !== "");
    expect(numbers).toEqual(["1", "2", "3", "4"]);
  });

  it("長い行を折り返す", () => {
    const { root } = setup("長い行", "c.txt");
    expect(root.querySelector(".cm-lineWrapping")).not.toBeNull();
  });

  it("lineWrapping が false なら折り返さず、当て直すとカーソルと内容を変えずに切り替わる", () => {
    const { root, handle, view } = setup("一\n二\n", "c.txt", {
      ...DEFAULT_EDITOR_DISPLAY,
      lineWrapping: false,
    });
    expect(root.querySelector(".cm-lineWrapping")).toBeNull();
    view.dispatch({ selection: { anchor: 3 } });

    handle.setDisplay(DEFAULT_EDITOR_DISPLAY);
    expect(root.querySelector(".cm-lineWrapping")).not.toBeNull();
    handle.setDisplay({ ...DEFAULT_EDITOR_DISPLAY, lineWrapping: false });
    expect(root.querySelector(".cm-lineWrapping")).toBeNull();
    expect(view.state.selection.main.head).toBe(3);
    expect(view.state.doc.toString()).toBe("一\n二\n");
  });

  it("本文の文字の種類と大きさは設定に従い、当て直すと変わる。行の高さは 1.6 倍", () => {
    const { handle, view } = setup("本文\n", "c.txt");
    expect(getComputedStyle(view.dom).fontSize).toBe("14px");
    expect(getComputedStyle(view.scrollDOM).fontFamily).toBe("ui-monospace, monospace");

    handle.setDisplay({ ...DEFAULT_EDITOR_DISPLAY, editorFontFamily: "Menlo", editorFontSize: 16 });

    expect(getComputedStyle(view.dom).fontSize).toBe("16px");
    expect(getComputedStyle(view.scrollDOM).lineHeight).toBe("25.6px");
    expect(getComputedStyle(view.scrollDOM).fontFamily).toBe("Menlo, monospace");
  });
});

describe("mountEditor の検索", () => {
  it("検索の欄は空のとき「検索」と出し、置換の欄は出さない", () => {
    const { root, view } = setup("りんご\n");
    openSearchPanel(view);

    const field = root.querySelector<HTMLInputElement>(".cm-search input[name=search]");
    expect(field?.placeholder).toBe("検索");
    expect(field?.value).toBe("");
    expect(root.querySelector(".cm-search input[name=replace]")).toBeNull();
    expect(root.querySelector(".cm-search button[name=replace]")).toBeNull();
    expect(root.querySelector(".cm-search button[name=replaceAll]")).toBeNull();

    const buttons = Array.from(root.querySelectorAll(".cm-search button.cm-button"), (b) =>
      b.textContent?.trim(),
    );
    expect(buttons).toEqual(["次へ", "前へ", "すべて選択"]);
    const labels = Array.from(root.querySelectorAll(".cm-search label"), (l) => l.textContent);
    expect(labels).toEqual(["大文字と小文字を区別", "正規表現", "単語単位"]);
    expect(root.querySelector(".cm-search button[name=close]")?.getAttribute("aria-label")).toBe(
      "閉じる",
    );
  });

  it("Enter で次、Shift+Enter で前の一致に移り、端では反対の端に回る。Esc で閉じる", () => {
    const { root, view } = setup("りんご a りんご b りんご\n");
    const starts = [0, 6, 12];
    openSearchPanel(view);
    const field = root.querySelector<HTMLInputElement>(".cm-search input[name=search]")!;
    field.value = "りんご";
    field.dispatchEvent(new Event("change"));

    const press = (key: string, shiftKey = false) =>
      field.dispatchEvent(
        new KeyboardEvent("keydown", {
          key,
          keyCode: key === "Enter" ? 13 : key === "Escape" ? 27 : 0,
          shiftKey,
          bubbles: true,
        }),
      );
    const at = () => starts.indexOf(view.state.selection.main.from);

    press("Enter");
    expect(at()).toBe(0);
    press("Enter");
    expect(at()).toBe(1);
    press("Enter", true);
    expect(at()).toBe(0);
    press("Enter", true);
    expect(at()).toBe(2);
    press("Enter");
    expect(at()).toBe(0);

    press("Escape");
    expect(root.querySelector(".cm-search")).toBeNull();
  });

  it("IME の変換を確定した Enter（keyCode 229）では一致に移らない", () => {
    const { root, view } = setup("りんご a りんご b りんご\n");
    openSearchPanel(view);
    const field = root.querySelector<HTMLInputElement>(".cm-search input[name=search]")!;
    field.value = "りんご";
    field.dispatchEvent(new Event("change"));
    const before = view.state.selection.main.from;

    const event = new KeyboardEvent("keydown", {
      key: "Enter",
      keyCode: 229,
      bubbles: true,
      cancelable: true,
    });
    field.dispatchEvent(event);

    expect(view.state.selection.main.from).toBe(before);
    expect(event.defaultPrevented).toBe(false);
  });
});

describe("mountEditor の人間の取り消し", () => {
  it("打った文字は Y.Text に入り、undo で消え、redo で戻る", () => {
    const { ytext, view, handle } = setup("");
    type(view, "あいう");
    expect(ytext.toString()).toBe("あいう");

    expect(handle.undo()).toBe(true);
    expect(ytext.toString()).toBe("");
    expect(view.state.doc.toString()).toBe("");

    expect(handle.redo()).toBe(true);
    expect(ytext.toString()).toBe("あいう");
  });

  it("0.5 秒以上あけて打った文字は別に戻り、続けて打った文字はまとめて戻る", async () => {
    const { ytext, view, handle } = setup("");
    type(view, "a");
    await wait(600);
    type(view, "b");
    handle.undo();
    expect(ytext.toString()).toBe("a");

    type(view, "a");
    type(view, "b");
    type(view, "c");
    expect(ytext.toString()).toBe("aabc");
    handle.undo();
    expect(ytext.toString()).toBe("a");
  });

  it("エディタの外から Y.Text に入った変更は戻さない", () => {
    const { doc, ytext, view, handle } = setup("");
    type(view, "人間");
    doc.transact(() => ytext.insert(ytext.length, "エージェント"), "agent");
    ytext.insert(0, "外部");
    expect(view.state.doc.toString()).toBe("外部人間エージェント");

    handle.undo();
    expect(ytext.toString()).toBe("外部エージェント");
    expect(handle.undo()).toBe(false);
    expect(ytext.toString()).toBe("外部エージェント");
  });

  it("Cmd+Z・Cmd+Shift+Z のキーで取り消し・やり直しをする", () => {
    const { ytext, view } = setup("");
    type(view, "x");
    const key = (shiftKey: boolean) => {
      const event = new KeyboardEvent("keydown", {
        key: shiftKey ? "Z" : "z",
        // CodeMirror の Mod は macOS では Cmd、それ以外（jsdom の既定）では Ctrl。
        metaKey: isMac,
        ctrlKey: !isMac,
        shiftKey,
        bubbles: true,
      });
      // Shift 付きのキーは keyCode から元のキー（z）を引くので、keyCode も入れる。
      Object.defineProperty(event, "keyCode", { value: 90 });
      view.contentDOM.dispatchEvent(event);
    };
    key(false);
    expect(ytext.toString()).toBe("");
    key(true);
    expect(ytext.toString()).toBe("x");
  });

  it("destroy のあとは取り消しの履歴が捨てられる", () => {
    const { ytext, view, handle } = setup("");
    type(view, "x");
    handle.destroy();
    handles.splice(handles.indexOf(handle), 1);
    expect(handle.undo()).toBe(false);
    expect(ytext.toString()).toBe("x");
  });
});

describe("Tab", () => {
  const pressTab = (view: EditorView) =>
    view.contentDOM.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Tab", code: "Tab", bubbles: true, cancelable: true }),
    );

  it("カーソルの位置にタブの文字を入れ、選択はタブの文字に置き換える。フォーカスはエディタに残る（EDIT-035）", () => {
    const { view, ytext } = setup("ab\n");
    view.focus();
    view.dispatch({ selection: { anchor: 1 } });

    pressTab(view);
    expect(ytext.toString()).toBe("a\tb\n");
    expect(view.state.selection.main.head).toBe(2);
    expect(view.hasFocus).toBe(true);

    view.dispatch({ selection: { anchor: 0, head: 3 } });
    pressTab(view);
    expect(ytext.toString()).toBe("\t\n");
  });
});
