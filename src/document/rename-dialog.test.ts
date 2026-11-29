import { afterEach, describe, expect, it, vi } from "vitest";
import { flush } from "./test-support";
import {
  openRenameDialog,
  RENAME_CANCEL_LABEL,
  RENAME_SUBMIT_LABEL,
  RENAME_TITLE,
  stemLength,
} from "./rename-dialog";

afterEach(() => {
  document.body.replaceChildren();
});

function setup(
  name = "a.md",
  submit = vi.fn(async (_name: string): Promise<string | null> => null),
) {
  const container = document.createElement("div");
  const editor = document.createElement("div");
  container.append(editor);
  document.body.append(container);
  const onClose = vi.fn();
  const dialog = openRenameDialog({ container, name, submit, onClose });
  const buttons = [...dialog.element.querySelectorAll("button")];
  return { container, editor, dialog, submit, onClose, buttons };
}

const key = (target: HTMLElement, key: string, shiftKey = false) =>
  target.dispatchEvent(
    new KeyboardEvent("keydown", { key, shiftKey, bubbles: true, cancelable: true }),
  );

describe("openRenameDialog", () => {
  it("題名・名前の欄・キャンセルと名称変更のボタンを出し、拡張子を除いた部分を選ぶ（FILE-171）", () => {
    const { dialog, editor, buttons } = setup();

    expect(dialog.element.getAttribute("role")).toBe("dialog");
    expect(dialog.element.getAttribute("aria-modal")).toBe("true");
    const titleId = dialog.element.getAttribute("aria-labelledby");
    expect(titleId && document.getElementById(titleId)?.textContent).toBe(RENAME_TITLE);
    expect(dialog.input.getAttribute("aria-label")).toBe("名前");
    expect(dialog.input.value).toBe("a.md");
    expect(document.activeElement).toBe(dialog.input);
    expect([dialog.input.selectionStart, dialog.input.selectionEnd]).toEqual([0, 1]);
    expect(buttons.map((b) => b.textContent)).toEqual([RENAME_CANCEL_LABEL, RENAME_SUBMIT_LABEL]);
    expect(buttons[1].type).toBe("submit");
    expect(editor.hasAttribute("inert")).toBe(true);
  });

  it("拡張子のない名前・先頭が . の名前は全体を選ぶ", () => {
    expect(stemLength("a.md")).toBe(1);
    expect(stemLength("data.tar.gz")).toBe(8);
    expect(stemLength("Makefile")).toBe(8);
    expect(stemLength(".env")).toBe(4);
    const { dialog } = setup(".env");
    expect([dialog.input.selectionStart, dialog.input.selectionEnd]).toEqual([0, 4]);
  });

  it("Esc と「キャンセル」は何も頼まずに閉じ、ほかを操作できるように戻す", () => {
    const first = setup();
    key(first.dialog.input, "Escape");
    expect(first.onClose).toHaveBeenCalledOnce();
    expect(first.dialog.element.isConnected).toBe(false);
    expect(first.editor.hasAttribute("inert")).toBe(false);
    expect(first.submit).not.toHaveBeenCalled();

    const second = setup();
    second.buttons[0].click();
    expect(second.onClose).toHaveBeenCalledOnce();
    expect(second.submit).not.toHaveBeenCalled();
  });

  it("理由の文が返れば閉じずに alert で出す。名前を変えられたら閉じる（FILE-173）", async () => {
    const submit = vi.fn(async (name: string) =>
      name.trim() === "" ? "この名前は使えません" : null,
    );
    const { dialog, onClose, buttons } = setup("a.md", submit);
    dialog.input.value = "  ";

    buttons[1].click();
    await flush();

    expect(submit).toHaveBeenCalledWith("  ");
    const alert = dialog.element.querySelector<HTMLElement>('[role="alert"]');
    expect(alert?.hidden).toBe(false);
    expect(alert?.textContent).toBe("この名前は使えません");
    expect(dialog.input.getAttribute("aria-describedby")).toBe(alert?.id);
    expect(onClose).not.toHaveBeenCalled();

    dialog.input.value = " b.md ";
    buttons[1].click();
    await flush();

    expect(submit).toHaveBeenLastCalledWith(" b.md ");
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("Tab のフォーカスは枠の中だけを回る", () => {
    const { dialog, buttons } = setup();
    key(dialog.input, "Tab");
    expect(document.activeElement).toBe(buttons[0]);
    key(buttons[0], "Tab");
    expect(document.activeElement).toBe(buttons[1]);
    key(buttons[1], "Tab");
    expect(document.activeElement).toBe(dialog.input);
    key(dialog.input, "Tab", true);
    expect(document.activeElement).toBe(buttons[1]);
  });
});
