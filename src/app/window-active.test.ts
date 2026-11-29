import { afterEach, describe, expect, it, vi } from "vitest";
import { trackWindowActive } from "./window-active";

afterEach(() => {
  vi.restoreAllMocks();
});

describe("trackWindowActive", () => {
  it("ウィンドウが前面から外れたら印を付け、前面に戻ったら外す", () => {
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    const root = document.createElement("div");
    const detach = trackWindowActive(root, window);
    expect(root.hasAttribute("data-window-inactive")).toBe(false);

    window.dispatchEvent(new Event("blur"));
    expect(root.hasAttribute("data-window-inactive")).toBe(true);
    window.dispatchEvent(new Event("focus"));
    expect(root.hasAttribute("data-window-inactive")).toBe(false);

    detach();
    window.dispatchEvent(new Event("blur"));
    expect(root.hasAttribute("data-window-inactive")).toBe(false);
  });

  it("始めたときに前面になければ、すぐ印を付ける", () => {
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    const root = document.createElement("div");
    const detach = trackWindowActive(root, window);
    expect(root.hasAttribute("data-window-inactive")).toBe(true);
    detach();
    expect(root.hasAttribute("data-window-inactive")).toBe(false);
  });
});
