import { Compartment, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

/** 本文の文字（仮定。docs/spec/editor.md の「表示」）。 */
export const EDITOR_FONT_FAMILY = "ui-monospace, Menlo, monospace";
export const EDITOR_FONT_SIZE = "14px";
export const EDITOR_LINE_HEIGHT = "1.6";

/** macOS の外観がダークかを調べる問い合わせ。 */
export const DARK_SCHEME_QUERY = "(prefers-color-scheme: dark)";

const baseTheme = EditorView.theme({
  "&": { height: "100%", fontSize: EDITOR_FONT_SIZE },
  ".cm-scroller": { fontFamily: EDITOR_FONT_FAMILY, lineHeight: EDITOR_LINE_HEIGHT },
});

const lightTheme = EditorView.theme(
  {
    "&": { color: "#1f2328", backgroundColor: "#ffffff" },
    ".cm-gutters": {
      color: "#8c959f",
      backgroundColor: "#f6f8fa",
      borderRight: "1px solid #d0d7de",
    },
    ".cm-content": { caretColor: "#1f2328" },
  },
  { dark: false },
);

const darkTheme = EditorView.theme(
  {
    "&": { color: "#e6edf3", backgroundColor: "#0d1117" },
    ".cm-gutters": {
      color: "#6e7681",
      backgroundColor: "#161b22",
      borderRight: "1px solid #30363d",
    },
    ".cm-content": { caretColor: "#e6edf3" },
    ".cm-cursor, .cm-dropCursor": { borderLeftColor: "#e6edf3" },
  },
  { dark: true },
);

/** 外観に合う色の組。 */
export function colorTheme(dark: boolean): Extension {
  return dark ? darkTheme : lightTheme;
}

/**
 * 外観（ライト・ダーク）に合わせて背景と文字の色を切り替えるテーマ。
 * `attach` で外観の変化を追い始め、返した関数で追うのをやめる。
 */
export function createAppearanceTheme(): {
  extension: Extension;
  attach: (view: EditorView) => () => void;
} {
  const compartment = new Compartment();
  const media =
    typeof window.matchMedia === "function" ? window.matchMedia(DARK_SCHEME_QUERY) : null;
  return {
    extension: [baseTheme, compartment.of(colorTheme(media?.matches ?? false))],
    attach(view) {
      if (!media) {
        return () => {};
      }
      const onChange = (event: MediaQueryListEvent) => {
        view.dispatch({ effects: compartment.reconfigure(colorTheme(event.matches)) });
      };
      media.addEventListener("change", onChange);
      return () => media.removeEventListener("change", onChange);
    },
  };
}
