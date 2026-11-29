import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { REVERT_BLOCKED_MESSAGE } from "./actions";
import { CONFIRM_ALL_LABEL, createAgentEditsPanel, LIST_LABEL, NO_EDITS_MESSAGE } from "./panel";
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
  const onEscape = vi.fn();
  const panel = createAgentEditsPanel({ onSelect, onConfirmAll, onConfirm, onRevert, onEscape });
  document.body.replaceChildren(panel.element);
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
    onEscape,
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

describe("一覧のキーボード", () => {
  const press = (target: HTMLElement, key: string) =>
    target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));

  /** 新しい順に `二` `一` の 2 件を出した一覧。 */
  function two() {
    const ctx = setup();
    const at = new Date(2026, 10, 28, 9, 5).toISOString();
    ctx.store.editAdded(agentEdit(ctx.text, 0, 0, "一", { at }));
    ctx.store.editAdded(agentEdit(ctx.text, 1, 0, "二", { at }));
    ctx.store.subscribe(() => ctx.panel.render(ctx.store.edits()));
    ctx.panel.render(ctx.store.edits());
    return ctx;
  }

  it("一覧は list、行は listitem で、行の読み上げの名前は名前・時刻・ツール名・状態（AGENT-051）", () => {
    const { panel, items, store } = two();
    const list = panel.element.querySelector("ol")!;

    expect(list.getAttribute("role")).toBe("list");
    expect(list.getAttribute("aria-label")).toBe(LIST_LABEL);
    expect(items().map((i) => i.getAttribute("role"))).toEqual(["listitem", "listitem"]);
    expect(items()[0].getAttribute("aria-label")).toBe("claude-code、09:05、insert_text、未確認");
    store.confirm(store.edits()[0].editId);
    expect(items()[0].getAttribute("aria-label")).toBe("claude-code、09:05、insert_text、確認済み");
  });

  it("Tab で入るのは 1 つの行だけで、前にフォーカスのあった行（なければ最初の行）", () => {
    const { panel, items, store } = two();

    expect(items().map((i) => i.tabIndex)).toEqual([0, -1]);
    expect(panel.element.querySelector<HTMLButtonElement>(".agent-edits-row")!.tabIndex).toBe(-1);
    items()[1].focus();
    expect(items().map((i) => i.tabIndex)).toEqual([-1, 0]);
    // 出し直しても、前にフォーカスのあった行のまま。
    (document.activeElement as HTMLElement).blur();
    store.confirm(store.edits()[0].editId);
    expect(items().map((i) => i.tabIndex)).toEqual([-1, 0]);
  });

  it("Tab で止まる行の中のボタンは、Tab で入る行のものだけ", () => {
    const { items, store } = two();
    const buttons = (item: HTMLElement) =>
      Array.from(item.querySelectorAll<HTMLButtonElement>(".agent-edit-buttons button")).map(
        (b) => b.tabIndex,
      );

    expect(buttons(items()[0])).toEqual([0, 0]);
    expect(buttons(items()[1])).toEqual([-1, -1]);
    items()[1].focus();
    expect(buttons(items()[0])).toEqual([-1, -1]);
    expect(buttons(items()[1])).toEqual([0, 0]);
    // 出し直したあとも、Tab で入る行のボタンだけ。
    (document.activeElement as HTMLElement).blur();
    store.confirm(store.edits()[0].editId);
    expect(buttons(items()[0]).every((i) => i === -1)).toBe(true);
    expect(buttons(items()[1])).toEqual([0, 0]);
  });

  it("最初の行にフォーカスを移す。行がなければ移さない", () => {
    const empty = setup();
    expect(empty.panel.focusFirst()).toBe(false);

    const { panel, items } = two();
    expect(panel.focusFirst()).toBe(true);
    expect(document.activeElement).toBe(items()[0]);
  });

  it("↑・↓ で行を移り（端では止まる）、Return で範囲を選んでも行に残り、Esc で知らせる（AGENT-052）", () => {
    const { panel, items, store, onSelect, onEscape } = two();
    panel.focusFirst();

    press(items()[0], "ArrowUp");
    expect(document.activeElement).toBe(items()[0]);
    press(items()[0], "ArrowDown");
    expect(document.activeElement).toBe(items()[1]);
    press(items()[1], "ArrowDown");
    expect(document.activeElement).toBe(items()[1]);
    press(items()[1], "Enter");
    expect(onSelect).toHaveBeenCalledWith(store.edits()[1]);
    expect(document.activeElement).toBe(items()[1]);
    press(items()[1], "Escape");
    expect(onEscape).toHaveBeenCalledTimes(1);
  });

  it("行の中のボタンを押したあとも、フォーカスは行の中に残す（AGENT-053）", () => {
    const { panel, buttons, store } = two();
    const panelWith = createAgentEditsPanel({
      onSelect: () => {},
      onConfirmAll: () => {},
      onConfirm: (edit) => store.confirm(edit.editId),
      onRevert: (edit) => store.setReverted(edit.editId, true),
    });
    panel.element.replaceWith(panelWith.element);
    store.subscribe(() => panelWith.render(store.edits()));
    panelWith.render(store.edits());
    const item = () => panelWith.element.querySelectorAll<HTMLElement>(".agent-edits-item")[0];
    const [confirm] = buttons(item());
    confirm.focus();

    confirm.click();
    // 押した「確認済みにする」は押せなくなったので、その行に移る。
    expect(document.activeElement).toBe(item());
    const revert = buttons(item())[1];
    revert.focus();
    revert.click();
    expect(store.edits()[0].status).toBe("取り消し済み");
    expect(document.activeElement).toBe(item());
  });

  it("出し直しても、押せるままのボタンにはフォーカスを残す", () => {
    const { buttons, items, store } = two();
    const revert = buttons(items()[0])[1];
    revert.focus();

    store.confirm(store.edits()[0].editId);

    expect(items()[0].dataset.editId).toBe(store.edits()[0].editId);
    expect(document.activeElement).not.toBe(revert);
    expect(document.activeElement).toBe(buttons(items()[0])[1]);
  });
});
