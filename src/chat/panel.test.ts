import { afterEach, describe, expect, it, vi } from "vitest";
import type { ChatPanelState } from "./backend";
import {
  clampChatPanelWidth,
  createChatPanel,
  HIDE_LABEL,
  NO_AGENT_MESSAGE,
  PANEL_LABEL,
  shownChatPanelWidth,
} from "./panel";
import { agentMessage, fakeChatBackend, humanMessage } from "./test-support";

const panels: ReturnType<typeof createChatPanel>[] = [];

function setup({
  initial = { open: false, width: 360 } as ChatPanelState,
  windowWidth = 1200,
  ...options
}: Parameters<typeof fakeChatBackend>[0] & {
  initial?: ChatPanelState;
  windowWidth?: number;
} = {}) {
  const fake = fakeChatBackend(options);
  const container = document.createElement("div");
  const editor = document.createElement("textarea");
  container.append(editor);
  document.body.replaceChildren(container);
  const changes: ChatPanelState[] = [];
  let width = windowWidth;
  const restoreFocus = vi.fn(() => editor.focus());
  const panel = createChatPanel({
    backend: fake.backend,
    initial,
    setVisible: (element, shown) => {
      if (shown !== null) container.append(element);
      else element.remove();
    },
    onChange: (state) => changes.push(state),
    restoreFocus,
    windowWidth: () => width,
  });
  panels.push(panel);
  const texts = () => [...panel.element.querySelectorAll(".chat-text")].map((t) => t.textContent);
  const resize = (next: number) => {
    width = next;
    window.dispatchEvent(new Event("resize"));
  };
  return { ...fake, panel, container, editor, changes, restoreFocus, texts, resize };
}

const pointer = (type: string, clientX: number) =>
  Object.assign(new MouseEvent(type, { clientX, button: 0, cancelable: true }), { pointerId: 1 });

afterEach(() => {
  for (const panel of panels.splice(0)) panel.destroy();
  document.body.replaceChildren();
});

describe("幅の決め方", () => {
  it("覚える幅は 280〜640 の整数にする", () => {
    expect(clampChatPanelWidth(420)).toBe(420);
    expect(clampChatPanelWidth(100)).toBe(280);
    expect(clampChatPanelWidth(1000)).toBe(640);
    expect(clampChatPanelWidth(400.4)).toBe(400);
    expect(clampChatPanelWidth(Number.NaN)).toBe(360);
  });

  it("欄の左に 320px を残せないときは狭めて出す（280px より狭くしない）", () => {
    expect(shownChatPanelWidth(360, 1200)).toBe(360);
    expect(shownChatPanelWidth(640, 800)).toBe(480);
    expect(shownChatPanelWidth(360, 500)).toBe(280);
  });
});

