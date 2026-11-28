import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { REVERT_BLOCKED_MESSAGE } from "./actions";
import { CONFIRM_ALL_LABEL, createAgentEditsPanel, NO_EDITS_MESSAGE } from "./panel";
import { type AgentEdit, createAgentEditsStore } from "./store";
import { agentEdit, session } from "./test-support";

function setup() {
  const doc = new Y.Doc();
  const text = doc.getText("content");
  const store = createAgentEditsStore(doc);
  store.load({ sessions: [session("s1", "claude-code")], edits: [] });
  const onSelect = vi.fn<(edit: AgentEdit) => void>();
  const onConfirmAll = vi.fn();
  const onConfirm = vi.fn<(edit: AgentEdit) => void>();
  const onRevert = vi.fn<(edit: AgentEdit) => void>();
  const panel = createAgentEditsPanel({ onSelect, onConfirmAll, onConfirm, onRevert });
  const confirmAll = () =>
    Array.from(panel.element.querySelectorAll("button")).find(
      (b) => b.textContent === CONFIRM_ALL_LABEL,
    )!;
  const rows = () => Array.from(panel.element.querySelectorAll<HTMLElement>(".agent-edits-row"));
  const empty = () => panel.element.querySelector<HTMLElement>(".agent-edits-empty")!;
  const items = () => Array.from(panel.element.querySelectorAll<HTMLElement>(".agent-edits-item"));
  const buttons = (item: HTMLElement) =>
    Array.from(item.querySelectorAll<HTMLButtonElement>(".agent-edit-buttons button"));
  const note = (item: HTMLElement) => item.querySelector(".agent-edit-note")?.textContent ?? null;
  return {
    text,
    store,
    panel,
    onSelect,
    onConfirmAll,
    onConfirm,
    onRevert,
    confirmAll,
    rows,
    empty,
    items,
    buttons,
    note,
  };
}

describe("createAgentEditsPanel", () => {
  it("1 件もないときは文言を出し、「すべて確認済みにする」は押せない（AGENT-020）", () => {
    const { confirmAll, rows, empty } = setup();

    expect(empty().hidden).toBe(false);
    expect(empty().textContent).toBe(NO_EDITS_MESSAGE);
    expect(rows()).toEqual([]);
    expect(confirmAll().disabled).toBe(true);
  });

  it("各行に名前・時刻・ツール名・状態・テキストを出す（AGENT-021）", () => {
    const { text, store, panel, rows, empty, confirmAll } = setup();
    const at = new Date(2026, 10, 28, 9, 5).toISOString();
    store.editAdded(agentEdit(text, 0, 0, `${"あ".repeat(31)}\n二`, { at }));
    store.editAdded(agentEdit(text, 0, 0, "消す文"));
    store.editAdded(agentEdit(text, 0, 3, "", { tool: "replace_text", at }));

    panel.render(store.edits());

    const part = (row: HTMLElement, name: string) =>
      row.querySelector(`.agent-edits-${name}`)!.textContent;
    const [deleted, , long] = rows();
    expect(empty().hidden).toBe(true);
    expect(part(long, "name")).toBe("claude-code");
    expect(part(long, "time")).toBe("09:05");
    expect(part(long, "tool")).toBe("insert_text");
    expect(part(long, "status")).toBe("未確認");
    expect(part(long, "text")).toBe(`${"あ".repeat(30)}…`);
    expect(part(deleted, "text")).toBe("（削除）消す文");
    expect(part(deleted, "tool")).toBe("replace_text");
    expect(confirmAll().disabled).toBe(false);
  });

  it("行を押すとその編集を、「すべて確認済みにする」を押すと知らせる", () => {
    const { text, store, panel, rows, confirmAll, onSelect, onConfirmAll } = setup();
    store.editAdded(agentEdit(text, 0, 0, "文"));
    panel.render(store.edits());

    rows()[0].click();
    confirmAll().click();

    expect(onSelect).toHaveBeenCalledWith(store.edits()[0]);
    expect(onConfirmAll).toHaveBeenCalledTimes(1);
  });

  it("すべて確認済みなら「すべて確認済みにする」は押せない（AGENT-022）", () => {
    const { text, store, panel, confirmAll, rows } = setup();
    store.editAdded(agentEdit(text, 0, 0, "一"));
    store.editAdded(agentEdit(text, 0, 0, "二"));
    store.confirmAll();

    panel.render(store.edits());

    expect(confirmAll().disabled).toBe(true);
    expect(rows().map((row) => row.dataset.status)).toEqual(["確認済み", "確認済み"]);
  });

  it("各行に「確認済みにする」「取り消す」を出し、押してもその行は選ばない", () => {
    const { text, store, panel, items, buttons, note, onSelect, onConfirm, onRevert } = setup();
    store.editAdded(agentEdit(text, 0, 0, "文"));
    panel.render(store.edits());
    const [item] = items();
    const [confirm, revert] = buttons(item);

    expect([confirm.textContent, revert.textContent]).toEqual(["確認済みにする", "取り消す"]);
    expect([confirm.disabled, revert.disabled]).toEqual([false, false]);
    expect(note(item)).toBeNull();
    confirm.click();
    revert.click();

    expect(onConfirm).toHaveBeenCalledWith(store.edits()[0]);
    expect(onRevert).toHaveBeenCalledWith(store.edits()[0]);
    expect(onSelect).not.toHaveBeenCalled();
  });

  it("確認済みの行は「取り消す」だけを押せる（AGENT-008）", () => {
    const { text, store, panel, items, buttons } = setup();
    store.editAdded(agentEdit(text, 0, 0, "文"));
    store.confirmAll();
    panel.render(store.edits());

    expect(buttons(items()[0]).map((b) => b.disabled)).toEqual([true, false]);
  });

  it("変更済みの行は「取り消す」を押せず、その下に理由を出す（AGENT-023）", () => {
    const { text, store, panel, items, buttons, note } = setup();
    store.editAdded(agentEdit(text, 0, 0, "新しい文"));
    text.insert(1, "と");
    panel.render(store.edits());
    const [item] = items();

    expect(item.querySelector(".agent-edits-status")!.textContent).toBe("変更済み");
    expect(buttons(item).map((b) => b.disabled)).toEqual([true, true]);
    expect(note(item)).toBe(REVERT_BLOCKED_MESSAGE);
  });

  it("取り消し済みの行にはボタンを出さない（AGENT-024）", () => {
    const { text, store, panel, items, buttons } = setup();
    store.editAdded(agentEdit(text, 0, 0, "新しい文"));
    store.setReverted(store.edits()[0].editId, true);
    panel.render(store.edits());
    const [item] = items();

    expect(item.querySelector(".agent-edits-status")!.textContent).toBe("取り消し済み");
    expect(buttons(item)).toEqual([]);
    expect(item.querySelector(".agent-edit-actions")).toBeNull();
  });
});
