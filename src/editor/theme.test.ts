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
