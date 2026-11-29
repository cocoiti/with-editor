import { describe, expect, it } from "vitest";
import { createDocumentLayout, createTabParts } from "./layout";

describe("createDocumentLayout", () => {
  it("タブの列・帯の欄・エディタ・右の欄・下端の欄の順に並べ、右の欄は隠している（APP-049）", () => {
    const layout = createDocumentLayout();
    const parts = createTabParts();

    layout.showTab(parts);

    expect(Array.from(layout.element.children)).toEqual([
      layout.tabBar,
      parts.banners,
      parts.editor,
      layout.side,
      layout.statusBar,
    ]);
    expect(layout.side.firstElementChild).toBe(parts.side);
    expect(layout.statusBar.firstElementChild).toBe(parts.statusBar);
    expect(parts.banners.childElementCount).toBe(0);
    expect(layout.side.hidden).toBe(true);
    layout.setSideVisible(true);
    expect(layout.side.hidden).toBe(false);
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
    ]);
    expect(layout.side.hidden).toBe(false);
    expect(layout.side.firstElementChild).toBe(b.side);
    // 外したタブの帯は、そのタブに残る。
    layout.showTab(a);
    expect(a.banners.textContent).toBe("保存できません");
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
