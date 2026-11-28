import { describe, expect, it } from "vitest";
import * as Y from "yjs";
import { createHumanUndoManager } from "../editor/editor";
import { createAgentEditReverter } from "./revert";
import { createAgentEditsStore } from "./store";
import { agentEdit, session } from "./test-support";

/** 本体の正本と、画面の複製（更新はすぐ届く）・人間の取り消しの履歴・取り消し。 */
function setup(content: string) {
  const backend = new Y.Doc();
  const text = backend.getText("content");
  text.insert(0, content);
  const window = new Y.Doc();
  Y.applyUpdate(window, Y.encodeStateAsUpdate(backend));
  backend.on("update", (update: Uint8Array, origin: unknown) => {
    if (origin !== "window") Y.applyUpdate(window, update, "backend");
  });
  window.on("update", (update: Uint8Array, origin: unknown) => {
    if (origin !== "backend") Y.applyUpdate(backend, update, "window");
  });
  const windowText = window.getText("content");
  const store = createAgentEditsStore(window);
  store.load({ sessions: [session("s1")], edits: [] });
  const undoManager = createHumanUndoManager(windowText);
  // エディタの入力の出どころに当たるもの（`yCollab` が足す）。
  const human = { name: "human" };
  undoManager.addTrackedOrigin(human);
  const reverter = createAgentEditReverter(store, windowText, undoManager);
  const type = (index: number, s: string) =>
    window.transact(() => windowText.insert(index, s), human);
  const status = () => store.edits().map((e) => e.status);
  return { text, windowText, store, undoManager, reverter, type, status };
}

describe("createAgentEditReverter", () => {
  it("範囲を消したテキストに戻して取り消し済みにし、本体にも届く（AGENT-005・AGENT-027）", () => {
    const { text, windowText, store, reverter, status } = setup("前古い文後");
    store.editAdded(agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    const [edit] = store.edits();

    expect(reverter.revert(edit.editId)).toBe(true);

    expect(windowText.toString()).toBe("前古い文後");
    expect(text.toString()).toBe("前古い文後");
    expect(status()).toEqual(["取り消し済み"]);
    expect(store.highlighted()).toEqual([]);
    // 記録は増えない。
    expect(store.edits()).toHaveLength(1);
  });

  it("A を取り消しても B はそのまま残る（AGENT-006）", () => {
    const { text, windowText, store, reverter } = setup("一\n二\n");
    store.editAdded(agentEdit(text, 0, 0, "甲"));
    store.editAdded(agentEdit(text, 4, 0, "乙"));
    const a = store.edits()[1];

    reverter.revert(a.editId);

    expect(windowText.toString()).toBe("一\n二乙\n");
    expect(store.edits().map((e) => [e.insertedText, e.status])).toEqual([
      ["乙", "未確認"],
      ["甲", "取り消し済み"],
    ]);
  });

  it("変更済みの編集は取り消せず、Cmd+Z で範囲が戻ったら取り消せる（AGENT-007）", () => {
    const { text, windowText, store, reverter, type, undoManager, status } = setup("前古い文後");
    store.editAdded(agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    const [edit] = store.edits();

    type(3, "とても");
    expect(status()).toEqual(["変更済み"]);
    expect(store.highlighted()).toEqual([edit]);
    expect(reverter.revert(edit.editId)).toBe(false);
    expect(windowText.toString()).toBe("前新しとてもい文後");

    undoManager.undo();
    expect(status()).toEqual(["未確認"]);
    expect(reverter.revert(edit.editId)).toBe(true);
    expect(windowText.toString()).toBe("前古い文後");
  });

  it("取り消しを Cmd+Z で戻すと元の状態と範囲に、Cmd+Shift+Z でまた取り消し済みに（AGENT-009・AGENT-025）", () => {
    const { text, windowText, store, reverter, undoManager, status } = setup("前古い文後");
    store.editAdded(agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    const [edit] = store.edits();
    reverter.revert(edit.editId);

    undoManager.undo();
    expect(windowText.toString()).toBe("前新しい文後");
    expect(text.toString()).toBe("前新しい文後");
    expect(status()).toEqual(["未確認"]);
    expect(store.range(edit)).toEqual({ from: 1, to: 5 });
    expect(store.highlighted()).toEqual([edit]);

    undoManager.redo();
    expect(windowText.toString()).toBe("前古い文後");
    expect(status()).toEqual(["取り消し済み"]);
    expect(store.highlighted()).toEqual([]);

    // もう一度戻しても範囲は戻った文字を指す。
    undoManager.undo();
    expect(status()).toEqual(["未確認"]);
    expect(store.range(edit)).toEqual({ from: 1, to: 5 });
  });

  it("確認済みの編集を取り消して Cmd+Z で戻すと確認済みに戻り、強調は出ない（AGENT-025）", () => {
    const { text, store, reverter, undoManager, status } = setup("前古い文後");
    store.editAdded(agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    const [edit] = store.edits();
    store.confirm(edit.editId);

    expect(reverter.revert(edit.editId)).toBe(true);
    expect(status()).toEqual(["取り消し済み"]);
    undoManager.undo();

    expect(status()).toEqual(["確認済み"]);
    expect(store.highlighted()).toEqual([]);
  });

  it("取り消しは前後に打った文字とまとめず、Cmd+Z 1 回で戻る", () => {
    const { text, windowText, store, reverter, undoManager, type } = setup("前古い文後");
    store.editAdded(agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    const [edit] = store.edits();
    type(0, "あ");
    reverter.revert(edit.editId);
    type(windowText.length, "い");

    undoManager.undo();
    expect(windowText.toString()).toBe("あ前古い文後");
    undoManager.undo();
    expect(windowText.toString()).toBe("あ前新しい文後");
    undoManager.undo();
    expect(windowText.toString()).toBe("前新しい文後");
  });

  it("取り消した後に戻った文の中に打っても取り消し済みのまま（AGENT-024）", () => {
    const { text, store, reverter, type, status } = setup("前古い文後");
    store.editAdded(agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    reverter.revert(store.edits()[0].editId);

    type(2, "と");

    expect(status()).toEqual(["取り消し済み"]);
    expect(reverter.revert(store.edits()[0].editId)).toBe(false);
  });

  it("消しただけの編集は、その位置に打っても未確認のままで、消した位置に戻せる（AGENT-010・AGENT-026）", () => {
    const { text, windowText, store, reverter, type, status } = setup("前消す文後");
    store.editAdded(agentEdit(text, 1, 3, "", { tool: "replace_text" }));
    const [edit] = store.edits();
    expect(store.highlighted()).toEqual([]);

    type(1, "人");
    expect(status()).toEqual(["未確認"]);

    expect(reverter.revert(edit.editId)).toBe(true);
    expect(windowText.toString()).toBe("前人消す文後");
    expect(status()).toEqual(["取り消し済み"]);
  });

  it("destroy の後は人間の取り消しの履歴を見ない", () => {
    const { text, store, reverter, undoManager, status } = setup("前古い文後");
    store.editAdded(agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    reverter.revert(store.edits()[0].editId);
    reverter.destroy();

    undoManager.undo();

    expect(status()).toEqual(["取り消し済み"]);
  });
});
