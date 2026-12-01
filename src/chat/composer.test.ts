import { describe, expect, it, vi } from "vitest";
import { createComposer } from "./composer";
import { humanMessage } from "./test-support";

function setup(send = vi.fn(async (text: string) => humanMessage(text))) {
  const saveDraft = vi.fn();
  const onSent = vi.fn();
  const composer = createComposer({ send, saveDraft, onSent });
  document.body.replaceChildren(composer.element);
  const { field } = composer;
  const button = composer.element.querySelector<HTMLButtonElement>(".chat-send")!;
  const counter = composer.element.querySelector<HTMLElement>(".chat-counter")!;
  const error = composer.element.querySelector<HTMLElement>(".chat-send-error")!;
  const write = (text: string) => {
    field.value = text;
    field.dispatchEvent(new InputEvent("input", { inputType: "insertText" }));
  };
  const key = (init: KeyboardEventInit & { keyCode?: number }) => {
    const event = new KeyboardEvent("keydown", { key: "Enter", cancelable: true, ...init });
    if (init.keyCode != null) Object.defineProperty(event, "keyCode", { value: init.keyCode });
    field.dispatchEvent(event);
    return event;
  };
  return { composer, field, button, counter, error, send, saveDraft, onSent, write, key };
}

describe("createComposer", () => {
  it("読み上げの名前と空のときの文字", () => {
    const { field, button } = setup();
    expect(field.getAttribute("aria-label")).toBe("メッセージ");
    expect(field.placeholder).toBe("エージェントに送るメッセージ");
    expect(button.textContent).toBe("送信");
  });

  it("Enter で送り、欄を空にしてフォーカスを残す", async () => {
    const { field, write, key, send, onSent, saveDraft } = setup();
    field.focus();
    write("直して");
    const event = key({});
    expect(event.defaultPrevented).toBe(true);
    await vi.waitFor(() => expect(onSent).toHaveBeenCalled());
    expect(send).toHaveBeenCalledWith("直して");
    expect(field.value).toBe("");
    expect(document.activeElement).toBe(field);
    expect(saveDraft).toHaveBeenLastCalledWith("");
  });

  it("Shift+Enter は送らずに既定の改行に任せ、Cmd+Enter は送る", async () => {
    const { write, key, send } = setup();
    write("直して");
    expect(key({ shiftKey: true }).defaultPrevented).toBe(false);
    expect(send).not.toHaveBeenCalled();

    write("見て");
    key({ metaKey: true });
    await vi.waitFor(() => expect(send).toHaveBeenCalledWith("見て"));
  });

  it("Cmd+Shift+Enter は送らず、メニューの「エージェントに知らせる」に任せる（CHAT-040）", () => {
    const { field, write, key, send } = setup();
    write("打ちかけ");
    expect(key({ metaKey: true, shiftKey: true }).defaultPrevented).toBe(false);
    expect(send).not.toHaveBeenCalled();
    expect(field.value).toBe("打ちかけ");
  });

  it("空白だけのときは送信を押せず、Enter・Cmd+Enter は改行も入れない", () => {
    const { button, write, key, send } = setup();
    expect(button.disabled).toBe(true);
    write(" \n ");
    expect(button.disabled).toBe(true);
    expect(key({}).defaultPrevented).toBe(true);
    expect(key({ metaKey: true }).defaultPrevented).toBe(true);
    expect(send).not.toHaveBeenCalled();
  });

  it("IME の変換中の Enter は送らない", () => {
    const { write, key, send } = setup();
    write("なおして");
    expect(key({ isComposing: true }).defaultPrevented).toBe(false);
    expect(key({ keyCode: 229 }).defaultPrevented).toBe(false);
    expect(send).not.toHaveBeenCalled();
  });

  it("9000 文字を超えたら数を出し、10000 文字を超えたら赤にして送れない", () => {
    const { button, counter, write, key, send } = setup();
    write("あ".repeat(9000));
    expect(counter.hidden).toBe(true);
    write("あ".repeat(9001));
    expect(counter.hidden).toBe(false);
    expect(counter.textContent).toBe("9001 / 10000");
    expect(counter.classList.contains("over")).toBe(false);
    expect(button.disabled).toBe(false);

    write("あ".repeat(10001));
    expect(counter.textContent).toBe("10001 / 10000");
    expect(counter.classList.contains("over")).toBe(true);
    expect(button.disabled).toBe(true);
    key({});
    expect(send).not.toHaveBeenCalled();
  });

  it("送れなかったときは欄を残して理由を出し、次に打ったら消す", async () => {
    const send = vi.fn(async () => {
      throw "text は空でない文字列で指定してください。";
    });
    const { field, error, write, key, onSent } = setup(send);
    write("直して");
    key({});
    await vi.waitFor(() => expect(error.hidden).toBe(false));
    expect(error.textContent).toBe("送れませんでした: text は空でない文字列で指定してください。");
    expect(field.value).toBe("直して");
    expect(onSent).not.toHaveBeenCalled();

    write("直して。");
    expect(error.hidden).toBe(true);
  });

  it("送りの応答を待つ前に欄を空にし、待っている間に打った文字を応答のあとで消さない", async () => {
    let resolve!: (m: ReturnType<typeof humanMessage>) => void;
    const send = vi.fn(() => new Promise<ReturnType<typeof humanMessage>>((r) => (resolve = r)));
    const { field, write, key, onSent } = setup(send);
    write("直して");
    key({});
    expect(field.value).toBe("");
    write("次も");
    resolve(humanMessage("直して"));
    await vi.waitFor(() => expect(onSent).toHaveBeenCalled());
    expect(field.value).toBe("次も");
  });

  it("送れなかったとき、待っている間に打った文字があればそれを残す", async () => {
    let reject!: (e: unknown) => void;
    const send = vi.fn(() => new Promise<never>((_, r) => (reject = r)));
    const { field, error, write, key } = setup(send);
    write("直して");
    key({});
    write("次も");
    reject("本体が止まっています。");
    await vi.waitFor(() => expect(error.hidden).toBe(false));
    expect(field.value).toBe("次も");
  });

  it("「送信」のボタンでも送る", async () => {
    const { button, write, send } = setup();
    write("見て");
    button.click();
    await vi.waitFor(() => expect(send).toHaveBeenCalledWith("見て"));
  });

  it("打つたびに打ちかけの文字を覚えさせ、取り消し・やり直しでも覚えさせる", () => {
    const { composer, field, saveDraft } = setup();
    field.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText" }));
    field.value = "かきく";
    field.dispatchEvent(new InputEvent("input", { inputType: "insertText" }));
    expect(saveDraft).toHaveBeenLastCalledWith("かきく");

    composer.undo();
    expect(field.value).toBe("");
    expect(saveDraft).toHaveBeenLastCalledWith("");
    composer.redo();
    expect(field.value).toBe("かきく");
    expect(saveDraft).toHaveBeenLastCalledWith("かきく");
  });

  it("setValue は値を入れて送信を押せるようにし、取り消しの履歴は空にする", () => {
    const { composer, field, button } = setup();
    composer.setValue("打ちかけ");
    expect(field.value).toBe("打ちかけ");
    expect(button.disabled).toBe(false);
    composer.undo();
    expect(field.value).toBe("打ちかけ");
  });
});
