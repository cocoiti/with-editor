import { describe, expect, it } from "vitest";
import { createDocumentLayout } from "./layout";

describe("createDocumentLayout", () => {
  it("帯の欄・エディタ・右の欄・下端の欄の順に並べ、右の欄は隠している", () => {
    const layout = createDocumentLayout();

    expect(Array.from(layout.element.children)).toEqual([
      layout.banners,
      layout.editor,
      layout.side,
      layout.statusBar,
    ]);
    expect(layout.banners.childElementCount).toBe(0);
    expect(layout.side.hidden).toBe(true);
    layout.setSideVisible(true);
    expect(layout.side.hidden).toBe(false);
  });

  it("帯は出した順に縦に積み、同じ ID の帯は場所を変えずに中身を入れ替える", () => {
    const layout = createDocumentLayout();

    layout.showBanner("save", "保存できません");
    layout.showBanner("sync", "本体と同期できません", "error");
    const replaced = layout.showBanner("save", "外で変更されました", "info");

    const banners = Array.from(layout.banners.children) as HTMLElement[];
    expect(banners.map((b) => b.dataset.banner)).toEqual(["save", "sync"]);
    expect(banners[0]).toBe(replaced);
    expect(replaced.textContent).toBe("外で変更されました");
    expect(replaced.dataset.kind).toBe("info");
    expect(banners[1].dataset.kind).toBe("error");
  });

  it("帯を消す。ない帯を消しても何もしない", () => {
    const layout = createDocumentLayout();
    layout.showBanner("sync", "本体と同期できません");

    layout.hideBanner("none");
    layout.hideBanner("sync");

    expect(layout.banners.childElementCount).toBe(0);
  });
});
