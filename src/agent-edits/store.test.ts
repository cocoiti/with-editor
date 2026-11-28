import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { createAgentEditsStore } from "./store";
import { agentEdit, session } from "./test-support";

/** 本体の正本と、画面の複製（更新はすぐ届く）。 */
function docs(content = "") {
  const backend = new Y.Doc();
  const text = backend.getText("content");
  text.insert(0, content);
  const window = new Y.Doc();
  Y.applyUpdate(window, Y.encodeStateAsUpdate(backend));
  backend.on("update", (update: Uint8Array) => Y.applyUpdate(window, update));
  const store = createAgentEditsStore(window);
  return { backend, text, window, store, windowText: window.getText("content") };
}

const names = (store: ReturnType<typeof createAgentEditsStore>) =>
  store.connected().map((a) => [a.name, a.color]);

describe("createAgentEditsStore の接続中のエージェント", () => {
  it("開く前に始まっていたセッションに、始まった順に先に色を割り当てる（AGENT-016）", () => {
    const { store } = docs();
    // load の前に届いた C。
    store.sessionStarted(session("c", "C", "2026-11-28T00:03:00.000Z"));
    store.load({
      sessions: [
        session("b", "B", "2026-11-28T00:02:00.000Z"),
        session("a", "A", "2026-11-28T00:01:00.000Z"),
      ],
      edits: [],
    });

    expect(names(store)).toEqual([
      ["A", "#2563eb"],
      ["B", "#dc2626"],
      ["C", "#16a34a"],
    ]);
  });

  it("終わったセッションを消し、同じ名前の新しいセッションには次の色を付ける（AGENT-015）", () => {
    const { store } = docs();
    store.load({ sessions: [], edits: [] });
    store.sessionStarted(session("a", "A"));
    store.sessionStarted(session("b", "B"));
    store.sessionEnded(session("b", "B"));
    store.sessionStarted(session("c", "B"));
    // 終わったあとに遅れて届いた始まりは入れない。
    store.sessionStarted(session("b", "B"));

    expect(names(store)).toEqual([
      ["A", "#2563eb"],
      ["B", "#16a34a"],
    ]);
  });

  it("変わったら知らせる", () => {
    const { store } = docs();
    const listener = vi.fn();
    store.subscribe(listener);

    store.sessionStarted(session("a"));
    expect(listener).not.toHaveBeenCalled();
    store.load({ sessions: [], edits: [] });
    expect(listener).toHaveBeenCalledTimes(1);
    store.sessionStarted(session("a"));
    expect(listener).toHaveBeenCalledTimes(1);
  });
});

describe("createAgentEditsStore の編集", () => {
  it("編集の範囲は、後から周りに入った文字があっても同じ文字の間を指す（AGENT-019）", () => {
    const { text, store, windowText } = docs("一\n");
    store.load({ sessions: [session("s1", "claude-code")], edits: [] });

    store.editAdded(agentEdit(text, 2, 0, "追加の文"));
    windowText.insert(0, "人間");
    windowText.insert(4, "前");
    windowText.insert(windowText.length, "後");

    const [edit] = store.edits();
    const range = store.range(edit)!;
    expect(windowText.toString().slice(range.from, range.to)).toBe("追加の文");
    expect(edit.color).toBe("#2563eb");
    expect(store.cursors()).toEqual([
      { sessionId: "s1", name: "claude-code", color: "#2563eb", pos: range.to, point: false },
    ]);
  });

  it("消しただけの編集は強調せず、カーソルは消した位置に出る（AGENT-010・AGENT-019）", () => {
    const { text, store } = docs("a消す文b");
    store.load({ sessions: [session("s1")], edits: [] });

    store.editAdded(agentEdit(text, 1, 3, "", { tool: "replace_text" }));

    expect(store.highlighted()).toEqual([]);
    expect(store.edits()[0].deletedText).toBe("消す文");
    expect(store.cursors()[0]).toMatchObject({ pos: 1, point: true });
  });

  it("新しい順に並べ、カーソルは次の編集の位置に移る。同じ記録は 2 度入れない", () => {
    const { text, store } = docs("");
    store.load({ sessions: [session("s1")], edits: [] });

    const first = agentEdit(text, 0, 0, "一つ目\n");
    store.editAdded(first);
    store.editAdded(agentEdit(text, 4, 0, "二つ目"));
    store.editAdded(first);

    expect(store.edits().map((e) => e.insertedText)).toEqual(["二つ目", "一つ目\n"]);
    expect(store.cursors().map((c) => c.pos)).toEqual([7]);
  });

  it("その編集の更新がまだ届いていないときは、範囲もカーソルも出さない", () => {
    const backend = new Y.Doc();
    const window = new Y.Doc();
    const store = createAgentEditsStore(window);
    store.load({ sessions: [session("s1")], edits: [] });

    store.editAdded(agentEdit(backend.getText("content"), 0, 0, "まだ"));

    expect(store.range(store.edits()[0])).toBeNull();
    expect(store.cursors()).toEqual([]);
    Y.applyUpdate(window, Y.encodeStateAsUpdate(backend));
    expect(store.range(store.edits()[0])).toEqual({ from: 0, to: 2 });
  });

  it("セッションが終わったらカーソルを消し、強調と編集は残す（AGENT-012）", () => {
    const { text, store } = docs("");
    store.load({ sessions: [session("s1")], edits: [] });
    store.editAdded(agentEdit(text, 0, 0, "文"));

    store.sessionEnded(session("s1"));

    expect(store.cursors()).toEqual([]);
    expect(store.connected()).toEqual([]);
    expect(store.highlighted()).toHaveLength(1);
    expect(store.edits()).toHaveLength(1);
  });

  it("確認済みにすると強調から外れる。すべて確認済みにすると未確認がなくなる（AGENT-008・AGENT-011）", () => {
    const { text, store } = docs("");
    store.load({ sessions: [session("s1")], edits: [] });
    const a = agentEdit(text, 0, 0, "A");
    const b = agentEdit(text, 1, 0, "B");
    store.editAdded(a);
    store.editAdded(b);
    const listener = vi.fn();
    store.subscribe(listener);

    store.confirm(a.editId);
    expect(store.highlighted().map((e) => e.editId)).toEqual([b.editId]);
    expect(store.hasUnconfirmed()).toBe(true);
    store.confirmAll();
    expect(store.edits().map((e) => e.status)).toEqual(["確認済み", "確認済み"]);
    expect(store.hasUnconfirmed()).toBe(false);
    expect(listener).toHaveBeenCalledTimes(2);
    store.confirmAll();
    store.confirm(a.editId);
    expect(listener).toHaveBeenCalledTimes(2);
  });

  it("つないだときの記録も入れる", () => {
    const { text, store } = docs("");
    const edit = agentEdit(text, 0, 0, "前から", { sessionId: null, agentName: "agent" });

    store.load({ sessions: [], edits: [edit] });

    expect(store.edits()[0]).toMatchObject({ agentName: "agent", color: "#2563eb" });
    expect(store.cursors()).toEqual([]);
  });
});