describe("createChatPanel", () => {
  it("見出しの行・帯・履歴・送る欄を並べ、欄全体はチャットの complementary にする", () => {
    const { panel } = setup();
    expect(panel.element.getAttribute("role")).toBe("complementary");
    expect(panel.element.getAttribute("aria-label")).toBe(PANEL_LABEL);
    const body = panel.element.querySelector(".chat-panel-body")!;
    expect([...body.children].map((c) => c.className)).toEqual([
      "chat-panel-header",
      "chat-banner",
      "chat-history-wrap",
      "chat-composer",
    ]);
    expect(panel.element.querySelector(".chat-panel-title")!.textContent).toBe("チャット");
    expect(panel.hideButton.getAttribute("aria-label")).toBe(HIDE_LABEL);
    expect(panel.hideButton.title).toBe("チャットを隠す");
  });

  it("隠したまま開いたときは枠に入れず、本体の履歴も読まない", async () => {
    const { panel, container, state } = setup();
    await Promise.resolve();
    expect(panel.open).toBe(false);
    expect(container.contains(panel.element)).toBe(false);
    expect(state.loads).toBe(0);
  });

  it("出すと送る欄にフォーカスを置いて履歴を読み、隠すとエディタにフォーカスを戻す（CHAT-032）", async () => {
    const { panel, container, editor, changes, restoreFocus, texts } = setup({
      history: [humanMessage("見て", { messageId: "msg-1" })],
    });
    editor.focus();

    panel.toggle();
    expect(container.contains(panel.element)).toBe(true);
    expect(document.activeElement).toBe(panel.composer.field);
    await panel.loaded;
    expect(texts()).toEqual(["見て"]);
    expect(changes).toEqual([{ open: true, width: 360 }]);

    panel.toggle();
    expect(container.contains(panel.element)).toBe(false);
    expect(restoreFocus).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(editor);
    expect(changes.at(-1)).toEqual({ open: false, width: 360 });
  });

  it("フォーカスが欄の外にあるときに隠しても、フォーカスは動かさない", () => {
    const { panel, editor, restoreFocus } = setup({ initial: { open: true, width: 360 } });
    editor.focus();
    panel.hide();
    expect(restoreFocus).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(editor);
  });

  it("隠すボタンで隠す", () => {
    const { panel, container } = setup();
    panel.show();
    panel.hideButton.click();
    expect(panel.open).toBe(false);
    expect(container.contains(panel.element)).toBe(false);
  });

  it("記録で出していたウィンドウは開いたときから出し、フォーカスは取らない", async () => {
    const { panel, container, changes, texts } = setup({
      initial: { open: true, width: 420 },
      history: [agentMessage("直しました", { messageId: "msg-1" })],
    });
    expect(container.contains(panel.element)).toBe(true);
    expect(document.activeElement).not.toBe(panel.composer.field);
    expect(panel.element.style.width).toBe("420px");
    await panel.loaded;
    expect(texts()).toEqual(["直しました"]);
    expect(changes).toEqual([]);
  });

  it("隠して出し直しても、打ちかけの文字と履歴を残す（CHAT-036）", async () => {
    const { panel, texts } = setup({ history: [humanMessage("見て", { messageId: "msg-1" })] });
    panel.show();
    await panel.loaded;
    panel.composer.field.value = "打ちかけ";
    panel.composer.field.dispatchEvent(new InputEvent("input"));
    panel.hide();
    panel.show();
    expect(panel.composer.field.value).toBe("打ちかけ");
    expect(texts()).toEqual(["見て"]);
  });

  it("履歴を読んでいる間に打って送っても、送ったあとの欄を戻さない（#181）", async () => {
    const fake = setup();
    let resolveMessages!: (messages: never[]) => void;
    fake.backend.messages = () => new Promise((r) => (resolveMessages = r));
    fake.panel.show();
    const field = fake.panel.composer.field;
    field.value = "直して";
    field.dispatchEvent(new InputEvent("input"));
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));
    await vi.waitFor(() => expect(fake.state.sent).toEqual(["直して"]));
    expect(field.value).toBe("");
    field.value = "続き";
    field.dispatchEvent(new InputEvent("input"));
    await vi.waitFor(() => expect(resolveMessages).toBeDefined());
    resolveMessages([]);
    await fake.panel.loaded;
    expect(field.value).toBe("続き");
  });

  it("送ったメッセージを 1 件だけ足し、受け取りの知らせで出し直す", async () => {
    const { panel, texts, emitReceived, state } = setup();
    panel.show();
    await panel.loaded;
    panel.composer.field.value = "直して";
    panel.composer.field.dispatchEvent(new InputEvent("input"));
    (panel.composer.element as HTMLFormElement).requestSubmit();
    await vi.waitFor(() => expect(texts()).toEqual(["直して"]));
    const id = state.history[0].messageId;
    emitReceived({ messageId: id, receivedAt: new Date(2026, 10, 29, 9, 6).toISOString() });
    expect(panel.element.querySelector(".chat-receipt")!.textContent).toBe("受け取り済み 09:06");
  });

  it("隠している間に届いたメッセージも、出し直したときに出ている", async () => {
    const { panel, texts, emitAdded } = setup();
    panel.show();
    await panel.loaded;
    panel.hide();
    emitAdded(agentMessage("直しました"));
    panel.show();
    expect(texts()).toEqual(["直しました"]);
  });

  it("セッションも接続もないときだけ帯を出す", async () => {
    const { panel, setPresence } = setup();
    panel.show();
    await panel.loaded;
    expect(panel.banner.hidden).toBe(false);
    expect(panel.banner.getAttribute("role")).toBe("status");
    expect(panel.banner.textContent).toBe(NO_AGENT_MESSAGE);
    setPresence({ sessions: 0, connections: 1 });
    await vi.waitFor(() => expect(panel.banner.hidden).toBe(true));
    setPresence({ sessions: 0, connections: 0 });
    await vi.waitFor(() => expect(panel.banner.hidden).toBe(false));
  });

  it("境目は separator で、ドラッグで 280〜640px の間で幅を変え、放したときだけ知らせる（CHAT-033）", () => {
    const { panel, changes } = setup();
    panel.show();
    changes.length = 0;
    const { separator } = panel;
    expect(separator.getAttribute("role")).toBe("separator");
    expect(separator.getAttribute("aria-orientation")).toBe("vertical");
    expect(separator.getAttribute("aria-valuenow")).toBe("360");
    expect(separator.getAttribute("aria-valuemin")).toBe("280");
    expect(separator.getAttribute("aria-valuemax")).toBe("640");

    separator.dispatchEvent(pointer("pointerdown", 800));
    separator.dispatchEvent(pointer("pointermove", 740));
    expect(panel.element.style.width).toBe("420px");
    expect(changes).toEqual([]);
    separator.dispatchEvent(pointer("pointerup", 740));
    expect(changes).toEqual([{ open: true, width: 420 }]);

    separator.dispatchEvent(pointer("pointerdown", 800));
    separator.dispatchEvent(pointer("pointermove", 400));
    separator.dispatchEvent(pointer("pointerup", 400));
    expect(panel.width).toBe(640);
    separator.dispatchEvent(pointer("pointerdown", 400));
    separator.dispatchEvent(pointer("pointermove", 1000));
    separator.dispatchEvent(pointer("pointerup", 1000));
    expect(panel.width).toBe(280);
    expect(separator.getAttribute("aria-valuenow")).toBe("280");

    panel.hide();
    panel.show();
    expect(panel.element.style.width).toBe("280px");
  });

  it("境目で ← を押すと 10px 広げ、→ で 10px 狭める", () => {
    const { panel, changes } = setup();
    panel.show();
    changes.length = 0;
    panel.separator.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft" }));
    expect(panel.width).toBe(370);
    panel.separator.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight" }));
    panel.separator.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight" }));
    expect(panel.width).toBe(350);
    expect(changes.map((c) => c.width)).toEqual([370, 360, 350]);
  });

  it("ウィンドウが狭いときは狭めて出し、覚えている幅は変えずに広げると戻る", () => {
    const { panel, resize } = setup({ initial: { open: true, width: 600 }, windowWidth: 800 });
    expect(panel.element.style.width).toBe("480px");
    expect(panel.width).toBe(600);
    resize(1400);
    expect(panel.element.style.width).toBe("600px");
  });

  it("送る欄にフォーカスがあるかを知らせる（取り消すを送る欄に効かせる）", () => {
    const { panel, editor } = setup();
    panel.show();
    expect(panel.composerFocused()).toBe(true);
    editor.focus();
    expect(panel.composerFocused()).toBe(false);
  });
});
