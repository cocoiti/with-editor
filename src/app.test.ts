import { describe, expect, it } from "vitest";
import { mountApp } from "./app";

describe("mountApp", () => {
  it("ルートの要素を空にして、準備ができた印を付ける", () => {
    const root = document.createElement("div");
    root.append(document.createElement("p"));

    mountApp(root);

    expect(root.childElementCount).toBe(0);
    expect(root.dataset.ready).toBe("true");
  });
});
