import { describe, expect, it } from "vitest";
import * as Y from "yjs";
import { highlightSegments } from "./decorations";
import { type AgentEdit, createAgentEditsStore } from "./store";
import { agentEdit, session } from "./test-support";

function edits(count: number): AgentEdit[] {
  const doc = new Y.Doc();
  const store = createAgentEditsStore(doc);
  store.load({ sessions: [session("s1")], edits: [] });
  for (let i = 0; i < count; i += 1) store.editAdded(agentEdit(doc.getText("content"), 0, 0, "x"));
  return store.edits().reverse();
}

describe("highlightSegments", () => {
  it("重なるところは新しい編集にし、重ならない区間に分ける", () => {
    const [old, newer] = edits(2);

    const segments = highlightSegments([
      { edit: old, from: 0, to: 10 },
      { edit: newer, from: 3, to: 5 },
    ]);

    expect(segments.map((s) => [s.from, s.to, s.edit.editId])).toEqual([
      [0, 3, old.editId],
      [3, 5, newer.editId],
      [5, 10, old.editId],
    ]);
  });

  it("離れた範囲はそのまま、隣り合う同じ編集の区間はつなげる", () => {
    const [a, b] = edits(2);

    const segments = highlightSegments([
      { edit: b, from: 6, to: 8 },
      { edit: a, from: 0, to: 2 },
      { edit: a, from: 2, to: 4 },
    ]);

    expect(segments.map((s) => [s.from, s.to, s.edit.editId])).toEqual([
      [0, 4, a.editId],
      [6, 8, b.editId],
    ]);
  });
});
