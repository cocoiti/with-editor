import { describe, expect, it } from "vitest";
import { HIGHLIGHT_ALPHA, highlightColor, withAlpha } from "./colors";

describe("withAlpha", () => {
  it("色を強調の不透明度の rgba にする", () => {
    expect(withAlpha("#2563eb", HIGHLIGHT_ALPHA)).toBe("rgba(37, 99, 235, 0.18)");
    expect(withAlpha("#dc2626", 1)).toBe("rgba(220, 38, 38, 1)");
  });
});

describe("highlightColor", () => {
  it("強調の背景の不透明度を CSS の変数から取り、変数がなければ 0.18 にする（AGENT-017・AGENT-054）", () => {
    expect(highlightColor("#2563eb")).toBe("rgba(37, 99, 235, var(--agent-highlight-alpha, 0.18))");
  });
});
