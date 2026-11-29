import { afterEach, describe, expect, it, vi } from "vitest";
import { agentEditMark, createTabBar, folderSuffixes } from "./tab-bar";
import { tabInfo } from "./test-support";

afterEach(() => {
  document.body.replaceChildren();
});

describe("folderSuffixes", () => {
  it("同じ名前のタブがなければ何も足さない", () => {
    expect(folderSuffixes(["/u/a.md", "/u/b.md"])).toEqual(["", ""]);
  });

  it("同じ名前のタブには親フォルダの名前を足す（APP-043）", () => {
    expect(folderSuffixes(["/u/x/a.md", "/u/y/a.md", "/u/b.md"])).toEqual(["x", "y", ""]);
  });

  it("名称未設定の文書（パスがない）には何も足さず、ほかのタブと比べない", () => {
    expect(folderSuffixes(["/u/x/a.md", null, "/u/y/a.md", null])).toEqual(["x", "", "y", ""]);
  });

  it("親フォルダの名前も同じなら、違いが出るまで上のフォルダの名前をつなぐ", () => {
    expect(folderSuffixes(["/u/x/notes/a.md", "/u/y/notes/a.md", "/u/z/a.md"])).toEqual([
      "x/notes",
      "y/notes",
      "z",
    ]);
  });
});

