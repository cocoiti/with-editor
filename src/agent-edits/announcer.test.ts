import { describe, expect, it } from "vitest";
import { fakeTimers } from "../document/test-support";
import { createEditAnnouncer, createLiveRegion, EDIT_ANNOUNCE_DELAY_MS } from "./announcer";
import type { AgentEdit } from "./store";

const edit = (agentName: string, line: number) =>
  ({ agentName, editId: `${agentName}-${line}`, line }) as unknown as AgentEdit;

function setup() {
  const timers = fakeTimers();
  const live = createLiveRegion();
  const announcer = createEditAnnouncer({
    say: (message) => live.say(message),
    setTimer: timers.setTimer,
    lineOf: (_documentId, e) => (e as unknown as { line: number }).line,
  });
  return { timers, live, announcer, text: () => live.element.textContent };
}

describe("createLiveRegion", () => {
  it("見えない aria-live=polite の status で、同じ文も中身を入れ直して読ませる", () => {
    const live = createLiveRegion();
    expect(live.element.getAttribute("role")).toBe("status");
    expect(live.element.getAttribute("aria-live")).toBe("polite");
    expect(live.element.classList.contains("visually-hidden")).toBe(true);

    live.say("確認済みにしました");
    const first = live.element.firstChild;
    live.say("確認済みにしました");

    expect(live.element.textContent).toBe("確認済みにしました");
    expect(live.element.childNodes).toHaveLength(1);
    expect(live.element.firstChild).not.toBe(first);
  });
});

describe("createEditAnnouncer", () => {
  it("最初の編集から 2 秒後に 1 回だけ読ませ、1 件なら名前と行、複数なら件数（AGENT-049）", async () => {
    const { timers, announcer, text } = setup();

    announcer.added("doc-1", edit("claude-code", 5));
    await timers.advance(EDIT_ANNOUNCE_DELAY_MS - 100);
    expect(text()).toBe("");
    await timers.advance(100);
    expect(text()).toBe("claude-code が 5 行目を編集しました");

    announcer.added("doc-1", edit("claude-code", 1));
    await timers.advance(400);
    announcer.added("doc-1", edit("claude-code", 2));
    await timers.advance(400);
    announcer.added("doc-1", edit("claude-code", 3));
    await timers.advance(EDIT_ANNOUNCE_DELAY_MS - 800);
    expect(text()).toBe("エージェントの編集が 3 件入りました");
    expect(timers.pending()).toBe(0);

    announcer.added("doc-1", edit("アプリの外", 2));
    await timers.advance(EDIT_ANNOUNCE_DELAY_MS);
    expect(text()).toBe("アプリの外 が 2 行目を編集しました");
  });

  it("待っている間にほかのタブを選んだら、待っていた分を読ませない（AGENT-050）", async () => {
    const { timers, announcer, text } = setup();

    announcer.added("doc-1", edit("claude-code", 1));
    await timers.advance(1000);
    announcer.reset();
    await timers.advance(EDIT_ANNOUNCE_DELAY_MS);

    expect(text()).toBe("");
  });
});
