import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { EditorView } from "@codemirror/view";
import type { EditorHandle } from "./editor";
import { findNextMatch, findPreviousMatch, openFind, useSelectionForFind } from "./search";

/** メニューの「取り消す」「やり直す」で、本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。フォーカスがチャットの欄の送る欄にあれば送る欄に効かせる。 */
export const MENU_UNDO = "menu-undo";
export const MENU_REDO = "menu-redo";

/**
 * メニューの「編集」の「検索」の項目で、本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。
 * 「検索…」「検索と置換…」「次を検索」「前を検索」「選択部分を検索に使用」の順。
 */
export const MENU_FIND = "menu-find";
export const MENU_FIND_REPLACE = "menu-find-replace";
export const MENU_FIND_NEXT = "menu-find-next";
export const MENU_FIND_PREVIOUS = "menu-find-previous";
export const MENU_USE_SELECTION_FOR_FIND = "menu-use-selection-for-find";

/** このウィンドウに送られたイベントを受け取る。handler にはイベントの中身が届く。戻り値で受け取るのをやめる。 */
export type WindowListen = (
  event: string,
  handler: (payload: unknown) => void,
) => Promise<() => void>;

/** 今のウィンドウに送られたイベントを受け取る。 */
export const listenOnCurrentWindow: WindowListen = (event, handler) =>
  getCurrentWebviewWindow().listen(event, (e) => handler(e.payload));

/**
 * メニューの「取り消す」「やり直す」を、エディタの人間の取り消し・やり直し（docs/spec/editor.md）につなぐ。
 * エージェントの編集と外部の変更は戻さない。戻り値でつなぐのをやめる。
 */
export async function connectEditMenu(
  editor: Pick<EditorHandle, "undo" | "redo">,
  listen: WindowListen = listenOnCurrentWindow,
): Promise<() => void> {
  const unlisten = await Promise.all([
    listen(MENU_UNDO, () => editor.undo()),
    listen(MENU_REDO, () => editor.redo()),
  ]);
  return () => unlisten.forEach((stop) => stop());
}

/**
 * メニューの「検索」の項目を、エディタの検索と置換（docs/spec/editor.md の「検索」）につなぐ。`available` が偽の
 * とき（「プレビューだけ」・表で表示しているとき）は何もしない。戻り値でつなぐのをやめる。
 */
export async function connectFindMenu(
  view: EditorView,
  available: () => boolean,
  listen: WindowListen = listenOnCurrentWindow,
): Promise<() => void> {
  const on = (event: string, run: (view: EditorView) => unknown) =>
    listen(event, () => {
      if (available()) run(view);
    });
  const unlisten = await Promise.all([
    on(MENU_FIND, (v) => openFind(v, false)),
    on(MENU_FIND_REPLACE, (v) => openFind(v, true)),
    on(MENU_FIND_NEXT, findNextMatch),
    on(MENU_FIND_PREVIOUS, findPreviousMatch),
    on(MENU_USE_SELECTION_FOR_FIND, useSelectionForFind),
  ]);
  return () => unlisten.forEach((stop) => stop());
}
