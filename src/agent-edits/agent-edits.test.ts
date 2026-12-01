import type { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { flush } from "../document/test-support";
import { type EditorHandle, mountEditor } from "../editor/editor";
import { createAgentEditsUi } from "./agent-edits";
import { AGENT_EDIT_ADDED, AGENT_SESSION_ENDED, AGENT_SESSION_STARTED } from "./backend";
import { REVERT_BLOCKED_MESSAGE } from "./actions";
import { createTooltipContent } from "./decorations";
import type { AgentEditsSnapshot } from "./store";
import { agentEdit, BLUE, session } from "./test-support";

const RED = "#dc2626";

const cleanups: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/** 本体の正本・画面の Y.Doc（更新はすぐ届く）・エディタ・下端の欄・右の欄。 */
async function setup(
  content: string,
  snapshot: AgentEditsSnapshot = { sessions: [], edits: [] },
  connect: () => Promise<AgentEditsSnapshot> = async () => snapshot,
) {
  const backend = new Y.Doc();
  const text = backend.getText("content");
  text.insert(0, content);
  const doc = new Y.Doc();
  Y.applyUpdate(doc, Y.encodeStateAsUpdate(backend));
  backend.on("update", (update: Uint8Array) => Y.applyUpdate(doc, update, "backend"));
  const handlers = new Map<string, (payload: unknown) => void>();
  const listen = async (event: string, handler: (payload: unknown) => void) => {
    handlers.set(event, handler);
    return () => handlers.delete(event);
  };
  const side = document.createElement("div");
  side.hidden = true;
  const statusBar = document.createElement("div");
  const host = { side, statusBar };
  const announce = vi.fn<(message: string) => void>();
  const ui = createAgentEditsUi(host, doc, { listen, backend: { connect }, announce });
  const root = document.createElement("div");
  document.body.append(root, statusBar, side);
  const editor: EditorHandle = mountEditor(root, {
    ytext: doc.getText("content"),
    fileName: "a.md",
    extensions: [ui.extension],
  });
  const disconnect = await ui.connect(editor.view, {
    ytext: doc.getText("content"),
    undoManager: editor.undoManager,
  });
  cleanups.push(() => {
    disconnect();
    editor.destroy();
  });
  const send = async (event: string, payload?: unknown) => {
    handlers.get(event)?.(payload);
    await flush();
  };
  return { text, doc, ui, editor, view: editor.view, side, statusBar, send, handlers, announce };
}

const highlights = (view: EditorView) =>
  Array.from(view.dom.querySelectorAll<HTMLElement>(".agent-edit-highlight"));
const cursors = (view: EditorView) =>
  Array.from(view.dom.querySelectorAll<HTMLElement>(".agent-cursor"));

describe("createAgentEditsUi", () => {
  it("エージェントの編集を色の背景で強調し、終わりに名前の札のカーソルを出す（AGENT-001・AGENT-017）", async () => {
    const { text, view, send, statusBar } = await setup("一\n");
    await send(AGENT_SESSION_STARTED, session("s1", "claude-code"));

    await send(AGENT_EDIT_ADDED, agentEdit(text, 2, 0, "追加の文"));

    const [highlight] = highlights(view);
    expect(highlight.textContent).toBe("追加の文");
    expect(highlight.style.backgroundColor).toBe(
      "rgba(37, 99, 235, var(--agent-highlight-alpha, 0.18))",
    );
    const [cursor] = cursors(view);
    expect(cursor.style.backgroundColor).toBe("rgb(37, 99, 235)");
    const label = cursor.querySelector<HTMLElement>(".agent-cursor-label")!;
    expect(label.textContent).toBe("claude-code");
    expect(label.style.backgroundColor).toBe("rgb(37, 99, 235)");
    // カーソルは `追加の文` の直後。
    expect(view.posAtDOM(cursor)).toBe(6);
    expect(statusBar.textContent).toBe("●claude-code");
  });

  it("人間が前に打っても、強調とカーソルは同じ文字の間に留まる（AGENT-019）", async () => {
    const { text, view, send } = await setup("一\n");
    await send(AGENT_SESSION_STARTED, session("s1", "claude-code"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 2, 0, "追加の文"));

    view.dispatch({ changes: { from: 2, insert: "人間" }, userEvent: "input.type" });
    await flush();

    expect(view.state.doc.toString()).toBe("一\n人間追加の文");
    expect(highlights(view).map((h) => h.textContent)).toEqual(["追加の文"]);
    expect(view.posAtDOM(cursors(view)[0])).toBe(8);
  });

  it("名前のもとの違う 2 つのエージェントの強調とカーソルは、本体が付けた別の色で出る（AGENT-003）", async () => {
    const { text, view, send } = await setup("一\n二\n");
    await send(AGENT_SESSION_STARTED, session("a", "claude-code", undefined, BLUE));
    await send(AGENT_SESSION_STARTED, session("b", "codex", undefined, RED));

    await send(AGENT_EDIT_ADDED, agentEdit(text, 0, 0, "A", { sessionId: "a", color: BLUE }));
    await send(
      AGENT_EDIT_ADDED,
      agentEdit(text, 4, 0, "B", { sessionId: "b", agentName: "codex", color: RED }),
    );

    expect(highlights(view).map((h) => h.style.backgroundColor)).toEqual([
      "rgba(37, 99, 235, var(--agent-highlight-alpha, 0.18))",
      "rgba(220, 38, 38, var(--agent-highlight-alpha, 0.18))",
    ]);
    expect(cursors(view).map((c) => c.style.backgroundColor)).toEqual([
      "rgb(37, 99, 235)",
      "rgb(220, 38, 38)",
    ]);
  });

  it("重なる範囲は新しい編集の強調を上にする", async () => {
    const { text, view, send } = await setup("");
    await send(AGENT_SESSION_STARTED, session("a", "a", undefined, BLUE));
    await send(AGENT_SESSION_STARTED, session("b", "b", undefined, RED));

    await send(
      AGENT_EDIT_ADDED,
      agentEdit(text, 0, 0, "古い古い", { sessionId: "a", color: BLUE }),
    );
    await send(AGENT_EDIT_ADDED, agentEdit(text, 2, 0, "新", { sessionId: "b", color: RED }));

    expect(highlights(view).map((h) => [h.textContent, h.style.backgroundColor])).toEqual([
      ["古い", "rgba(37, 99, 235, var(--agent-highlight-alpha, 0.18))"],
      ["新", "rgba(220, 38, 38, var(--agent-highlight-alpha, 0.18))"],
      ["古い", "rgba(37, 99, 235, var(--agent-highlight-alpha, 0.18))"],
    ]);
  });

  it("消しただけの編集は強調せず、消した位置にカーソルを出す（AGENT-010・AGENT-019）", async () => {
    const { text, view, send } = await setup("a消す文b");
    await send(AGENT_SESSION_STARTED, session("s1"));

    await send(AGENT_EDIT_ADDED, agentEdit(text, 1, 3, "", { tool: "replace_text" }));

    expect(view.state.doc.toString()).toBe("ab");
    expect(highlights(view)).toEqual([]);
    const [cursor] = cursors(view);
    expect(view.posAtDOM(cursor)).toBe(1);
  });

  it("セッションが終わったらカーソルと下端の名前を消し、強調は残す（AGENT-012）", async () => {
    const { text, view, send, statusBar } = await setup("");
    await send(AGENT_SESSION_STARTED, session("s1", "claude-code"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 0, 0, "文"));

    await send(AGENT_SESSION_ENDED, session("s1", "claude-code"));

    expect(cursors(view)).toEqual([]);
    expect(statusBar.textContent).toBe("エージェントの接続なし");
    expect(highlights(view)).toHaveLength(1);
  });

  it("開く前に始まっていたセッションは、つないだときに始まった順に出る（AGENT-016）", async () => {
    const { statusBar, send } = await setup("", {
      sessions: [
        session("b", "B", "2026-11-28T00:02:00.000Z", RED),
        session("a", "A", "2026-11-28T00:01:00.000Z", BLUE),
      ],
      edits: [],
    });
    await send(AGENT_SESSION_STARTED, session("c", "C", undefined, "#16a34a"));

    const marks = Array.from(
      statusBar.querySelectorAll<HTMLElement>(".agent-presence-item"),
      (item) => [
        item.textContent,
        item.querySelector<HTMLElement>(".agent-presence-mark")!.style.color,
      ],
    );
    expect(marks).toEqual([
      ["●A", "rgb(37, 99, 235)"],
      ["●B", "rgb(220, 38, 38)"],
      ["●C", "rgb(22, 163, 74)"],
    ]);
  });

  it("本体につなげなくても、届いたイベントで出す", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { statusBar, send } = await setup("", undefined, async () => {
      throw "つなげません";
    });

    await send(AGENT_SESSION_STARTED, session("s1", "claude-code"));

    expect(statusBar.textContent).toBe("●claude-code");
  });

  it("一覧の行を押すとその範囲を選び、消しただけならその位置にカーソルを置く（AGENT-011・AGENT-021）", async () => {
    const { text, view, send, side } = await setup("一\n消す文\n");
    await send(AGENT_SESSION_STARTED, session("s1"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 0, 0, "追加"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 4, 3, "", { tool: "replace_text" }));
    const rows = Array.from(side.querySelectorAll<HTMLElement>(".agent-edits-row"));

    rows[1].click();
    expect(view.state.selection.main).toMatchObject({ from: 0, to: 2 });
    rows[0].click();
    expect(view.state.selection.main).toMatchObject({ from: 4, to: 4 });
    expect(rows[0].querySelector(".agent-edits-text")!.textContent).toBe("（削除）消す文");
  });

  it("「すべて確認済みにする」で未確認の編集をすべて確認済みにし、強調を消す（AGENT-011・AGENT-022）", async () => {
    const { text, view, send, side } = await setup("");
    await send(AGENT_SESSION_STARTED, session("s1"));
    for (const chunk of ["一", "二", "三"]) {
      await send(AGENT_EDIT_ADDED, agentEdit(text, text.length, 0, chunk));
    }
    const confirmAll = side.querySelector<HTMLButtonElement>(".agent-edits-confirm-all")!;
    const statuses = () =>
      Array.from(side.querySelectorAll(".agent-edits-status"), (s) => s.textContent);

    expect(Array.from(side.querySelectorAll(".agent-edits-text"), (s) => s.textContent)).toEqual([
      "三",
      "二",
      "一",
    ]);
    confirmAll.click();
    await flush();

    expect(statuses()).toEqual(["確認済み", "確認済み", "確認済み"]);
    expect(confirmAll.disabled).toBe(true);
    expect(highlights(view)).toEqual([]);
  });

  it("浮かぶ枠の「確認済みにする」で確認済みにして強調を消す。「取り消す」はまだ押せる（AGENT-002・AGENT-008・AGENT-018）", async () => {
    const { text, view, send, ui } = await setup("");
    await send(AGENT_SESSION_STARTED, session("s1"));
    const at = new Date(2026, 10, 28, 9, 5).toISOString();
    await send(AGENT_EDIT_ADDED, agentEdit(text, 0, 0, "追加の文", { at }));
    const [edit] = ui.store.edits();
    const onRevert = vi.fn();

    const tooltip = createTooltipContent(edit, {
      onConfirm: () => ui.store.confirm(edit.editId),
      onRevert,
    });
    const buttons = () => Array.from(tooltip.dom.querySelectorAll("button"));
    const [confirm, revert] = buttons();
    expect(tooltip.dom.querySelector(".agent-edit-tooltip-title")!.textContent).toBe(
      "claude-code · 09:05 · insert_text",
    );
    expect([confirm.textContent, revert.textContent]).toEqual(["確認済みにする", "取り消す"]);
    expect([confirm.disabled, revert.disabled]).toEqual([false, false]);
    confirm.click();
    await flush();
    tooltip.render();

    expect(ui.store.edits()[0].status).toBe("確認済み");
    expect(highlights(view)).toEqual([]);
    expect(buttons().map((b) => b.disabled)).toEqual([true, false]);
    buttons()[1].click();
    expect(onRevert).toHaveBeenCalledWith(edit);
  });

  it("一覧の「取り消す」で古い文に戻して強調を消し、Cmd+Z で戻すと強調も戻る（AGENT-005・AGENT-009・AGENT-027）", async () => {
    const { text, doc, view, send, side, editor, ui } = await setup("前古い文後");
    await send(AGENT_SESSION_STARTED, session("s1"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    const revert = () =>
      Array.from(side.querySelectorAll<HTMLButtonElement>(".agent-edits-item button")).find(
        (b) => b.textContent === "取り消す",
      );
    const status = () => side.querySelector(".agent-edits-status")!.textContent;

    revert()!.click();
    await flush();

    expect(view.state.doc.toString()).toBe("前古い文後");
    expect(doc.getText("content").toString()).toBe("前古い文後");
    expect(status()).toBe("取り消し済み");
    expect(revert()).toBeUndefined();
    expect(highlights(view)).toEqual([]);
    expect(ui.store.edits()).toHaveLength(1);
    // 行のボタンでは選択しない。
    expect(view.state.selection.main).toMatchObject({ from: 0, to: 0 });

    editor.undo();
    await flush();
    expect(view.state.doc.toString()).toBe("前新しい文後");
    expect(status()).toBe("未確認");
    expect(highlights(view).map((h) => h.textContent)).toEqual(["新しい文"]);

    editor.redo();
    await flush();
    expect(view.state.doc.toString()).toBe("前古い文後");
    expect(status()).toBe("取り消し済み");
    expect(highlights(view)).toEqual([]);
  });

  it("人間が範囲の中に打つと変更済みになり、取り消せない理由を出す。強調は出たまま（AGENT-007・AGENT-023）", async () => {
    const { text, view, send, side, editor } = await setup("前古い文後");
    await send(AGENT_SESSION_STARTED, session("s1"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));

    view.dispatch({ changes: { from: 3, insert: "とても" } });
    await flush();

    const item = side.querySelector<HTMLElement>(".agent-edits-item")!;
    const buttons = Array.from(
      item.querySelectorAll<HTMLButtonElement>(".agent-edit-buttons button"),
    );
    expect(item.querySelector(".agent-edits-status")!.textContent).toBe("変更済み");
    expect(buttons.map((b) => b.disabled)).toEqual([true, true]);
    expect(item.querySelector(".agent-edit-note")!.textContent).toBe(REVERT_BLOCKED_MESSAGE);
    expect(
      highlights(view)
        .map((h) => h.textContent)
        .join(""),
    ).toBe("新しとてもい文");

    editor.undo();
    await flush();
    expect(side.querySelector(".agent-edits-status")!.textContent).toBe("未確認");
    expect(side.querySelector(".agent-edit-note")).toBeNull();
  });
});

describe("キーボードと読み上げ", () => {
  const cursorAt = (view: EditorView, pos: number) => view.dispatch({ selection: { anchor: pos } });

  it("カーソルの編集を確認済みにして読ませ、続けては何もしないが取り消しはできる（AGENT-044）", async () => {
    const { text, view, send, ui, announce } = await setup("一\n");
    await send(AGENT_SESSION_STARTED, session("s1", "claude-code"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 2, 0, "追加の文"));
    cursorAt(view, 4);

    expect(ui.menuState()).toEqual({ next: true, confirm: true, revert: true });
    ui.run("confirm");
    await flush();
    expect(ui.store.edits()[0].status).toBe("確認済み");
    expect(highlights(view)).toEqual([]);
    expect(announce).toHaveBeenLastCalledWith("確認済みにしました");
    expect(ui.menuState()).toEqual({ next: false, confirm: false, revert: true });

    ui.run("confirm");
    expect(announce).toHaveBeenCalledTimes(1);
    ui.run("revert");
    await flush();
    expect(view.state.doc.toString()).toBe("一\n");
    expect(announce).toHaveBeenLastCalledWith("取り消しました");
  });

  it("取り消して読ませ、Cmd+Z で戻すと未確認に戻る（AGENT-045）", async () => {
    const { text, view, send, ui, editor, announce } = await setup("前古い文後");
    await send(AGENT_SESSION_STARTED, session("s1"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    cursorAt(view, 2);

    ui.run("revert");
    await flush();
    expect(view.state.doc.toString()).toBe("前古い文後");
    expect(ui.store.edits()[0].status).toBe("取り消し済み");
    expect(announce).toHaveBeenLastCalledWith("取り消しました");

    editor.undo();
    await flush();
    expect(view.state.doc.toString()).toBe("前新しい文後");
    expect(ui.store.edits()[0].status).toBe("未確認");
  });

  it("変更済みの編集は取り消さずに理由を読ませ、範囲の外ではどちらも押せない（AGENT-047）", async () => {
    const { text, view, send, ui, announce } = await setup("前古い文後\n次の行");
    await send(AGENT_SESSION_STARTED, session("s1"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 1, 3, "新しい文", { tool: "replace_text" }));
    view.dispatch({ changes: { from: 3, insert: "とても" } });
    await flush();
    cursorAt(view, 4);

    expect(ui.menuState()).toMatchObject({ confirm: false, revert: false });
    ui.run("revert");
    expect(view.state.doc.toString()).toBe("前新しとてもい文後\n次の行");
    expect(announce).toHaveBeenLastCalledWith(REVERT_BLOCKED_MESSAGE);
    cursorAt(view, view.state.doc.length);
    expect(ui.menuState()).toMatchObject({ confirm: false, revert: false });
  });

  it("重なった編集は新しい方だけを取り消す（AGENT-048）", async () => {
    const { text, view, send, ui } = await setup("");
    await send(AGENT_SESSION_STARTED, session("s1", "claude-code"));
    await send(AGENT_SESSION_STARTED, session("s2", "codex"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 0, 0, "一二三四"));
    await send(
      AGENT_EDIT_ADDED,
      agentEdit(text, 1, 2, "五六", { sessionId: "s2", agentName: "codex", tool: "replace_text" }),
    );
    cursorAt(view, 2);

    ui.run("revert");
    await flush();

    expect(view.state.doc.toString()).toBe("一二三四");
    expect(ui.store.edits().map((e) => [e.agentName, e.status])).toEqual([
      ["codex", "取り消し済み"],
      ["claude-code", "未確認"],
    ]);
  });

  it("次・前のエージェントの編集の範囲を選び、エディタにフォーカスを置く（AGENT-046）", async () => {
    const { text, view, send, ui } = await setup("一\n二\n三\n四\n");
    await send(AGENT_SESSION_STARTED, session("s1"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 4, 0, "甲"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 9, 0, "乙"));
    cursorAt(view, 0);

    ui.run("next");
    expect(view.state.selection.main).toMatchObject({ from: 4, to: 5 });
    expect(view.hasFocus).toBe(true);
    ui.run("next");
    expect(view.state.selection.main).toMatchObject({ from: 9, to: 10 });
    ui.run("next");
    expect(view.state.selection.main).toMatchObject({ from: 4, to: 5 });
    cursorAt(view, 0);
    ui.run("previous");
    expect(view.state.selection.main).toMatchObject({ from: 9, to: 10 });
  });

  it("一覧と浮かぶ枠のボタンでも読ませ、浮かぶ枠は行と同じ名前の group にする（AGENT-051・AGENT-053）", async () => {
    const { text, send, side, ui, announce } = await setup("");
    await send(AGENT_SESSION_STARTED, session("s1"));
    const at = new Date(2026, 10, 28, 9, 5).toISOString();
    await send(AGENT_EDIT_ADDED, agentEdit(text, 0, 0, "追加の文", { at }));
    const [edit] = ui.store.edits();
    const tooltip = createTooltipContent(edit, { onConfirm: () => {}, onRevert: () => {} });
    expect(tooltip.dom.getAttribute("role")).toBe("group");
    expect(tooltip.dom.getAttribute("aria-label")).toBe("claude-code、09:05、insert_text、未確認");

    const button = (label: string) =>
      Array.from(side.querySelectorAll<HTMLButtonElement>(".agent-edit-buttons button")).find(
        (b) => b.textContent === label,
      )!;
    button("確認済みにする").click();
    expect(announce).toHaveBeenLastCalledWith("確認済みにしました");
    button("取り消す").click();
    await flush();
    expect(announce).toHaveBeenLastCalledWith("取り消しました");
  });

  it("編集の範囲の始まりの行を数える", async () => {
    const { text, send, ui } = await setup("一\n二\n三\n四\n");
    await send(AGENT_SESSION_STARTED, session("s1"));
    await send(AGENT_EDIT_ADDED, agentEdit(text, 8, 0, "五"));

    expect(ui.lineOf(ui.store.edits()[0])).toBe(5);
  });
});
