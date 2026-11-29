import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  DEFAULT_EDITOR_DISPLAY,
  EDITOR_FONT_FAMILIES,
  editorFontFamilyCss,
  editorFontTheme,
  installZoomInShortcut,
  isZoomInShortcut,
  loadEditorDisplay,
  sameDisplay,
} from "./display";

afterEach(() => {
  document.body.replaceChildren();
});

describe("editorFontFamilyCss", () => {
  it("等幅の種類には monospace を、等幅でない種類には sans-serif を後ろに付ける", () => {
    expect(editorFontFamilyCss("ui-monospace")).toBe("ui-monospace, monospace");
    expect(editorFontFamilyCss("Menlo")).toBe("Menlo, monospace");
    expect(editorFontFamilyCss("Monaco")).toBe("Monaco, monospace");
    expect(editorFontFamilyCss("Courier New")).toBe('"Courier New", monospace');
    expect(editorFontFamilyCss("Osaka-Mono")).toBe("Osaka-Mono, monospace");
    expect(editorFontFamilyCss("Hiragino Sans")).toBe('"Hiragino Sans", sans-serif');
    expect(editorFontFamilyCss("system-ui")).toBe("system-ui, sans-serif");
  });
});

describe("EDITOR_FONT_FAMILIES", () => {
  it("ポップアップの文言は SPEC の順と文言", () => {
    expect(EDITOR_FONT_FAMILIES.map(([, text]) => text)).toEqual([
      "SF Mono",
      "Menlo",
      "Monaco",
      "Courier New",
      "Osaka−等幅",
      "ヒラギノ角ゴシック",
      "システムのフォント",
    ]);
  });
});

describe("editorFontTheme", () => {
  it("本文の大きさを px で、行の高さを 1.6 倍で、文字の種類を設定の値で当てる", () => {
    const root = document.createElement("div");
    document.body.append(root);
    const view = new EditorView({
      state: EditorState.create({
        doc: "本文",
        extensions: editorFontTheme({ ...DEFAULT_EDITOR_DISPLAY, editorFontSize: 18 }),
      }),
      parent: root,
    });
    expect(getComputedStyle(view.dom).fontSize).toBe("18px");
    const scroller = getComputedStyle(view.scrollDOM);
    expect(scroller.lineHeight).toBe("28.8px");
    expect(scroller.fontFamily).toBe("ui-monospace, monospace");
    view.destroy();
  });
});

describe("sameDisplay", () => {
  it("3 つの項目がすべて同じときだけ同じ", () => {
    expect(sameDisplay(DEFAULT_EDITOR_DISPLAY, { ...DEFAULT_EDITOR_DISPLAY })).toBe(true);
    expect(
      sameDisplay(DEFAULT_EDITOR_DISPLAY, { ...DEFAULT_EDITOR_DISPLAY, lineWrapping: false }),
    ).toBe(false);
    expect(
      sameDisplay(DEFAULT_EDITOR_DISPLAY, { ...DEFAULT_EDITOR_DISPLAY, editorFontSize: 15 }),
    ).toBe(false);
  });
});

describe("loadEditorDisplay", () => {
  it("本体から読めないときは既定値にする", async () => {
    const backend = {
      get: () => Promise.reject(new Error("模していない")),
      onChange: async () => () => {},
      setFontFamily: async () => DEFAULT_EDITOR_DISPLAY,
      setFontSize: async () => DEFAULT_EDITOR_DISPLAY,
      stepFontSize: async () => DEFAULT_EDITOR_DISPLAY,
    };
    expect(await loadEditorDisplay(backend)).toEqual(DEFAULT_EDITOR_DISPLAY);
  });
});

describe("Cmd++", () => {
  const key = (init: KeyboardEventInit) =>
    new KeyboardEvent("keydown", { ...init, cancelable: true });

  it("Cmd と + の文字のときだけ拡大のキーとみなす", () => {
    expect(isZoomInShortcut(key({ metaKey: true, key: "+" }))).toBe(true);
    expect(isZoomInShortcut(key({ metaKey: true, shiftKey: true, key: "+" }))).toBe(true);
    // Cmd+= はメニューのキーが受ける。
    expect(isZoomInShortcut(key({ metaKey: true, key: "=" }))).toBe(false);
    expect(isZoomInShortcut(key({ key: "+" }))).toBe(false);
    expect(isZoomInShortcut(key({ metaKey: true, altKey: true, key: "+" }))).toBe(false);
    expect(isZoomInShortcut(key({ metaKey: true, ctrlKey: true, key: "+" }))).toBe(false);
  });

  it("どのウィンドウでも Cmd++ で大きさを 1 増やすよう本体に頼み、ほかのキーでは頼まない", () => {
    const stepFontSize = vi.fn(async (_delta: number) => DEFAULT_EDITOR_DISPLAY);
    const stop = installZoomInShortcut({ stepFontSize });

    const zoom = key({ metaKey: true, shiftKey: true, key: "+" });
    window.dispatchEvent(zoom);
    window.dispatchEvent(key({ metaKey: true, key: "a" }));

    expect(stepFontSize).toHaveBeenCalledTimes(1);
    expect(stepFontSize).toHaveBeenCalledWith(1);
    expect(zoom.defaultPrevented).toBe(true);

    stop();
    window.dispatchEvent(key({ metaKey: true, key: "+" }));
    expect(stepFontSize).toHaveBeenCalledTimes(1);
  });
});
