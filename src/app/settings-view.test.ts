import { describe, expect, it } from "vitest";
import { createSettingsView } from "./settings-view";
import { connectionInfo, fakeBackend, fakeEditorDisplayBackend } from "./test-support";

function setup() {
  const fake = fakeBackend();
  const display = fakeEditorDisplayBackend();
  const view = createSettingsView(fake.backend, display.backend);
  document.body.replaceChildren(view.element);
  view.update(fake.current());
  fake.backend.onConnectionInfo(view.update);
  view.updateDisplay(display.current());
  display.backend.onChange(view.updateDisplay);
  const input = view.element.querySelector<HTMLInputElement>("#port-input")!;
  const error = view.element.querySelector<HTMLElement>(".port-error")!;
  const form = view.element.querySelector<HTMLFormElement>("form")!;
  const token = view.element.querySelector<HTMLElement>(".settings-token")!;
  const font = view.element.querySelector<HTMLSelectElement>("#editor-font-family")!;
  const size = view.element.querySelector<HTMLInputElement>("#editor-font-size")!;
  const sizeError = view.element.querySelector<HTMLElement>(".font-size-error")!;
  const up = view.element.querySelector<HTMLButtonElement>(
    'button[aria-label="大きさを大きくする"]',
  )!;
  const down = view.element.querySelector<HTMLButtonElement>(
    'button[aria-label="大きさを小さくする"]',
  )!;
  return { fake, display, view, input, error, form, token, font, size, sizeError, up, down };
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
    expect(error.textContent).toBe("1024〜65535 の整数を入力してください");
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

  it("「トークンを作り直す」で確かめて「作り直す」を選ぶと、新しいトークンを出す", async () => {
    const { view, token } = setup();
    view.element.querySelector<HTMLButtonElement>(".regenerate-token")!.click();
    await expect.poll(() => token.textContent).toBe("b".repeat(64));
  });

  it("「トークンを作り直す」で確かめて「キャンセル」を選ぶと、トークンは変わらない", async () => {
    const { fake, view, token } = setup();
    fake.answerRegenerate(false);
    let answered = false;
    const original = fake.backend.regenerateToken;
    fake.backend.regenerateToken = async () => {
      const info = await original();
      answered = true;
      return info;
    };
    view.element.querySelector<HTMLButtonElement>(".regenerate-token")!.click();
    await expect.poll(() => answered).toBe(true);
    expect(token.textContent).toBe("a".repeat(64));
    expect(view.element.querySelector<HTMLElement>(".token-error")!.hidden).toBe(true);
  });

  it("ポートの欄の下にフォントのポップアップと大きさの欄が並び、今の値を出す", () => {
    const { view, font, size, up, down } = setup();
    const rows = [...view.element.querySelectorAll(".port-form, .settings-row, .token-section")];
    expect(rows.map((row) => row.querySelector("label, h2")?.textContent)).toEqual([
      "ポート",
      "フォント",
      "大きさ",
      "トークン",
    ]);
    expect([...font.options].map((o) => o.textContent)).toEqual([
      "SF Mono",
      "Menlo",
      "Monaco",
      "Courier New",
      "Osaka−等幅",
      "ヒラギノ角ゴシック",
      "システムのフォント",
    ]);
    expect(font.selectedOptions[0].textContent).toBe("SF Mono");
    expect(size.value).toBe("14");
    expect(view.element.querySelector(".font-size-unit")?.textContent).toBe("pt");
    expect(up).not.toBeNull();
    expect(down).not.toBeNull();
    expect(view.element.querySelector('label[for="editor-font-family"]')?.textContent).toBe(
      "フォント",
    );
    expect(view.element.querySelector('label[for="editor-font-size"]')?.textContent).toBe("大きさ");
  });

  it("フォントを選んだら「保存」を押さずに本体に頼む", async () => {
    const { font, display } = setup();
    font.value = "Menlo";
    font.dispatchEvent(new Event("change"));
    await expect.poll(() => display.current().editorFontFamily).toBe("Menlo");
  });

  it("範囲の外の大きさで Enter を押すと理由を出して欄は入れた値のまま、範囲の中ならフォーカスが離れたときに保存して理由を消す", async () => {
    const { size, sizeError, display } = setup();
    size.value = "40";
    size.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));

    await expect.poll(() => sizeError.hidden).toBe(false);
    expect(sizeError.textContent).toBe("9〜36 の整数を入力してください");
    expect(size.value).toBe("40");
    expect(size.getAttribute("aria-invalid")).toBe("true");
    expect(display.current().editorFontSize).toBe(14);

    size.value = "18";
    size.dispatchEvent(new Event("blur"));
    await expect.poll(() => sizeError.hidden).toBe(true);
    expect(display.current().editorFontSize).toBe(18);
    expect(size.value).toBe("18");
  });

  it("増減のボタンは 1 ずつ変え、理由の文を消す", async () => {
    const { size, sizeError, up, down, display } = setup();
    size.value = "x";
    size.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    await expect.poll(() => sizeError.hidden).toBe(false);

    up.click();
    await expect.poll(() => size.value).toBe("15");
    expect(sizeError.hidden).toBe(true);
    down.click();
    down.click();
    await expect.poll(() => size.value).toBe("13");
    expect(display.calls.filter((c) => c.startsWith("step:"))).toEqual([
      "step:1",
      "step:-1",
      "step:-1",
    ]);
  });

  it("メニューの拡大などで変わったら、開き直さずに大きさの欄を出し直す", () => {
    const { size, display } = setup();
    display.emit({ ...display.current(), editorFontSize: 15 });
    expect(size.value).toBe("15");
  });

  it("正しくない値の理由の文が出ていても、メニューなどからの変更で欄を書き直したら消す", async () => {
    const { size, sizeError, display } = setup();
    size.value = "40";
    size.dispatchEvent(new Event("blur"));
    await expect.poll(() => sizeError.hidden).toBe(false);
    expect(size.getAttribute("aria-invalid")).toBe("true");

    display.emit({ ...display.current(), editorFontSize: 15 });
    expect(size.value).toBe("15");
    expect(sizeError.hidden).toBe(true);
    expect(sizeError.textContent).toBe("");
    expect(size.getAttribute("aria-invalid")).toBe("false");
  });
});
