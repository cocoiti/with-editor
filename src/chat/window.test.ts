import { describe, expect, it, vi } from "vitest";
import { mountChatWindow, NO_AGENT_MESSAGE } from "./window";
import { agentMessage, fakeChatBackend, humanMessage } from "./test-support";

async function setup(options?: Parameters<typeof fakeChatBackend>[0]) {
  const fake = fakeChatBackend(options);
  const root = document.createElement("div");
  document.body.replaceChildren(root);
  const chat = await mountChatWindow(root, fake.backend);
  const texts = () => [...root.querySelectorAll(".chat-text")].map((t) => t.textContent);
  return { ...fake, root, chat, texts };
}

describe("mountChatWindow", () => {
  it("上から帯・履歴・送る欄を並べ、送る欄にフォーカスを置く", async () => {
    const { root, chat } = await setup();
    expect([...root.children].map((c) => c.className)).toEqual([
      "chat-banner",
      "chat-history-wrap",
      "chat-composer",
    ]);
    expect(document.activeElement).toBe(chat.composer.field);
  });

  it("前面になったら送る欄にフォーカスを置く", async () => {
    const { chat, focus } = await setup();
    chat.composer.field.blur();
    focus();
    expect(document.activeElement).toBe(chat.composer.field);
  });

  it("本体の履歴と打ちかけの文字を出す", async () => {
    const { chat, texts } = await setup({
      history: [
        humanMessage("見て", { messageId: "msg-1" }),
        agentMessage("直しました", { messageId: "msg-2" }),
      ],
      draft: "打ちかけ",
    });
    expect(texts()).toEqual(["見て", "直しました"]);
    expect(chat.composer.field.value).toBe("打ちかけ");
  });

  it("送ったメッセージを 1 件だけ足し、受け取りの知らせで出し直す", async () => {
    const { root, chat, texts, emitReceived, state } = await setup();
    chat.composer.field.value = "直して";
    chat.composer.field.dispatchEvent(new InputEvent("input"));
    (chat.composer.element as HTMLFormElement).requestSubmit();
    await vi.waitFor(() => expect(texts()).toEqual(["直して"]));
    expect(state.draft).toBe("");
    const id = state.history[0].messageId;
    emitReceived({ messageId: id, receivedAt: new Date(2026, 10, 29, 9, 6).toISOString() });
    expect(root.querySelector(".chat-receipt")!.textContent).toBe("受け取り済み 09:06");
  });

  it("打ちかけの文字を取っている間に打って送ったとき、遅れて届いた打ちかけの文字で欄を戻さない（#181）", async () => {
    const fake = fakeChatBackend();
    let resolveDraft!: (text: string) => void;
    fake.backend.draft = () => new Promise((r) => (resolveDraft = r));
    const root = document.createElement("div");
    document.body.replaceChildren(root);
    const mounted = mountChatWindow(root, fake.backend);
    const field = root.querySelector<HTMLTextAreaElement>("textarea")!;
    field.value = "直して";
    field.dispatchEvent(new InputEvent("input"));
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));
    await vi.waitFor(() => expect(fake.state.sent).toEqual(["直して"]));
    expect(field.value).toBe("");
    // 本体が、打った文字の保存を済ませてから打ちかけの文字の要求に答えた。
    await vi.waitFor(() => expect(resolveDraft).toBeDefined());
    resolveDraft("直して");
    await mounted;
    expect(field.value).toBe("");
  });

  it("エージェントのメッセージの知らせを足す", async () => {
    const { texts, emitAdded } = await setup();
    emitAdded(agentMessage("直しました"));
    expect(texts()).toEqual(["直しました"]);
  });

  it("セッションも接続もないときだけ帯を出す", async () => {
    const { chat, setPresence } = await setup();
    expect(chat.banner.hidden).toBe(false);
    expect(chat.banner.getAttribute("role")).toBe("status");
    expect(chat.banner.textContent).toBe(NO_AGENT_MESSAGE);

    setPresence({ sessions: 0, connections: 1 });
    await vi.waitFor(() => expect(chat.banner.hidden).toBe(true));
    setPresence({ sessions: 0, connections: 0 });
    await vi.waitFor(() => expect(chat.banner.hidden).toBe(false));
    setPresence({ sessions: 1, connections: 0 });
    await vi.waitFor(() => expect(chat.banner.hidden).toBe(true));
  });

  it("接続しているときは開いたときから帯を出さない", async () => {
    const { chat } = await setup({ presence: { sessions: 1, connections: 0 } });
    expect(chat.banner.hidden).toBe(true);
  });

  it("メニューの取り消す・やり直すを送る欄に効かせる", async () => {
    const { chat, menuUndo, menuRedo } = await setup();
    const { field } = chat.composer;
    field.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText" }));
    field.value = "かきく";
    field.dispatchEvent(new InputEvent("input", { inputType: "insertText" }));

    menuUndo();
    expect(field.value).toBe("");
    menuRedo();
    expect(field.value).toBe("かきく");
  });
});
