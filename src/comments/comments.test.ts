import { EditorSelection } from "@codemirror/state";
import { afterEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { mountEditor } from "../editor/editor";
import { COMMENT_CHANGED, type ThreadPayload } from "./backend";
import { createCommentsUi } from "./comments";
import { EMPTY_MESSAGE, formatTime, RANGE_GONE_ERROR } from "./format";
import { AT, comment, fakeCommentsBackend, threadPayload } from "./test-support";

const cleanups: (() => void)[] = [];

afterEach(() => {
  cleanups.splice(0).forEach((cleanup) => cleanup());
  document.body.replaceChildren();
});

function fakeListen() {
  const handlers = new Map<string, (payload: unknown) => void>();
  return {
    listen: async (event: string, handler: (payload: unknown) => void) => {
      handlers.set(event, handler);
      return () => handlers.delete(event);
    },
    send: (event: string, payload?: unknown) => handlers.get(event)?.(payload),
  };
}

async function setup(
  content = "一\n古い文\n三\n",
  {
    table = false,
    threads = () => [],
  }: { table?: boolean; threads?: (ytext: Y.Text) => ThreadPayload[] } = {},
) {
  const doc = new Y.Doc();
  const ytext = doc.getText("content");
  ytext.insert(0, content);
  const fake = fakeCommentsBackend(() => ytext, threads(ytext));
  const events = fakeListen();
  const side = document.createElement("div");
  const editorRoot = document.createElement("div");
  document.body.append(editorRoot, side);
  const reveal = vi.fn();
  const flush = vi.fn(async () => true);
  const ui = createCommentsUi(side, doc, ytext, {
    listen: events.listen,
    backend: fake.backend,
    reveal,
    isEditorHidden: () => table,
    flush,
  });
  const editor = mountEditor(editorRoot, { ytext, fileName: "a.md", extensions: [ui.extension] });
  const disconnect = await ui.connect(editor.view);
  cleanups.push(() => {
    disconnect();
    editor.destroy();
  });
  const view = editor.view;
  return { doc, ytext, fake, events, side, ui, view, reveal, flush };
}

/** 範囲の強調の文字（区間ごと）。 */
const highlights = (root: HTMLElement) =>
  Array.from(root.querySelectorAll<HTMLElement>(".comment-highlight"), (el) => el.textContent);

/** 描き直しを待つ。 */
const settle = async () => {
  for (let i = 0; i < 5; i += 1) await Promise.resolve();
};

const type = (field: HTMLTextAreaElement, text: string) => {
  field.value = text;
  field.dispatchEvent(new Event("input", { bubbles: true }));
};

const key = (target: HTMLElement, init: KeyboardEventInit & { keyCode?: number }) => {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  if (init.keyCode !== undefined) Object.defineProperty(event, "keyCode", { value: init.keyCode });
  target.dispatchEvent(event);
  return event;
};

const select = (view: ReturnType<typeof mountEditor>["view"], from: number, to: number) =>
  view.dispatch({ selection: EditorSelection.single(from, to) });

describe("コメントを付ける", () => {
  it("選んだ範囲に Cmd+Enter で付けると、札と強調が出て、入力欄を閉じてエディタにフォーカスを戻す（COMMENT-018）", async () => {
    const { ui, view, fake, side, reveal, flush } = await setup();
    select(view, 2, 5);

    ui.startNew();
    expect(reveal).toHaveBeenCalled();
    expect(ui.panel.composerOpen).toBe(true);
    expect(document.activeElement).toBe(ui.panel.composer.field);
    expect(side.querySelector(".comment-composer .comment-quote")!.textContent).toBe("古い文");
    await settle();
    // 入力している間は、付ける範囲を選んでいるスレッドと同じ強調で仮に出す。
    expect(view.dom.querySelector(".comment-highlight-selected")?.textContent).toBe("古い文");

    type(ui.panel.composer.field, "言い換えたい");
    key(ui.panel.composer.field, { key: "Enter", metaKey: true });
    await settle();

    expect(flush).toHaveBeenCalled();
    expect(fake.backend.add).toHaveBeenCalledTimes(1);
    expect(fake.threads()[0].quotedText).toBe("古い文");
    expect(ui.panel.composerOpen).toBe(false);
    const card = ui.panel.card("thread-1")!;
    expect(card.querySelector(".comment-quote")!.textContent).toBe("古い文");
    expect(card.querySelector(".comment-author")!.textContent).toBe("あなた");
    expect(card.querySelector(".comment-time")!.textContent).toBe(formatTime(new Date(AT)));
    expect(card.querySelector(".comment-text")!.textContent).toBe("言い換えたい");
    expect(ui.store.selected).toBe("thread-1");
    expect(document.activeElement).toBe(view.contentDOM);
    expect(highlights(view.dom)).toEqual(["古い文"]);
  });

  it("文字を選んでいないときと表で表示しているときは付けられない（COMMENT-019）", async () => {
    const { ui, view } = await setup();
    select(view, 2, 2);
    expect(ui.canAdd()).toBe(false);
    ui.startNew();
    expect(ui.panel.composerOpen).toBe(false);
    select(view, 2, 5);
    expect(ui.canAdd()).toBe(true);

    const table = await setup("a,b\n", { table: true });
    select(table.view, 0, 1);
    expect(table.ui.canAdd()).toBe(false);
  });

  it("複数の選択のときは主な選択の範囲に付ける", async () => {
    const { ui, view, fake } = await setup();
    view.dispatch({
      selection: EditorSelection.create(
        [EditorSelection.range(0, 1), EditorSelection.range(2, 5)],
        1,
      ),
    });
    ui.startNew();
    type(ui.panel.composer.field, "x");
    ui.panel.composer.submitButton!.click();
    await settle();
    expect(fake.threads()[0].quotedText).toBe("古い文");
  });

  it("空白だけは付けず、Enter は改行、文字の数を出し、Esc でやめる（COMMENT-026）", async () => {
    const { ui, view, fake, side } = await setup();
    select(view, 2, 5);
    ui.startNew();
    const { field, submitButton } = ui.panel.composer;
    const counter = side.querySelector<HTMLElement>(".comment-composer .comment-counter")!;

    // Cmd+Shift+Enter はメニューの「エージェントに知らせる」に任せ、付けない。
    type(field, "言い換えたい");
    expect(key(field, { key: "Enter", metaKey: true, shiftKey: true }).defaultPrevented).toBe(
      false,
    );
    await settle();
    expect(fake.backend.add).not.toHaveBeenCalled();

    type(field, "  \n\t ");
    expect(submitButton!.disabled).toBe(true);
    key(field, { key: "Enter", metaKey: true });
    expect(key(field, { key: "Enter" }).defaultPrevented).toBe(false);
    await settle();
    expect(fake.backend.add).not.toHaveBeenCalled();

    type(field, "あ".repeat(4501));
    expect(counter.hidden).toBe(false);
    expect(counter.textContent).toBe("4501 / 5000");
    expect(counter.classList.contains("over")).toBe(false);
    type(field, "あ".repeat(5001));
    expect(counter.textContent).toBe("5001 / 5000");
    expect(counter.classList.contains("over")).toBe(true);
    expect(submitButton!.disabled).toBe(true);

    key(field, { key: "Escape" });
    await settle();
    expect(ui.panel.composerOpen).toBe(false);
    expect(ui.store.draft).toBeNull();
    expect(view.dom.querySelector(".comment-highlight")).toBeNull();
    expect(document.activeElement).toBe(view.contentDOM);
    expect(fake.backend.add).not.toHaveBeenCalled();
  });

  it("IME の変換中の Cmd+Enter・Enter では付けない", async () => {
    const { ui, view, fake } = await setup();
    select(view, 2, 5);
    ui.startNew();
    type(ui.panel.composer.field, "なおして");
    key(ui.panel.composer.field, { key: "Enter", metaKey: true, isComposing: true });
    key(ui.panel.composer.field, { key: "Enter", metaKey: true, keyCode: 229 });
    await settle();
    expect(fake.backend.add).not.toHaveBeenCalled();
  });

  it("入力している間に範囲の文字が消えたら付けず、入力を残して理由を出す（COMMENT-027）", async () => {
    const { ui, view, fake, ytext, side } = await setup();
    select(view, 2, 5);
    ui.startNew();
    type(ui.panel.composer.field, "直して");
    // エージェントが replace_text で消した（本体から届いた）。
    ytext.delete(2, 3);
    await settle();
    expect(view.dom.querySelector(".comment-highlight")).toBeNull();

    ui.panel.composer.submitButton!.click();
    await settle();

    expect(fake.backend.add).not.toHaveBeenCalled();
    const error = side.querySelector<HTMLElement>(".comment-composer .comment-error")!;
    expect(error.hidden).toBe(false);
    expect(error.textContent).toBe(RANGE_GONE_ERROR);
    expect(ui.panel.composer.field.value).toBe("直して");
  });

  it("本体がエラーを返したら、その文を出して入力を残す（COMMENT-028）", async () => {
    const { ui, view, fake, side } = await setup();
    fake.fail("INVALID_ARGUMENT: この文書のスレッドは 500 個までです。");
    select(view, 2, 5);
    ui.startNew();
    type(ui.panel.composer.field, "追加");
    key(ui.panel.composer.field, { key: "Enter", metaKey: true });
    await settle();

    const error = side.querySelector<HTMLElement>(".comment-composer .comment-error")!;
    expect(error.textContent).toBe("INVALID_ARGUMENT: この文書のスレッドは 500 個までです。");
    expect(error.getAttribute("role")).toBe("alert");
    expect(ui.panel.composer.field.value).toBe("追加");
    expect(ui.panel.composer.field.getAttribute("aria-describedby")).toContain(error.id);
  });
});

describe("右の欄のコメント", () => {
  it("スレッドがないときは案内を出す（COMMENT-025）", async () => {
    const { side } = await setup();
    const empty = side.querySelector<HTMLElement>(".comments-empty")!;
    expect(empty.hidden).toBe(false);
    expect(empty.textContent).toBe(EMPTY_MESSAGE);
  });

  it("エージェントのスレッドが届くと札と強調を出し、札を押して Enter で返信する（COMMENT-020）", async () => {
    const agentThread = (ytext: Y.Text) =>
      threadPayload(ytext, 1, 2, 5, {
        comments: [comment("comment-1", "直しますか", { kind: "agent", name: "claude-code" })],
      });
    // 本体にはあるが、画面にはイベントで届く。
    const { ui, view, ytext, events, fake } = await setup(undefined, {
      threads: (y) => [agentThread(y)],
    });
    ui.store.load([]);
    events.send(COMMENT_CHANGED, { documentId: "doc-1", thread: agentThread(ytext) });
    await settle();
    const card = ui.panel.card("thread-1")!;
    expect(card.querySelector(".comment-author")!.textContent).toBe("claude-code");
    expect(card.querySelector(".comment-text")!.textContent).toBe("直しますか");
    expect(highlights(view.dom)).toEqual(["古い文"]);

    card.click();
    expect(ui.store.selected).toBe("thread-1");
    const reply = ui.panel.reply.field;
    expect(card.contains(reply)).toBe(true);
    await settle();
    expect(view.dom.querySelector(".comment-highlight-selected")?.textContent).toBe("古い文");

    type(reply, "一行目");
    expect(key(reply, { key: "Enter", shiftKey: true }).defaultPrevented).toBe(false);
    expect(fake.backend.reply).not.toHaveBeenCalled();
    type(reply, "了解");
    key(reply, { key: "Enter" });
    await settle();
    expect(fake.backend.reply).toHaveBeenCalledWith("thread-1", "了解");
    expect(reply.value).toBe("");
    expect(ui.store.selected).toBe("thread-1");
    expect(Array.from(card.querySelectorAll(".comment-text"), (el) => el.textContent)).toEqual([
      "直しますか",
      "了解",
    ]);
  });

  it("出し直しても、選んでいるスレッドと返信の欄の入力・フォーカスは変えない", async () => {
    const { ui, ytext, events } = await setup(undefined, {
      threads: (y) => [threadPayload(y, 1, 2, 5), threadPayload(y, 2, 6, 7)],
    });
    ui.panel.card("thread-2")!.click();
    const reply = ui.panel.reply.field;
    type(reply, "打ちかけ");
    reply.focus();

    events.send(COMMENT_CHANGED, {
      documentId: "doc-1",
      thread: threadPayload(ytext, 3, 0, 1, {
        comments: [comment("comment-3", "新しい", { kind: "agent", name: "a" })],
      }),
    });
    await settle();

    expect(ui.store.selected).toBe("thread-2");
    expect(reply.value).toBe("打ちかけ");
    expect(document.activeElement).toBe(reply);
    expect(ui.panel.card("thread-3")).toBeDefined();
  });

  it("「解決」で解決済みの中に移して強調を消し、「再び開く」で戻す（COMMENT-021）", async () => {
    const { ui, view, fake, side } = await setup(undefined, {
      threads: (y) => [threadPayload(y, 1, 2, 5)],
    });
    await settle();
    const card = ui.panel.card("thread-1")!;
    const toggle = side.querySelector<HTMLButtonElement>(".comments-resolved-toggle")!;
    expect(toggle.hidden).toBe(true);
    ui.store.select("thread-1");

    card.querySelector<HTMLButtonElement>(".comment-state-button")!.click();
    await settle();

    expect(fake.backend.resolve).toHaveBeenCalledWith("thread-1");
    expect(side.querySelector(".comments-resolved")!.contains(card)).toBe(true);
    expect(toggle.hidden).toBe(false);
    expect(toggle.textContent).toBe("解決済み（1）");
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(highlights(view.dom)).toEqual([]);
    expect(ui.store.selected).toBe("thread-1");

    toggle.click();
    expect(side.querySelector<HTMLElement>(".comments-resolved")!.hidden).toBe(false);
    const reopen = card.querySelector<HTMLButtonElement>(".comment-state-button")!;
    expect(reopen.getAttribute("aria-label")).toBe("再び開く");
    reopen.click();
    await settle();

    expect(side.querySelector(".comments-list:not(.comments-resolved)")!.contains(card)).toBe(true);
    expect(toggle.hidden).toBe(true);
    expect(highlights(view.dom)).toEqual(["古い文"]);
  });

  it("範囲の文字を消すと札に知らせを出し、強調を消し、後ろに並べ、押してもスクロールしない（COMMENT-022）", async () => {
    const { ui, view, side } = await setup(undefined, {
      threads: (y) => [threadPayload(y, 1, 2, 5), threadPayload(y, 2, 6, 7)],
    });
    view.dispatch({ changes: { from: 2, to: 5 } });
    await settle();

    const card = ui.panel.card("thread-1")!;
    expect(card.querySelector<HTMLElement>(".comment-range-deleted")!.hidden).toBe(false);
    expect(highlights(view.dom)).toEqual(["三"]);
    const list = side.querySelector(".comments-list")!;
    expect(Array.from(list.children)).toEqual([ui.panel.card("thread-2"), card]);
    expect(card.getAttribute("aria-label")).toContain("範囲がなくなりました");

    const dispatch = vi.spyOn(view, "dispatch");
    card.click();
    expect(ui.store.selected).toBe("thread-1");
    expect(dispatch.mock.calls.some(([spec]) => "effects" in (spec as object))).toBe(false);
  });

  it("札を押すと範囲までスクロールし、選択とカーソルは変えない（COMMENT-024）", async () => {
    const lines = Array.from({ length: 100 }, (_, i) => `行${i + 1}`).join("\n");
    const at = lines.indexOf("行90");
    const { ui, view } = await setup(lines, {
      threads: (y) => [threadPayload(y, 1, at, at + 3)],
    });
    select(view, 0, 0);
    const dispatch = vi.spyOn(view, "dispatch");

    ui.panel.card("thread-1")!.click();

    const scrolled = dispatch.mock.calls.filter(([spec]) => "effects" in (spec as object));
    expect(scrolled).toHaveLength(1);
    expect("selection" in (scrolled[0][0] as object)).toBe(false);
    expect(view.state.selection.main.from).toBe(0);
    expect(view.state.selection.main.to).toBe(0);
  });

  it("強調を押すと、そのスレッドを選び、右の欄を「コメント」で出す（COMMENT-023）", async () => {
    const { ui, view, reveal } = await setup(undefined, {
      threads: (y) => [threadPayload(y, 1, 2, 5)],
    });
    await settle();
    const scroll = vi.spyOn(ui.panel, "scrollToCard");

    view.dom
      .querySelector<HTMLElement>(".comment-highlight")!
      .dispatchEvent(new MouseEvent("click", { bubbles: true, button: 0 }));

    expect(ui.store.selected).toBe("thread-1");
    expect(reveal).toHaveBeenCalled();
    expect(scroll).toHaveBeenCalledWith("thread-1");
    await settle();
    expect(view.dom.querySelector(".comment-highlight-selected")?.textContent).toBe("古い文");
  });

  it("Esc で選ばない状態に戻す", async () => {
    const { ui } = await setup(undefined, { threads: (y) => [threadPayload(y, 1, 2, 5)] });
    const card = ui.panel.card("thread-1")!;
    key(card, { key: "Enter" });
    expect(ui.store.selected).toBe("thread-1");
    key(ui.panel.reply.field, { key: "Escape" });
    expect(ui.store.selected).toBeNull();
    expect(card.contains(ui.panel.reply.field)).toBe(false);
  });

  it("返信を送れなかったら理由を出して入力を残し、1 文字打つと消す（COMMENT-028）", async () => {
    const { ui, fake } = await setup(undefined, { threads: (y) => [threadPayload(y, 1, 2, 5)] });
    ui.panel.card("thread-1")!.click();
    fake.fail("本体と通信できません");
    const reply = ui.panel.reply.field;
    type(reply, "了解");
    key(reply, { key: "Enter" });
    await settle();

    const error = ui.panel.reply.element.querySelector<HTMLElement>(".comment-error")!;
    expect(error.hidden).toBe(false);
    expect(error.textContent).toBe("送れませんでした: 本体と通信できません");
    expect(reply.value).toBe("了解");
    type(reply, "了解。");
    expect(error.hidden).toBe(true);
  });

  it("並びは list、札は listitem で、読み上げの名前に範囲の文字・数・状態を含める（COMMENT-029）", async () => {
    const { ui, side } = await setup(undefined, {
      threads: (y) => [
        threadPayload(y, 1, 2, 5, {
          comments: [comment("comment-1", "a"), comment("comment-2", "b")],
        }),
      ],
    });
    expect(side.querySelector(".comments-list")!.getAttribute("role")).toBe("list");
    const card = ui.panel.card("thread-1")!;
    expect(card.tagName).toBe("LI");
    const label = card.getAttribute("aria-label")!;
    expect(label).toContain("古い文");
    expect(label).toContain("コメント 2 件");
    expect(label).toContain("未解決");
    expect(card.tabIndex).toBe(0);
    expect(card.querySelector(".comment-state-button")!.getAttribute("aria-label")).toBe("解決");
    expect(ui.panel.reply.field.getAttribute("aria-label")).toBe("返信");
    expect(ui.panel.composer.field.getAttribute("aria-label")).toBe("コメントを追加");
  });
});
