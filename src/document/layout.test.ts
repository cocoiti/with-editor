import { describe, expect, it } from "vitest";
import { createDocumentLayout, createTabParts } from "./layout";

describe("createDocumentLayout", () => {
  it("タブの列・帯の欄・エディタ・右の欄・下端の欄の順に並べ、右の欄は隠している（APP-049）", () => {
    const layout = createDocumentLayout();
    const parts = createTabParts();

    layout.showTab(parts);
    const dropFrame = layout.element.querySelector(".document-drop-frame");

    // 隠している右の欄は文書から外す（切り替えの tablist がタブの列と並んで残らない）。
    expect(layout.side.hidden).toBe(true);
    expect(layout.side.isConnected).toBe(false);
    expect(Array.from(layout.element.children)).toEqual([
      layout.tabBar,
      parts.banners,
      parts.editor,
      layout.statusBar,
      dropFrame,
    ]);
    expect(Array.from(layout.side.children)).toEqual([layout.switcher, layout.sideContent]);
    expect(Array.from(layout.sideContent.children)).toEqual([parts.side, parts.comments]);
    expect(layout.statusBar.firstElementChild).toBe(parts.statusBar);
    expect(parts.banners.childElementCount).toBe(0);

    layout.setSideVisible(true);
    expect(layout.side.hidden).toBe(false);
    expect(Array.from(layout.element.children)).toEqual([
      layout.tabBar,
      parts.banners,
      parts.editor,
      layout.side,
      layout.statusBar,
      dropFrame,
    ]);

    layout.setSideVisible(false);
    expect(layout.side.hidden).toBe(true);
    expect(layout.side.parentElement).toBeNull();
  });

  it("タブを切り替えると前のタブの部品を外し、右の欄の出す・隠すは変えない（APP-050）", () => {
    const layout = createDocumentLayout();
    const a = createTabParts();
    const b = createTabParts();
    layout.showTab(a);
    a.showBanner("save", "保存できません");
    layout.setSideVisible(true);

    layout.showTab(b);

    expect(layout.current).toBe(b);
    expect(a.banners.isConnected).toBe(false);
    expect(a.editor.parentElement).toBeNull();
    expect(Array.from(layout.element.children)).toEqual([
      layout.tabBar,
      b.banners,
      b.editor,
      layout.side,
      layout.statusBar,
      layout.element.querySelector(".document-drop-frame"),
    ]);
    expect(layout.side.hidden).toBe(false);
    expect(Array.from(layout.sideContent.children)).toEqual([b.side, b.comments]);
    // 外したタブの帯は、そのタブに残る。
    layout.showTab(a);
    expect(a.banners.textContent).toBe("保存できません");
  });
});

describe("ドロップの枠", () => {
  it("ファイルをドラッグして入れている間だけ印を付け、出したら消す（FILE-215）", () => {
    const layout = createDocumentLayout();
    const frame = layout.element.querySelector<HTMLElement>(".document-drop-frame");
    expect(frame?.getAttribute("aria-hidden")).toBe("true");
    expect(layout.element.dataset.dropTarget).toBeUndefined();

    layout.setDropTarget(true);
    expect(layout.element.dataset.dropTarget).toBe("true");

    layout.setDropTarget(false);
    expect(layout.element.dataset.dropTarget).toBeUndefined();
  });
});

describe("右の欄の切り替え", () => {
  it("隠れていれば出し、ほかの方なら切り替え、同じ方なら隠す。キーの左右でも選び直す", () => {
    const layout = createDocumentLayout();
    const parts = createTabParts();
    layout.showTab(parts);
    const [agent, comments] = Array.from(
      layout.switcher.querySelectorAll<HTMLElement>("[role=tab]"),
    );
    expect(layout.sideMode).toBe("agent-edits");
    expect(agent.getAttribute("aria-selected")).toBe("true");
    expect(parts.comments.hidden).toBe(true);

    layout.toggleSide("comments");
    expect(layout.side.hidden).toBe(false);
    expect(comments.getAttribute("aria-selected")).toBe("true");
    expect(parts.side.hidden).toBe(true);
    expect(parts.comments.hidden).toBe(false);
    layout.toggleSide("agent-edits");
    expect(layout.side.hidden).toBe(false);
    expect(layout.sideMode).toBe("agent-edits");
    layout.toggleSide("agent-edits");
    expect(layout.side.hidden).toBe(true);

    layout.showSide("agent-edits");
    agent.focus();
    agent.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    expect(layout.sideMode).toBe("comments");
    expect(document.activeElement === comments || !comments.isConnected).toBe(true);
    expect(parts.comments.getAttribute("role")).toBe("tabpanel");
    expect(parts.comments.getAttribute("aria-label")).toBe("コメント");
  });
});

describe("createTabParts", () => {
  it("帯は出した順に縦に積み、同じ ID の帯は場所を変えずに中身を入れ替える", () => {
    const parts = createTabParts();

    parts.showBanner("save", "保存できません");
    parts.showBanner("sync", "本体と同期できません", "error");
    const replaced = parts.showBanner("save", "外で変更されました", "info");

    const banners = Array.from(parts.banners.children) as HTMLElement[];
    expect(banners.map((b) => b.dataset.banner)).toEqual(["save", "sync"]);
    expect(banners[0]).toBe(replaced);
    expect(replaced.textContent).toBe("外で変更されました");
    expect(replaced.dataset.kind).toBe("info");
    expect(banners[1].dataset.kind).toBe("error");
  });

  it("帯を消す。ない帯を消しても何もしない", () => {
    const parts = createTabParts();
    parts.showBanner("sync", "本体と同期できません");

    parts.hideBanner("none");
    parts.hideBanner("sync");

    expect(parts.banners.childElementCount).toBe(0);
  });
});
