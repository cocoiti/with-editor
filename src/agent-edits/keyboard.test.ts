import { describe, expect, it } from "vitest";
import * as Y from "yjs";
import { agentEditMenuState, agentEditShortcut, cursorEdit, navigationTarget } from "./keyboard";
import { createAgentEditsStore } from "./store";
import { agentEdit, session } from "./test-support";

function setup(content: string) {
  const doc = new Y.Doc();
  const text = doc.getText("content");
  text.insert(0, content);
  const store = createAgentEditsStore(doc);
  store.load({
    sessions: [session("s1", "claude-code"), session("s2", "codex")],
    edits: [],
  });
  /** `line` 行目（1 から）の始まりの位置。 */
  const lineStart = (line: number) => {
    const lines = text.toString().split("\n");
    return lines.slice(0, line - 1).reduce((sum, l) => sum + l.length + 1, 0);
  };
  return { text, store, lineStart };
}

const key = (init: Partial<KeyboardEvent>) => ({
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  key: "",
  code: "",
  ...init,
});

describe("agentEditShortcut", () => {
  it("Cmd+Option+]・[・Return・Delete を項目にし、ほかの押し方は当てない", () => {
    expect(agentEditShortcut(key({ metaKey: true, altKey: true, code: "BracketRight" }))).toBe(
      "next",
    );
    expect(
      agentEditShortcut(key({ metaKey: true, altKey: true, key: "“", code: "BracketLeft" })),
    ).toBe("previous");
    expect(agentEditShortcut(key({ metaKey: true, altKey: true, key: "Enter" }))).toBe("confirm");
    expect(agentEditShortcut(key({ metaKey: true, altKey: true, key: "Backspace" }))).toBe(
      "revert",
    );
    // Option+Delete（単語の削除）・Cmd+Delete（行の始まりまでの削除）は当てない。
    expect(agentEditShortcut(key({ altKey: true, key: "Backspace" }))).toBeNull();
    expect(agentEditShortcut(key({ metaKey: true, key: "Backspace" }))).toBeNull();
    expect(
      agentEditShortcut(key({ metaKey: true, altKey: true, shiftKey: true, key: "Enter" })),
    ).toBeNull();
  });
});

describe("navigationTarget", () => {
  it("次はカーソルより後ろで始まるいちばん前に、前はカーソルより前で始まるいちばん後ろに移り、端では回る（AGENT-046）", () => {
    const { text, store, lineStart } = setup(
      Array.from({ length: 12 }, (_, i) => `行${i + 1}`).join("\n"),
    );
    store.editAdded(agentEdit(text, lineStart(3), 0, "三の編集"));
    store.editAdded(agentEdit(text, lineStart(10), 0, "十の編集"));
    const third = lineStart(3);
    const tenth = lineStart(10);

    expect(navigationTarget(store, 0, true)?.range.from).toBe(third);
    expect(navigationTarget(store, third, true)?.range.from).toBe(tenth);
    expect(navigationTarget(store, tenth, true)?.range.from).toBe(third);
    expect(navigationTarget(store, 0, false)?.range.from).toBe(tenth);
    expect(navigationTarget(store, tenth, false)?.range.from).toBe(third);

    // 確認済みの編集は対象にしない。
    store.confirm(store.edits().find((e) => e.insertedText === "三の編集")!.editId);
    expect(navigationTarget(store, 0, true)?.range.from).toBe(tenth);
    expect(navigationTarget(store, tenth, true)?.range.from).toBe(tenth);
  });

  it("変更済みと消しただけの未確認の編集も対象にし、取り消し済みと確認済みだけなら移る先はない", () => {
    const { text, store } = setup("一二三四五六七八九");
    store.editAdded(agentEdit(text, 2, 1, ""));
    store.editAdded(agentEdit(text, 6, 0, "新しい"));
    expect(navigationTarget(store, 0, true)?.range).toEqual({ from: 2, to: 2 });
    text.insert(7, "た");
    expect(store.edits()[0].status).toBe("変更済み");
    expect(navigationTarget(store, 3, true)?.range).toEqual({ from: 6, to: 10 });

    store.confirmAll();
    store.setReverted(store.edits()[0].editId, true);
    expect(navigationTarget(store, 0, true)).toBeNull();
  });
});

describe("cursorEdit", () => {
  it("カーソルが範囲の中（始まりと終わりを含む）にある、取り消し済みでないいちばん新しい編集（AGENT-048）", () => {
    const { text, store } = setup("");
    store.editAdded(agentEdit(text, 0, 0, "一二三四"));
    store.editAdded(agentEdit(text, 1, 2, "五六", { sessionId: "s2", agentName: "codex" }));
    const [codex, claude] = store.edits();

    expect(cursorEdit(store, 2)).toBe(codex);
    expect(cursorEdit(store, 0)).toBe(claude);
    expect(cursorEdit(store, 4)).toBe(claude);
    store.setReverted(codex.editId, true);
    expect(cursorEdit(store, 2)).toBe(claude);
  });

  it("消しただけの編集はカーソルがその位置にあるときだけ", () => {
    const { text, store } = setup("一二三");
    store.editAdded(agentEdit(text, 1, 1, ""));

    expect(cursorEdit(store, 1)?.deletedText).toBe("二");
    expect(cursorEdit(store, 0)).toBeNull();
    expect(cursorEdit(store, 2)).toBeNull();
  });
});

describe("agentEditMenuState", () => {
  it("確認済みにするは未確認のときだけ、取り消すは未確認か確認済みのときだけ押せる（AGENT-044・AGENT-047）", () => {
    const { text, store } = setup("前\n\n後");
    store.editAdded(agentEdit(text, 2, 0, "新しい文"));
    const inside = 3;

    expect(agentEditMenuState(store, inside)).toEqual({ next: true, confirm: true, revert: true });
    store.confirmAll();
    expect(agentEditMenuState(store, inside)).toEqual({
      next: false,
      confirm: false,
      revert: true,
    });
    text.insert(4, "とても");
    expect(store.edits()[0].status).toBe("変更済み");
    expect(agentEditMenuState(store, inside)).toEqual({
      next: true,
      confirm: false,
      revert: false,
    });
    // どの編集の範囲にもない行では、どちらも押せない。
    expect(agentEditMenuState(store, 0)).toEqual({ next: true, confirm: false, revert: false });
  });
});
