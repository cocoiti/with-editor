import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DARK_SCHEME_QUERY, createAppearanceTheme } from "./theme";

/** prefers-color-scheme の問い合わせを模し、外観を切り替える関数を返す。 */
function mockColorScheme(dark: boolean) {
  const listeners = new Set<(event: MediaQueryListEvent) => void>();
  const media = {
    matches: dark,
    media: DARK_SCHEME_QUERY,
    addEventListener: (_: string, fn: (event: MediaQueryListEvent) => void) => listeners.add(fn),
    removeEventListener: (_: string, fn: (event: MediaQueryListEvent) => void) =>
      listeners.delete(fn),
  };
  // CodeMirror も `print` などを問い合わせるので、外観の問い合わせのときだけ模したものを返す。
  vi.stubGlobal("matchMedia", (query: string) =>
    query === DARK_SCHEME_QUERY
      ? media
      : { matches: false, media: query, addEventListener() {}, removeEventListener() {} },
  );
  return {
    listeners,
    change(next: boolean) {
      media.matches = next;
      for (const fn of listeners) fn({ matches: next } as MediaQueryListEvent);
    },
  };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("createAppearanceTheme", () => {
  it("外観に合わせて、ダークの色の組に切り替える", () => {
    const scheme = mockColorScheme(false);
    const appearance = createAppearanceTheme();
    const view = new EditorView({
      state: EditorState.create({ extensions: appearance.extension }),
    });
    const detach = appearance.attach(view);

    expect(view.state.facet(EditorView.darkTheme)).toBe(false);
    scheme.change(true);
    expect(view.state.facet(EditorView.darkTheme)).toBe(true);
    scheme.change(false);
    expect(view.state.facet(EditorView.darkTheme)).toBe(false);

    detach();
    expect(scheme.listeners.size).toBe(0);
    view.destroy();
  });

  it("起動したときの外観がダークならダークの色の組で始める", () => {
    mockColorScheme(true);
    const appearance = createAppearanceTheme();
    const state = EditorState.create({ extensions: appearance.extension });
    expect(state.facet(EditorView.darkTheme)).toBe(true);
  });
});

/** 今の文書に入っている CSS の規則の文字列。 */
function mountedCss(): string {
  const sheets = [...document.adoptedStyleSheets, ...document.styleSheets];
  return sheets.flatMap((sheet) => [...sheet.cssRules].map((rule) => rule.cssText)).join("\n");
}

describe("エディタの色（docs/spec/editor.md の「色」）", () => {
  it("背景・文字・行番号・区切りの線・フォーカスの輪の色は、画面の色の変数を使う", () => {
    mockColorScheme(false);
    const appearance = createAppearanceTheme();
    const view = new EditorView({
      state: EditorState.create({ extensions: appearance.extension }),
      parent: document.body,
    });
    const text = mountedCss();
    expect(text).toContain("var(--fg)");
    expect(text).toContain("var(--bg)");
    expect(text).toContain("var(--secondary-label)");
    expect(text).toContain("var(--border)");
    expect(text).toContain("var(--focus-ring)");
    // 選択の背景は、システムの色を使えないときはエディタの既定の色になる。
    expect(text).toMatch(/var\(--selection, #d7d4f0\)/);
    expect(text).toMatch(/var\(--selection-unemphasized, #d9d9d9\)/);
    expect(text).not.toMatch(/#1f2328|#0d1117|#ffffff/);
    view.destroy();
  });
});
