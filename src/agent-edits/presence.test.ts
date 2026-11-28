import { describe, expect, it } from "vitest";
import { createAgentPresence, NO_AGENTS_MESSAGE } from "./presence";

describe("createAgentPresence", () => {
  it("いなければ「エージェントの接続なし」と出す（AGENT-014）", () => {
    const presence = createAgentPresence();

    expect(presence.element.textContent).toBe(NO_AGENTS_MESSAGE);
  });

  it("接続した順に、色の印と名前の組を並べる（MCP-016）", () => {
    const presence = createAgentPresence();

    presence.render([
      { sessionId: "a", name: "claude-code", color: "#2563eb" },
      { sessionId: "b", name: "claude-code #2", color: "#dc2626" },
    ]);

    const items = Array.from(presence.element.querySelectorAll(".agent-presence-item"));
    expect(items.map((item) => item.textContent)).toEqual(["●claude-code", "●claude-code #2"]);
    const marks = Array.from(
      presence.element.querySelectorAll<HTMLElement>(".agent-presence-mark"),
      (mark) => mark.style.color,
    );
    expect(marks).toEqual(["rgb(37, 99, 235)", "rgb(220, 38, 38)"]);
    presence.render([]);
    expect(presence.element.textContent).toBe(NO_AGENTS_MESSAGE);
  });
});
