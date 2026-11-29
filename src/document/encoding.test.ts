import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createEncodingStatus,
  displayName,
  ENCODING_TOOLTIP,
  encodingLabel,
  REOPEN_ENCODINGS,
  reopenedMessage,
} from "./encoding";

afterEach(() => {
  document.body.replaceChildren();
});

function mount(encoding = "UTF-8", bom = false) {
  const onChoose = vi.fn((_encoding: string) => {});
  const status = createEncodingStatus({ onChoose });
  status.set(encoding, bom);
  document.body.append(status.element);
  return { status, onChoose };
}

const itemsOf = (menu: HTMLElement | null) =>
  Array.from(
    menu?.querySelectorAll<HTMLElement>('[role="menuitemradio"], [role="separator"]') ?? [],
  );

const press = (target: HTMLElement, key: string) =>
  target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));

describe("displayName", () => {
  it("BOM 付きの UTF-8・UTF-16 にだけ（BOM 付き）を続ける", () => {
    expect(displayName("UTF-8", true)).toBe("UTF-8（BOM 付き）");
    expect(displayName("UTF-16 LE", true)).toBe("UTF-16 LE（BOM 付き）");
    expect(displayName("UTF-16 BE", false)).toBe("UTF-16 BE");
    expect(displayName("Shift_JIS", true)).toBe("Shift_JIS");
    expect(reopenedMessage("UTF-8（BOM 付き）")).toBe("UTF-8（BOM 付き） で開き直しました");
  });
});

describe("createEncodingStatus", () => {
  it("表示の名前を出し、button の役割で読み上げの名前とツールチップを付ける", () => {
    const { status } = mount("UTF-8", true);
    expect(status.element.tagName).toBe("BUTTON");
    expect(status.element.textContent).toBe("UTF-8（BOM 付き）");
    expect(status.element.getAttribute("aria-label")).toBe(
      "文字コード: UTF-8（BOM 付き）。押すと文字コードを指定して開き直せます",
    );
    expect(status.element.title).toBe(ENCODING_TOOLTIP);
    status.set("Shift_JIS", false);
    expect(status.element.textContent).toBe("Shift_JIS");
    expect(status.element.getAttribute("aria-label")).toBe(encodingLabel("Shift_JIS"));
  });

  it("押すと一覧をこの順に出し、今の文字コードにだけ ✓ を付ける", () => {
    const { status } = mount("UTF-8", true);
    status.element.click();
    const menu = status.menu;
    expect(menu?.getAttribute("role")).toBe("menu");
    expect(status.element.getAttribute("aria-expanded")).toBe("true");
    const entries = itemsOf(menu).map((el) =>
      el.getAttribute("role") === "separator" ? "-" : el.textContent,
    );
    expect(entries).toEqual([
      "✓UTF-8",
      "UTF-16 LE",
      "UTF-16 BE",
      "Shift_JIS",
      "EUC-JP",
      "ISO-2022-JP",
      "-",
      "windows-1252",
      "GBK",
      "Big5",
      "EUC-KR",
    ]);
    const checked = itemsOf(menu).filter((el) => el.getAttribute("aria-checked") === "true");
    expect(checked.map((el) => el.dataset.encoding)).toEqual(["UTF-8"]);
    expect(document.activeElement).toBe(checked[0]);
    expect(REOPEN_ENCODINGS).toHaveLength(10);
  });

  it("一覧にない文字コードなら、どの項目にも ✓ を付けない", () => {
    const { status } = mount("windows-1250");
    status.element.click();
    const checked = itemsOf(status.menu).filter((el) => el.getAttribute("aria-checked") === "true");
    expect(checked).toEqual([]);
    expect(status.menu?.textContent).not.toContain("✓");
  });

  it("項目を押すと閉じてその文字コードを渡す", () => {
    const { status, onChoose } = mount();
    status.element.click();
    itemsOf(status.menu)
      .find((el) => el.dataset.encoding === "Shift_JIS")
      ?.click();
    expect(onChoose).toHaveBeenCalledWith("Shift_JIS");
    expect(status.menu).toBeNull();
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(status.element);
  });

  it("矢印で選び直し、Return で選ぶ", () => {
    const { status, onChoose } = mount();
    status.element.click();
    const menu = status.menu!;
    press(menu, "ArrowDown");
    press(menu, "ArrowDown");
    expect((document.activeElement as HTMLElement).dataset.encoding).toBe("UTF-16 BE");
    press(menu, "ArrowUp");
    press(menu, "End");
    expect((document.activeElement as HTMLElement).dataset.encoding).toBe("EUC-KR");
    press(menu, "ArrowDown");
    expect((document.activeElement as HTMLElement).dataset.encoding).toBe("UTF-8");
    press(menu, "Enter");
    expect(onChoose).toHaveBeenCalledWith("UTF-8");
  });

  it("Esc・ほかの場所を押すと、選ばずに閉じる", () => {
    const { status, onChoose } = mount();
    status.element.click();
    press(status.menu!, "Escape");
    expect(status.menu).toBeNull();
    expect(document.activeElement).toBe(status.element);

    status.element.click();
    document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(status.menu).toBeNull();
    expect(onChoose).not.toHaveBeenCalled();
    expect(status.element.getAttribute("aria-expanded")).toBe("false");
  });

  it("押せないときは表示の名前を出したまま、押しても一覧を出さない", () => {
    const { status } = mount("Shift_JIS");
    status.setEnabled(false);
    expect(status.element.getAttribute("aria-disabled")).toBe("true");
    status.element.click();
    expect(status.menu).toBeNull();
    expect(status.element.textContent).toBe("Shift_JIS");
    status.setEnabled(true);
    expect(status.element.getAttribute("aria-disabled")).toBe("false");
    status.element.click();
    expect(status.menu).not.toBeNull();
  });
});
