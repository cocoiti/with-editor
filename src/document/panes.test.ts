import { describe, expect, it } from "vitest";
import { nextPane, type Pane, paneShortcut } from "./panes";

function panes(names: string[]): Pane[] {
  return names.map((name) => {
    const container = document.createElement("div");
    container.append(document.createElement("button"));
    document.body.append(container);
    return { name, container, focus: () => {} };
  });
}

describe("paneShortcut", () => {
  it("F6 で次、Shift+F6 で前。ほかのキー・修飾キーは当てない", () => {
    const base = { metaKey: false, ctrlKey: false, altKey: false, shiftKey: false };
    expect(paneShortcut({ ...base, key: "F6" })).toBe(true);
    expect(paneShortcut({ ...base, key: "F6", shiftKey: true })).toBe(false);
    expect(paneShortcut({ ...base, key: "F6", metaKey: true })).toBeNull();
    expect(paneShortcut({ ...base, key: "Tab" })).toBeNull();
  });
});

describe("nextPane", () => {
  it("次・前の欄に移り、端では反対の端に回る（APP-098）", () => {
    const list = panes(["tabs", "banners", "editor", "side", "status"]);
    const inside = (name: string) =>
      list.find((p) => p.name === name)!.container.querySelector("button");

    expect(nextPane(list, inside("editor"), true)?.name).toBe("side");
    expect(nextPane(list, inside("side"), true)?.name).toBe("status");
    expect(nextPane(list, inside("status"), true)?.name).toBe("tabs");
    expect(nextPane(list, inside("tabs"), false)?.name).toBe("status");
    expect(nextPane(list, inside("banners"), false)?.name).toBe("tabs");
  });

  it("どの欄にもいないときはエディタに、エディタがなければ最初の欄に移る", () => {
    const outside = document.createElement("div");
    expect(nextPane(panes(["tabs", "editor", "status"]), outside, true)?.name).toBe("editor");
    expect(nextPane(panes(["tabs", "editor"]), null, false)?.name).toBe("editor");
    expect(nextPane(panes(["tabs", "preview", "status"]), outside, false)?.name).toBe("tabs");
    expect(nextPane([], outside, true)).toBeNull();
  });

  it("入れ子の欄では内側の欄にいるとみなす", () => {
    const [outer, inner] = panes(["outer", "inner"]);
    outer.container.append(inner.container);
    const list = [outer, inner, ...panes(["last"])];

    expect(nextPane(list, inner.container.querySelector("button"), true)?.name).toBe("last");
  });
});
