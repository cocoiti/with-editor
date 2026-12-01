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
  it("開く前に始まっていたセッションを、始まった順に先に並べ、本体が付けた色を使う（AGENT-016）", () => {
    const { store } = docs();
    // load の前に届いた C。
    store.sessionStarted(session("c", "C", "2026-11-28T00:03:00.000Z", "#16a34a"));
    store.load({
      sessions: [
        session("b", "B", "2026-11-28T00:02:00.000Z", "#dc2626"),
        session("a", "A", "2026-11-28T00:01:00.000Z", "#2563eb"),
      ],
      edits: [],
    });

    expect(names(store)).toEqual([
      ["A", "#2563eb"],
      ["B", "#dc2626"],
      ["C", "#16a34a"],
    ]);
  });

  it("終わったセッションを消し、同じ名前のもとの新しいセッションは本体が付けた同じ色で出す（AGENT-056・AGENT-057）", () => {
    const { store } = docs();
    store.load({ sessions: [], edits: [] });
    store.sessionStarted(session("a", "claude-code", undefined, "#2563eb"));
    store.sessionStarted(session("b", "claude-code #2", undefined, "#2563eb"));
    store.sessionEnded(session("a", "claude-code", undefined, "#2563eb"));
    store.sessionStarted(session("c", "codex", undefined, "#dc2626"));
    store.sessionStarted(session("d", "claude-code", undefined, "#2563eb"));
    // 終わったあとに遅れて届いた始まりは入れない。
    store.sessionStarted(session("a", "claude-code", undefined, "#2563eb"));

    expect(names(store)).toEqual([
      ["claude-code #2", "#2563eb"],
      ["codex", "#dc2626"],
      ["claude-code", "#2563eb"],
    ]);
  });

  it("編集の色とカーソルの色は本体が付けた色で、アプリの外の編集は灰色", () => {
    const { text, store } = docs("一\n");
    store.load({ sessions: [session("s1", "codex", undefined, "#dc2626")], edits: [] });

    store.editAdded(agentEdit(text, 2, 0, "追加", { agentName: "codex", color: "#dc2626" }));
    store.editAdded(agentEdit(text, 0, 0, "外", { sessionId: null, external: true }));

    expect(store.edits().map((e) => [e.agentName, e.color])).toEqual([
      ["アプリの外", "#4b5563"],
      ["codex", "#dc2626"],
    ]);
    expect(store.cursors().map((c) => c.color)).toEqual(["#dc2626"]);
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
      {
        sessionId: "s1",
        name: "claude-code",
        color: "#2563eb",
        pos: range.to,
        point: false,
        order: 0,
      },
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

  it("記録が増えたら増えた編集を知らせ、初めてつないだときの記録と同じ記録では知らせない（AGENT-039）", () => {
    const { text, store } = docs("");
    const added = vi.fn();
    store.onEditAdded(added);
    const before = agentEdit(text, 0, 0, "前から");
    const early = agentEdit(text, 0, 0, "つなぐ前");
    store.editAdded(early);
    store.load({ sessions: [], edits: [before] });
    expect(added).not.toHaveBeenCalled();

    const next = agentEdit(text, 0, 0, "次");
    store.editAdded(next);
    store.editAdded(next);
    // つなぎ直したときに、まだ知らなかった記録。
    const missed = agentEdit(text, 0, 0, "途切れた間");
    store.load({ sessions: [], edits: [before, next, missed] });

    expect(added.mock.calls.map(([edit]) => edit.editId)).toEqual([next.editId, missed.editId]);
    expect(added.mock.calls[0][0]).toMatchObject({ agentName: "claude-code", color: "#2563eb" });
  });
});

