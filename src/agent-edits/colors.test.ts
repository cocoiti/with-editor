import { describe, expect, it } from "vitest";
import {
  AGENT_COLORS,
  createColorAssigner,
  HIGHLIGHT_ALPHA,
  highlightColor,
  withAlpha,
} from "./colors";

describe("createColorAssigner", () => {
  it("求められた順に並びの色を割り当て、9 番目は 1 色目に戻る", () => {
    const colors = createColorAssigner();

    const assigned = Array.from({ length: 9 }, (_, i) => colors.colorFor(`s${i + 1}`));

    expect(assigned.slice(0, 8)).toEqual([...AGENT_COLORS]);
    expect(assigned[0]).toBe("#2563eb");
    expect(assigned[1]).toBe("#dc2626");
    expect(assigned[2]).toBe("#16a34a");
    expect(assigned[8]).toBe("#2563eb");
  });

  it("同じセッションには同じ色を返し、新しいセッションには使った色を使い直さない", () => {
    const colors = createColorAssigner();
    colors.colorFor("a");
    colors.colorFor("b");

    expect(colors.colorFor("b")).toBe("#dc2626");
    // b が終わった後に始まった c（名前が同じでも）は、次の色。
    expect(colors.colorFor("c")).toBe("#16a34a");
  });
});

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
