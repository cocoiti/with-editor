import { describe, expect, it, vi } from "vitest";
import { InputHistory } from "./input-history";

function setup() {
  const field = document.createElement("textarea");
  document.body.append(field);
  const onRestore = vi.fn();
  const history = new InputHistory(field, onRestore);
  /** WebView が入力を入れるのと同じく、beforeinput のあとに値を変えて input を送る。 */
  const input = (inputType: string, apply: () => void, isComposing = false) => {
    const before = new InputEvent("beforeinput", { inputType, isComposing, cancelable: true });
    field.dispatchEvent(before);
    if (before.defaultPrevented) return;
    apply();
    field.dispatchEvent(new InputEvent("input", { inputType, isComposing }));
  };
  const type = (text: string) => {
    for (const ch of text) {
      input("insertText", () => {
        const at = field.selectionStart;
        field.setRangeText(ch, at, field.selectionEnd, "end");
      });
    }
  };
  return { field, history, onRestore, input, type };
}

describe("InputHistory", () => {
  it("続けて打った文字は 1 つの手順として戻し、やり直せる", () => {
    const { field, history, onRestore, type } = setup();
    type("かきく");
    expect(field.value).toBe("かきく");

    history.undo();
    expect(field.value).toBe("");
    expect(onRestore).toHaveBeenCalledTimes(1);

    history.redo();
    expect(field.value).toBe("かきく");
    expect(field.selectionStart).toBe(3);
  });

  it("改行・カーソルを動かしたあとの入力で手順を区切る", () => {
    const { field, history, input, type } = setup();
    type("ab");
    input("insertLineBreak", () => field.setRangeText("\n", 2, 2, "end"));
    type("cd");
    field.setSelectionRange(0, 0);
    type("x");
    expect(field.value).toBe("xab\ncd");

    history.undo();
    expect(field.value).toBe("ab\ncd");
    history.undo();
    expect(field.value).toBe("ab\n");
    history.undo();
    expect(field.value).toBe("ab");
    history.undo();
    expect(field.value).toBe("");
    history.undo();
    expect(field.value).toBe("");
  });

  it("IME の変換中の入力と確定はまとめる", () => {
    const { field, history, input } = setup();
    input("insertCompositionText", () => (field.value = "な"), true);
    input("insertCompositionText", () => (field.value = "なお"), true);
    field.setSelectionRange(0, 2);
    input("insertFromComposition", () => (field.value = "直"), false);
    expect(field.value).toBe("直");

    history.undo();
    expect(field.value).toBe("");
  });

  it("新しく打つとやり直しの履歴を捨て、reset で空にする", () => {
    const { field, history, type } = setup();
    type("ab");
    history.undo();
    type("c");
    history.redo();
    expect(field.value).toBe("c");

    history.reset();
    expect(history.canUndo).toBe(false);
    history.undo();
    expect(field.value).toBe("c");
  });

  it("WebView の取り消しの入力もこの履歴で戻す", () => {
    const { field, input, type } = setup();
    type("ab");
    input("historyUndo", () => (field.value = "壊れた値"));
    expect(field.value).toBe("");
  });
});
