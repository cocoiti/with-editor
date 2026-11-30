import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { t } from "../i18n";

/**
 * エディタの表示の設定（docs/spec/app.md の「設定」の表、docs/spec/editor.md の「文字の種類と大きさ」「折り返し」）。
 * アプリで 1 つだけあり、本体（with_editor_core::settings::EditorSettings）が持つ。項目の名前は設定ファイルと同じ。
 */
export interface EditorDisplay {
  editorFontFamily: EditorFontFamily;
  /** 9〜36 の整数。CSS の px でそのまま当てる。 */
  editorFontSize: number;
  lineWrapping: boolean;
}

/** `editorFontFamily` の取りうる値と、設定のウィンドウの「フォント」のポップアップの文言（この順に並べる）。 */
export const EDITOR_FONT_FAMILIES = [
  ["ui-monospace", "SF Mono"],
  ["Menlo", "Menlo"],
  ["Monaco", "Monaco"],
  ["Courier New", "Courier New"],
  ["Osaka-Mono", t("editor.font.osakaMono")],
  ["Hiragino Sans", t("editor.font.hiraginoSans")],
  ["system-ui", t("editor.font.system")],
] as const;

export type EditorFontFamily = (typeof EDITOR_FONT_FAMILIES)[number][0];

/** 等幅でない文字の種類。後ろに付ける代わりの種類を `sans-serif` にする。 */
const PROPORTIONAL: ReadonlySet<EditorFontFamily> = new Set(["Hiragino Sans", "system-ui"]);

export const MIN_EDITOR_FONT_SIZE = 9;
export const MAX_EDITOR_FONT_SIZE = 36;

/** 設定の既定値（本体の既定値と同じ）。本体から読めないときもこれで出す。 */
export const DEFAULT_EDITOR_DISPLAY: EditorDisplay = {
  editorFontFamily: "ui-monospace",
  editorFontSize: 14,
  lineWrapping: true,
};

/** 本文の行の高さ（文字の大きさに対する倍率）。 */
export const EDITOR_LINE_HEIGHT = "1.6";

/**
 * 本文の CSS の `font-family`。設定の値の後ろに代わりの種類を付ける（例 `Menlo, monospace`・
 * `"Hiragino Sans", sans-serif`）。空白を含む名前は引用符で囲む。
 */
export function editorFontFamilyCss(family: EditorFontFamily): string {
  const name = family.includes(" ") ? `"${family}"` : family;
  return `${name}, ${PROPORTIONAL.has(family) ? "sans-serif" : "monospace"}`;
}

/**
 * 本文の文字の種類と大きさのテーマ。行の高さ・見出しの倍率（em）・行番号は本文の大きさに従う。Markdown のコードは
 * 等幅のまま（src/editor/markdown.ts）。
 */
export function editorFontTheme(display: EditorDisplay): Extension {
  return EditorView.theme({
    "&": { fontSize: `${display.editorFontSize}px` },
    ".cm-scroller": {
      fontFamily: editorFontFamilyCss(display.editorFontFamily),
      lineHeight: EDITOR_LINE_HEIGHT,
    },
  });
}

/** 行の折り返しの拡張。`false` なら折り返さず、エディタの中を横にスクロールする（行番号は左に留まる）。 */
export function editorWrapping(display: Pick<EditorDisplay, "lineWrapping">): Extension {
  return display.lineWrapping ? EditorView.lineWrapping : [];
}

/** 2 つの設定が同じか。 */
export function sameDisplay(a: EditorDisplay, b: EditorDisplay): boolean {
  return (
    a.editorFontFamily === b.editorFontFamily &&
    a.editorFontSize === b.editorFontSize &&
    a.lineWrapping === b.lineWrapping
  );
}

/** エディタの表示の設定が変わったときに本体がすべてのウィンドウに送るイベント（src-tauri/src/commands/app.rs）。 */
export const EDITOR_SETTINGS_CHANGED = "editor-settings-changed";

/** 画面から本体への、エディタの表示の設定の呼び出し。単体テストでは模したものを渡す。 */
export interface EditorDisplayBackend {
  get(): Promise<EditorDisplay>;
  /** 設定が変わるたびに呼ばれる。戻り値で受け取るのをやめる。 */
  onChange(handler: (display: EditorDisplay) => void): Promise<() => void>;
  setFontFamily(family: EditorFontFamily): Promise<EditorDisplay>;
  /** 「大きさ」の欄の入力にする。9〜36 の整数でなければ理由の文で失敗する。 */
  setFontSize(input: string): Promise<EditorDisplay>;
  /** 大きさを `delta` だけ変える（9〜36 の端で止まる）。 */
  stepFontSize(delta: number): Promise<EditorDisplay>;
}

/** Tauri の IPC で本体を呼ぶ。 */
export const tauriEditorDisplayBackend: EditorDisplayBackend = {
  get: () => invoke<EditorDisplay>("editor_settings"),
  onChange: (handler) =>
    listen<EditorDisplay>(EDITOR_SETTINGS_CHANGED, (event) => handler(event.payload)),
  setFontFamily: (family) => invoke<EditorDisplay>("set_editor_font_family", { family }),
  setFontSize: (input) => invoke<EditorDisplay>("set_editor_font_size", { input }),
  stepFontSize: (delta) => invoke<EditorDisplay>("step_editor_font_size", { delta }),
};

/** 本体から今の設定を読む。読めなければ（本体を模したテストなど）既定値にする。 */
export async function loadEditorDisplay(backend: EditorDisplayBackend): Promise<EditorDisplay> {
  try {
    return await backend.get();
  } catch {
    return DEFAULT_EDITOR_DISPLAY;
  }
}

/**
 * Cmd++（Cmd+Shift+= など、`+` の文字になるキー）か。メニューの「拡大」のキーは Cmd+= だけなので、Cmd++ は画面が
 * 受ける（src-tauri/src/menu.rs）。
 */
export function isZoomInShortcut(
  event: Pick<KeyboardEvent, "metaKey" | "ctrlKey" | "altKey" | "key">,
): boolean {
  return event.metaKey && !event.ctrlKey && !event.altKey && event.key === "+";
}

/**
 * このウィンドウで Cmd++ を受けて、メニューの「拡大」と同じく大きさを 1 増やす（どのウィンドウでも効く。
 * docs/spec/editor.md の「拡大と縮小」）。戻り値で受けるのをやめる。
 */
export function installZoomInShortcut(
  backend: Pick<EditorDisplayBackend, "stepFontSize"> = tauriEditorDisplayBackend,
  target: Window = window,
): () => void {
  const onKeyDown = (event: KeyboardEvent) => {
    if (!isZoomInShortcut(event)) return;
    event.preventDefault();
    event.stopPropagation();
    backend
      .stepFontSize(1)
      .catch((error: unknown) => console.error("文字を大きくできません", error));
  };
  target.addEventListener("keydown", onKeyDown, true);
  return () => target.removeEventListener("keydown", onKeyDown, true);
}
