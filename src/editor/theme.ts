import { Compartment, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

/** 本文の文字（docs/spec/editor.md の「表示」）。 */
export const EDITOR_FONT_FAMILY = "ui-monospace, Menlo, monospace";
export const EDITOR_FONT_SIZE = "14px";
export const EDITOR_LINE_HEIGHT = "1.6";

/** macOS の外観がダークかを調べる問い合わせ。 */
export const DARK_SCHEME_QUERY = "(prefers-color-scheme: dark)";

/**
 * 画面の色の変数（src/app/style.css の :root。docs/spec/editor.md の「色」）。エディタの色はこの変数だけを使い、
 * システムの色を使えるかどうかと外観での切り替えは CSS の側で行う。
 */
export const COLOR_VARS = {
  text: "var(--fg)",
  background: "var(--bg)",
  panel: "var(--panel)",
  secondaryLabel: "var(--secondary-label)",
  separator: "var(--border)",
  focusRing: "var(--focus-ring)",
} as const;

/**
 * 選択の背景。システムの色を使えるときだけ変数（`--selection`・`--selection-unemphasized`）が定まり、
 * 使えないときはエディタ（CodeMirror）の既定の選択の色になる。
 */
function selectionBackground(variable: string, fallback: string): string {
  return `var(${variable}, ${fallback})`;
}

// CodeMirror の既定のテーマの選択の規則（`.ͼ1.ͼ2.cm-focused > …`）より詳しい指定にするため、`.cm-editor` を重ねる。
const SELECTION = "&.cm-editor .cm-selectionLayer .cm-selectionBackground";
const FOCUSED_SELECTION =
  "&.cm-editor.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground";

const baseTheme = EditorView.theme({
  "&": {
    height: "100%",
    fontSize: EDITOR_FONT_SIZE,
    color: COLOR_VARS.text,
    backgroundColor: COLOR_VARS.background,
  },
  // フォーカスの輪は強調の色（システム設定のアクセントカラー）にする。
  "&.cm-focused": { outline: `2px solid ${COLOR_VARS.focusRing}`, outlineOffset: "-2px" },
  ".cm-scroller": { fontFamily: EDITOR_FONT_FAMILY, lineHeight: EDITOR_LINE_HEIGHT },
  ".cm-gutters": {
    color: COLOR_VARS.secondaryLabel,
    backgroundColor: COLOR_VARS.panel,
    borderRight: `1px solid ${COLOR_VARS.separator}`,
  },
  ".cm-content": { caretColor: COLOR_VARS.text },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: COLOR_VARS.text },
});

// 既定の選択の色は CodeMirror の既定のテーマ（@codemirror/view の baseTheme）と同じ値。
const lightTheme = EditorView.theme(
  {
    [SELECTION]: { background: selectionBackground("--selection-unemphasized", "#d9d9d9") },
    [FOCUSED_SELECTION]: { background: selectionBackground("--selection", "#d7d4f0") },
  },
  { dark: false },
);

const darkTheme = EditorView.theme(
  {
    [SELECTION]: { background: selectionBackground("--selection-unemphasized", "#222") },
    [FOCUSED_SELECTION]: { background: selectionBackground("--selection", "#233") },
  },
  { dark: true },
);

/** 外観に合う色の組（CodeMirror の明暗の印と、システムの色を使えないときの選択の色）。 */
export function colorTheme(dark: boolean): Extension {
  return dark ? darkTheme : lightTheme;
}

/**
 * 外観（ライト・ダーク）に合わせて CodeMirror の明暗の印を切り替えるテーマ。背景と文字の色は CSS の変数が切り替える。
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
