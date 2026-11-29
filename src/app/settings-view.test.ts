import { describe, expect, it } from "vitest";
import { createSettingsView } from "./settings-view";
import { connectionInfo, fakeBackend } from "./test-support";

function setup() {
  const fake = fakeBackend();
  const view = createSettingsView(fake.backend);
  document.body.replaceChildren(view.element);
  view.update(fake.current());
  fake.backend.onConnectionInfo(view.update);
  const input = view.element.querySelector<HTMLInputElement>("#port-input")!;
  const error = view.element.querySelector<HTMLElement>(".port-error")!;
  const form = view.element.querySelector<HTMLFormElement>("form")!;
  const token = view.element.querySelector<HTMLElement>(".settings-token")!;
  return { fake, view, input, error, form, token };
}

describe("createSettingsView", () => {
  it("「保存」は既定のボタン（強調の色）にする", () => {
    const { view } = setup();
    const save = view.element.querySelector<HTMLButtonElement>('button[type="submit"]')!;
    expect(save.textContent).toBe("保存");
    expect(save.classList.contains("default-button")).toBe(true);
  });

  it("開いたときは今のポートとトークンを出す", () => {
    const { input, error, token, fake } = setup();
    expect(input.value).toBe("39217");
    expect(token.textContent).toBe(fake.current().token);
    expect(error.hidden).toBe(true);
  });

  it("範囲の外の値で保存すると、欄の下に理由を出し、欄は入れた値のままにする", async () => {
    const { input, error, form, fake } = setup();
    input.value = "80";
    form.requestSubmit();

    await expect.poll(() => error.hidden).toBe(false);
    expect(error.textContent).toBe("1024〜65535 の整数を入れてください");
    expect(input.value).toBe("80");
    expect(fake.current().port).toBe(39217);
  });

  it("変更できたら理由の文を消し、欄を新しいポートにする", async () => {
    const { input, error, form, fake } = setup();
    input.value = "80";
    form.requestSubmit();
    await expect.poll(() => error.hidden).toBe(false);

    input.value = " 40001 ";
    form.requestSubmit();
    await expect.poll(() => error.hidden).toBe(true);
    expect(input.value).toBe("40001");
    expect(fake.current().url).toBe("http://127.0.0.1:40001/mcp");
  });

  it("「保存」のボタンでも変更する", async () => {
    const { input, view, fake } = setup();
    input.value = "40001";
    view.element.querySelector<HTMLButtonElement>('button[type="submit"]')!.click();
    await expect.poll(() => fake.current().port).toBe(40001);
  });

  it("ほかのウィンドウからの変更はトークンを出し直し、入力中の欄は書き換えない", () => {
    const { input, token, fake } = setup();
    input.value = "4000";
    fake.emit(connectionInfo(39217, "d".repeat(64)));
    expect(token.textContent).toBe("d".repeat(64));
    expect(input.value).toBe("4000");
  });

  it("「トークンを作り直す」は確かめずに作り直し、新しいトークンを出す", async () => {
    const { view, token } = setup();
    view.element.querySelector<HTMLButtonElement>(".regenerate-token")!.click();
    await expect.poll(() => token.textContent).toBe("b".repeat(64));
  });
});
