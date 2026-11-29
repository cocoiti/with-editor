import { afterEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { fakeTimers } from "../document/test-support";
import {
  createPreview,
  DEFAULT_EDITOR_PERCENT,
  nextPreviewMode,
  PREVIEW_LABEL,
  SEPARATOR_LABEL,
} from "./preview";
import { EMPTY_MESSAGE, SOURCE_LINE_ATTRIBUTE, TOO_LARGE_MESSAGE } from "./render";
import { RENDER_DEBOUNCE_MS } from "./schedule";

function setup(content: string) {
  const doc = new Y.Doc();
  const ytext = doc.getText("content");
  ytext.insert(0, content);
  const host = document.createElement("div");
  const editor = document.createElement("div");
  host.append(editor);
  document.body.append(host);
  const timers = fakeTimers();
  const preview = createPreview({ host, editor, ytext, setTimer: timers.setTimer });
  preview.activate();
  return { doc, ytext, host, editor, timers, preview };
}

const message = (preview: ReturnType<typeof setup>["preview"]) =>
  preview.pane.querySelector<HTMLElement>(".preview-message")!;

afterEach(() => {
  document.body.replaceChildren();
});

describe("nextPreviewMode", () => {
  it("チェックの付いた項目なら「エディタだけ」、ほかはその項目の状態", () => {
    expect(nextPreviewMode("editor", "split")).toBe("split");
    expect(nextPreviewMode("split", "split")).toBe("editor");
    expect(nextPreviewMode("split", "only")).toBe("only");
    expect(nextPreviewMode("only", "only")).toBe("editor");
    expect(nextPreviewMode("only", "split")).toBe("split");
  });
});

describe("createPreview", () => {
  it("エディタの右に境目と欄を並べ、読み上げの役割と名前を付ける", () => {
    const { host, editor, preview } = setup("# a\n");
    expect(Array.from(host.children)).toEqual([editor, preview.separator, preview.pane]);
    expect(preview.pane.getAttribute("role")).toBe("region");
    expect(preview.pane.getAttribute("aria-label")).toBe(PREVIEW_LABEL);
    expect(preview.pane.tabIndex).toBe(0);
    const sep = preview.separator;
    expect(sep.getAttribute("role")).toBe("separator");
    expect(sep.getAttribute("aria-orientation")).toBe("vertical");
    expect(sep.getAttribute("aria-label")).toBe(SEPARATOR_LABEL);
    expect([sep.getAttribute("aria-valuemin"), sep.getAttribute("aria-valuemax")]).toEqual([
      "20",
      "80",
    ]);
    expect(sep.getAttribute("aria-valuenow")).toBe("50");
    expect(preview.mode).toBe("editor");
    expect(preview.pane.hidden).toBe(true);
    expect(sep.hidden).toBe(true);
  });

  it("「プレビューだけ」ではエディタを隠し、境目を出さない", () => {
    const { editor, preview } = setup("# a\n");
    preview.setMode("only");
    expect(editor.style.display).toBe("none");
    expect(preview.separator.hidden).toBe(true);
    expect(preview.pane.hidden).toBe(false);
    preview.setMode("split");
    expect(editor.style.display).toBe("");
    expect(preview.separator.hidden).toBe(false);
  });

  it("境目は ← → で 5% ずつ動き、20%〜80% で止まり、ダブルクリックで 1:1 に戻る（PREVIEW-011）", () => {
    const { host, preview } = setup("# a\n");
    preview.setMode("split");
    const key = (key: string) =>
      preview.separator.dispatchEvent(new KeyboardEvent("keydown", { key, cancelable: true }));
    key("ArrowRight");
    key("ArrowRight");
    expect(preview.percent).toBe(60);
    expect(preview.separator.getAttribute("aria-valuenow")).toBe("60");
    expect(host.style.getPropertyValue("--editor-ratio")).toBe("0.6");
    for (let i = 0; i < 10; i++) key("ArrowRight");
    expect(preview.percent).toBe(80);
    for (let i = 0; i < 20; i++) key("ArrowLeft");
    expect(preview.percent).toBe(20);

    preview.separator.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(preview.percent).toBe(DEFAULT_EDITOR_PERCENT);
  });

  it("境目をドラッグすると、範囲の外では端で止まる（PREVIEW-011）", () => {
    const { host, preview } = setup("# a\n");
    preview.setMode("split");
    host.getBoundingClientRect = () => ({ left: 100, width: 1000 }) as DOMRect;
    const pointer = (type: string, clientX: number) => {
      const event = new MouseEvent(type, { clientX, button: 0, bubbles: true, cancelable: true });
      Object.defineProperty(event, "pointerId", { value: 1 });
      preview.separator.dispatchEvent(event);
    };
    pointer("pointerdown", 600);
    pointer("pointermove", 400);
    expect(preview.percent).toBe(30);
    pointer("pointermove", 0);
    expect(preview.percent).toBe(20);
    pointer("pointerup", 0);
    pointer("pointermove", 900);
    expect(preview.percent).toBe(20);
  });

  it("空・空白と改行だけ・大きすぎる文書では文言を出し、減ると描く（PREVIEW-012・PREVIEW-015）", async () => {
    const { ytext, timers, preview } = setup(" \n\n\t\n");
    preview.setMode("split");
    expect(message(preview).hidden).toBe(false);
    expect(message(preview).textContent).toBe(EMPTY_MESSAGE);

    ytext.delete(0, ytext.length);
    ytext.insert(0, "a".repeat(1_000_001));
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(message(preview).textContent).toBe(TOO_LARGE_MESSAGE);

    ytext.delete(0, 2);
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(message(preview).hidden).toBe(true);
    expect(preview.pane.querySelector("p")?.textContent).toHaveLength(999_999);
  });

  it("「エディタだけ」の間は描かず、出したときに今の内容で描く", async () => {
    const { ytext, timers, preview } = setup("# a\n");
    ytext.insert(ytext.length, "\n## b\n");
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(timers.pending()).toBe(0);
    expect(preview.pane.querySelector("h2")).toBeNull();
    preview.setMode("split");
    expect(preview.pane.querySelector("h2")?.textContent).toBe("b");
  });

  it("リンクを押しても移らず、見出しへのリンクは見出しを欄の上端までスクロールする（PREVIEW-008）", () => {
    const { preview } = setup("[目的へ](#目的) [外へ](https://example.com)\n\n本文\n\n## 目的\n");
    preview.setMode("split");
    let scrollTop = 0;
    Object.defineProperty(preview.pane, "scrollTop", {
      get: () => scrollTop,
      set: (value: number) => (scrollTop = value),
    });
    preview.pane.getBoundingClientRect = () => ({ top: 50 }) as DOMRect;
    const heading = preview.pane.querySelector("h2")!;
    expect(heading.id).toBe("目的");
    heading.getBoundingClientRect = () => ({ top: 50 + 2000 - scrollTop }) as DOMRect;
    const [inner, outer] = Array.from(preview.pane.querySelectorAll("a"));
    const click = (a: Element) => {
      const event = new MouseEvent("click", { bubbles: true, cancelable: true });
      a.dispatchEvent(event);
      return event.defaultPrevented;
    };

    expect(click(inner)).toBe(true);
    expect(scrollTop).toBe(2000);
    expect(click(outer)).toBe(true);
    expect(scrollTop).toBe(2000);
    expect(outer.getAttribute("title")).toBe("https://example.com");
  });

  it("描き直す前に上端にあった要素を、前に入った変更に合わせて上端に戻す（PREVIEW-013）", async () => {
    const source = Array.from(
      { length: 200 },
      (_, i) => `## 見出し${i + 1}\n\n本文${i + 1}\n`,
    ).join("\n");
    const { ytext, timers, preview } = setup(source);
    preview.setMode("only");
    // 要素の上端は、元の行の 20px ごとに並んでいることにする。
    let scrollTop = 0;
    Object.defineProperty(preview.pane, "scrollTop", {
      get: () => scrollTop,
      set: (value: number) => (scrollTop = value),
    });
    const rect = vi
      .spyOn(HTMLElement.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: HTMLElement) {
        if (this === preview.pane) return { top: 0, bottom: 600 } as DOMRect;
        const top = Number(this.getAttribute(SOURCE_LINE_ATTRIBUTE) ?? 0) * 20 - scrollTop;
        return { top, bottom: top + 20 } as DOMRect;
      });
    const heading = () =>
      Array.from(preview.pane.querySelectorAll("h2")).find((h) => h.textContent === "見出し100")!;
    scrollTop = heading().getBoundingClientRect().top;
    expect(heading().getBoundingClientRect().top).toBe(0);

    const lines = Array.from({ length: 30 }, (_, i) => `段落${i}`).join("\n");
    ytext.insert(0, `${lines}\n\n`);
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(heading().getBoundingClientRect().top).toBe(0);
    expect(scrollTop).toBeGreaterThan(0);
    rect.mockRestore();
  });
});
