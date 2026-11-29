import { describe, expect, it, vi } from "vitest";
import {
  createStartActions,
  NEW_FILE_LABEL,
  OPEN_FILE_LABEL,
  OPEN_FOLDER_LABEL,
} from "./start-actions";

function fakeActions() {
  return {
    openFile: vi.fn(async () => {}),
    openFolder: vi.fn(async () => {}),
    newFile: vi.fn(async () => {}),
  };
}

describe("createStartActions", () => {
  it("「ファイルを開く」「フォルダを開く」「新規作成」の順にボタンを並べる", () => {
    const element = createStartActions(fakeActions());

    const labels = [...element.querySelectorAll("button")].map((b) => b.textContent);
    expect(labels).toEqual([OPEN_FILE_LABEL, OPEN_FOLDER_LABEL, NEW_FILE_LABEL]);
    expect(labels).toEqual(["ファイルを開く", "フォルダを開く", "新規作成"]);
  });

  it("「フォルダを開く」はフォルダを選ぶ画面を出させる", () => {
    const actions = fakeActions();
    const element = createStartActions(actions);

    element.querySelector<HTMLButtonElement>('[data-action="open-folder"]')!.click();
    expect(actions.openFolder).toHaveBeenCalledTimes(1);
    expect(actions.openFile).not.toHaveBeenCalled();
  });

  it("「ファイルを開く」はファイルを選ぶ画面を出させ、「新規作成」は名称未設定の文書を開かせる", () => {
    const actions = fakeActions();
    const element = createStartActions(actions);

    element.querySelector<HTMLButtonElement>('[data-action="open-file"]')!.click();
    expect(actions.openFile).toHaveBeenCalledTimes(1);
    expect(actions.newFile).not.toHaveBeenCalled();

    element.querySelector<HTMLButtonElement>('[data-action="new-file"]')!.click();
    expect(actions.newFile).toHaveBeenCalledTimes(1);
    expect(actions.openFile).toHaveBeenCalledTimes(1);
  });

  it("本体の呼び出しが失敗しても、ボタンは押せるまま", async () => {
    const actions = {
      openFile: vi.fn(async () => {
        throw "失敗";
      }),
      openFolder: vi.fn(async () => {}),
      newFile: vi.fn(async () => {}),
    };
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    const element = createStartActions(actions);
    const open = element.querySelector<HTMLButtonElement>('[data-action="open-file"]')!;

    open.click();
    await Promise.resolve();
    await Promise.resolve();
    open.click();

    expect(actions.openFile).toHaveBeenCalledTimes(2);
    expect(error).toHaveBeenCalled();
    error.mockRestore();
  });
});