describe("createTabBar", () => {
  const setup = () => {
    const onSelect = vi.fn();
    const onClose = vi.fn();
    const bar = createTabBar({ onSelect, onClose });
    document.body.append(bar.element);
    return { bar, onSelect, onClose };
  };

  it("tablist の中に tab を並べ、選んでいるタブだけ aria-selected にする（APP-054）", () => {
    const { bar } = setup();
    bar.render([tabInfo("doc-1", "a.md", "/u/a.md"), tabInfo("doc-2", "b.md", "/u/b.md")], "doc-2");

    expect(bar.element.getAttribute("role")).toBe("tablist");
    const tabs = Array.from(bar.element.children) as HTMLElement[];
    expect(tabs.map((t) => t.getAttribute("role"))).toEqual(["tab", "tab"]);
    expect(tabs.map((t) => t.getAttribute("aria-selected"))).toEqual(["false", "true"]);
    expect(tabs.map((t) => t.title)).toEqual(["/u/a.md", "/u/b.md"]);
    expect(tabs[0].querySelector(".tab-close")!.getAttribute("aria-label")).toBe("a.md を閉じる");
  });

  it("名称未設定の文書のタブは、名前を出し、ツールチップに「まだ保存していません」を出す（FILE-233）", () => {
    const { bar } = setup();
    bar.render(
      [tabInfo("doc-1", "名称未設定", null), tabInfo("doc-2", "名称未設定 2", null)],
      "doc-1",
    );

    const [first, second] = Array.from(bar.element.children) as HTMLElement[];
    expect(first.querySelector(".tab-name")!.textContent).toBe("名称未設定");
    expect(first.querySelector(".tab-folder")!.textContent).toBe("");
    expect([first.title, second.title]).toEqual(["まだ保存していません", "まだ保存していません"]);
    expect(second.querySelector(".tab-close")!.getAttribute("aria-label")).toBe(
      "名称未設定 2 を閉じる",
    );
  });

  it("未保存のタブは読み上げの名前に「未保存」を入れ、印を付ける（APP-061・APP-054）", () => {
    const { bar } = setup();
    bar.render([{ ...tabInfo("doc-1", "a.md"), dirty: true }, tabInfo("doc-2", "b.md")], "doc-1");

    const [a, b] = Array.from(bar.element.children) as HTMLElement[];
    expect(a.getAttribute("aria-label")).toBe("a.md 未保存");
    expect(a.hasAttribute("data-dirty")).toBe(true);
    expect(b.getAttribute("aria-label")).toBe("b.md");
    expect(b.hasAttribute("data-dirty")).toBe(false);

    bar.render([tabInfo("doc-1", "a.md"), tabInfo("doc-2", "b.md")], "doc-1");
    expect(a.hasAttribute("data-dirty")).toBe(false);
    expect(bar.element.firstElementChild).toBe(a);
  });

  it("選んでいないタブの印は名前の左に丸で出し、読み上げの名前に足す。タブがなくなったら忘れる（AGENT-039・AGENT-043）", () => {
    const { bar } = setup();
    const tabs = [tabInfo("doc-1", "a.md"), { ...tabInfo("doc-2", "b.md"), dirty: true }];
    bar.render(tabs, "doc-1");
    const b = bar.tab("doc-2")!;
    const dot = b.querySelector<HTMLElement>(".tab-agent-mark")!;
    expect(b.firstElementChild).toBe(dot);
    expect(dot.hidden).toBe(true);
    expect(dot.getAttribute("aria-hidden")).toBe("true");

    bar.setMark(
      "doc-2",
      agentEditMark({ agentName: "アプリの外", external: true, color: "#4b5563" }),
    );
    expect(dot.hidden).toBe(false);
    expect(dot.style.backgroundColor).toBe("rgb(75, 85, 99)");
    expect(dot.title).toBe("アプリの外で変更されました");
    expect(b.getAttribute("aria-label")).toBe("b.md 未保存 エージェントの編集あり");
    // 出し直しても印は残る。
    bar.render(tabs, "doc-1");
    expect(dot.hidden).toBe(false);

    bar.setMark("doc-2", null);
    expect(dot.hidden).toBe(true);
    expect(b.getAttribute("aria-label")).toBe("b.md 未保存");

    bar.setMark("doc-2", agentEditMark({ agentName: "A", external: false, color: "#2563eb" }));
    expect(dot.title).toBe("A が編集しました");
    bar.render([tabInfo("doc-1", "a.md")], "doc-1");
    bar.render(tabs, "doc-1");
    expect(bar.tab("doc-2")!.querySelector<HTMLElement>(".tab-agent-mark")!.hidden).toBe(true);
  });

  it("同じ名前のタブにはフォルダの名前を足し、閉じるボタンの名前にも入れる（APP-043）", () => {
    const { bar } = setup();
    bar.render(
      [tabInfo("doc-1", "a.md", "/u/x/a.md"), tabInfo("doc-2", "a.md", "/u/y/a.md")],
      "doc-1",
    );

    const tabs = Array.from(bar.element.children) as HTMLElement[];
    expect(tabs.map((t) => t.textContent?.replace(/[●×]/g, ""))).toEqual(["a.md — x", "a.md — y"]);
    expect(tabs.map((t) => t.querySelector(".tab-folder")!.textContent)).toEqual([" — x", " — y"]);
    expect(tabs[1].querySelector(".tab-close")!.getAttribute("aria-label")).toBe(
      "a.md — y を閉じる",
    );
  });

  it("押すと選び、閉じるボタン・中ボタンでは閉じる（閉じるボタンでは選ばない）", () => {
    const { bar, onSelect, onClose } = setup();
    bar.render([tabInfo("doc-1"), tabInfo("doc-2", "b.md")], "doc-1");
    const [a, b] = Array.from(bar.element.children) as HTMLElement[];

    b.click();
    a.querySelector<HTMLButtonElement>(".tab-close")!.click();
    b.dispatchEvent(new MouseEvent("auxclick", { button: 1, bubbles: true }));
    b.dispatchEvent(new MouseEvent("auxclick", { button: 2, bubbles: true }));

    expect(onSelect.mock.calls).toEqual([["doc-2"]]);
    expect(onClose.mock.calls).toEqual([["doc-1"], ["doc-2"]]);
  });

  it("なくなったタブを消し、並びを本体の順にする", () => {
    const { bar } = setup();
    bar.render([tabInfo("doc-1"), tabInfo("doc-2", "b.md"), tabInfo("doc-3", "c.md")], "doc-1");
    const c = bar.tab("doc-3");

    bar.render([tabInfo("doc-3", "c.md"), tabInfo("doc-1")], "doc-3");

    expect(Array.from(bar.element.children)).toEqual([c, bar.tab("doc-1")]);
    expect(bar.tab("doc-2")).toBeUndefined();
  });

  it("マウスの縦のホイールで列を横にスクロールする（APP-055）", () => {
    const { bar } = setup();
    const wheel = new WheelEvent("wheel", { deltaY: 40, cancelable: true });

    bar.element.dispatchEvent(wheel);

    expect(bar.element.scrollLeft).toBe(40);
    expect(wheel.defaultPrevented).toBe(true);
    const sideways = new WheelEvent("wheel", { deltaX: 10, deltaY: 3, cancelable: true });
    bar.element.dispatchEvent(sideways);
    expect(sideways.defaultPrevented).toBe(false);
  });

  it("選んだタブを見える位置までスクロールする（APP-055）", () => {
    const { bar } = setup();
    const scrolled: string[] = [];
    HTMLElement.prototype.scrollIntoView = function (this: HTMLElement) {
      scrolled.push(this.dataset.documentId ?? "");
    };

    bar.render([tabInfo("doc-1"), tabInfo("doc-2", "b.md")], "doc-1");
    bar.render([tabInfo("doc-1"), tabInfo("doc-2", "b.md")], "doc-1");
    bar.render([tabInfo("doc-1"), tabInfo("doc-2", "b.md")], "doc-2");

    expect(scrolled).toEqual(["doc-1", "doc-2"]);
    delete (HTMLElement.prototype as { scrollIntoView?: unknown }).scrollIntoView;
  });
});