describe("createAgentEditsStore のアプリの外の編集", () => {
  const external = {
    sessionId: null,
    agentName: "アプリの外",
    tool: "ファイルの変更",
    external: true,
  };

  it("灰色で強調し、カーソルも接続中のエージェントも出さない（AGENT-032）", () => {
    const { text, store } = docs("一\n二\n三\n");
    store.load({ sessions: [], edits: [] });

    store.editAdded(agentEdit(text, 2, 1, "変更済み", external));

    expect(store.edits()[0]).toMatchObject({
      agentName: "アプリの外",
      tool: "ファイルの変更",
      external: true,
      color: "#4b5563",
      status: "未確認",
    });
    expect(store.highlighted()).toHaveLength(1);
    expect(store.cursors()).toEqual([]);
    expect(store.connected()).toEqual([]);
  });

  it("色の並びの割り当てに数えない（AGENT-037）", () => {
    const { text, store } = docs("一\n");
    store.load({ sessions: [], edits: [] });
    store.editAdded(agentEdit(text, 0, 1, "外", external));

    store.sessionStarted(session("a", "A"));
    store.editAdded(agentEdit(text, 0, 0, "前", { sessionId: "a", agentName: "A" }));

    expect(names(store)).toEqual([["A", "#2563eb"]]);
    expect(store.edits().map((e) => e.color)).toEqual(["#2563eb", "#4b5563"]);
  });
});

describe("createAgentEditsStore の状態", () => {
  it("範囲のテキストが入れたテキストと違えば変更済み、同じに戻れば元の状態に戻る（AGENT-007）", () => {
    const { text, store, windowText } = docs("前古い文後");
    store.load({ sessions: [session("s1")], edits: [] });
    store.editAdded(agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    const listener = vi.fn();
    store.subscribe(listener);

    // 人間が打った変更（画面の Y.Doc）でも、本体から届いた変更でも比べる。
    windowText.insert(3, "とても");
    expect(store.edits()[0].status).toBe("変更済み");
    expect(store.highlighted()).toHaveLength(1);
    expect(store.hasUnconfirmed()).toBe(false);
    expect(listener).toHaveBeenCalledTimes(1);
    windowText.delete(3, 3);
    expect(store.edits()[0].status).toBe("未確認");
    text.insert(2, "X");
    expect(store.edits()[0].status).toBe("変更済み");
    // 範囲の外の変更では変わらない（呼び出しも増えない）。
    text.delete(2, 1);
    listener.mockClear();
    text.insert(0, "外");
    expect(store.edits()[0].status).toBe("未確認");
    expect(listener).not.toHaveBeenCalled();
  });

  it("確認済みの編集も変更済みになり、戻ったら確認済みに戻る。変更済みは確認済みにできない", () => {
    const { text, store, windowText } = docs("");
    store.load({ sessions: [session("s1")], edits: [] });
    store.editAdded(agentEdit(text, 0, 0, "新しい文"));
    const [edit] = store.edits();
    store.confirm(edit.editId);

    windowText.delete(0, 1);
    expect(edit.status).toBe("変更済み");
    store.confirm(edit.editId);
    store.confirmAll();
    windowText.insert(0, "新");

    expect(edit.status).toBe("確認済み");
    expect(store.highlighted()).toEqual([]);
  });

  it("消しただけの編集は変更済みにならない", () => {
    const { text, store, windowText } = docs("前消す文後");
    store.load({ sessions: [session("s1")], edits: [] });
    store.editAdded(agentEdit(text, 1, 3, "", { tool: "replace_text" }));

    windowText.insert(1, "人");

    expect(store.edits()[0].status).toBe("未確認");
  });

  it("取り消し済みの編集は比べず、戻したら元の状態に戻る（AGENT-024）", () => {
    const { text, store, windowText } = docs("");
    store.load({ sessions: [session("s1")], edits: [] });
    store.editAdded(agentEdit(text, 0, 0, "新しい文"));
    const [edit] = store.edits();

    store.setReverted(edit.editId, true);
    windowText.insert(1, "と");
    expect(edit.status).toBe("取り消し済み");
    expect(store.highlighted()).toEqual([]);
    store.confirm(edit.editId);
    expect(edit.status).toBe("取り消し済み");

    windowText.delete(1, 1);
    store.setReverted(edit.editId, false);
    expect(edit.status).toBe("未確認");
  });

  it("つないだときの記録も、範囲が変わっていれば変更済みにする", () => {
    const { text, store, windowText } = docs("");
    const edit = agentEdit(text, 0, 0, "前から");
    windowText.insert(1, "X");

    store.load({ sessions: [], edits: [edit] });

    expect(store.edits()[0].status).toBe("変更済み");
  });
});
