import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { EditorHandle } from "./editor";

/** メニューの「取り消す」「やり直す」で、本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。 */
export const MENU_UNDO = "menu-undo";
export const MENU_REDO = "menu-redo";

/** このウィンドウに送られたイベントを受け取る。戻り値で受け取るのをやめる。 */
export type WindowListen = (event: string, handler: () => void) => Promise<() => void>;

const listenOnCurrentWindow: WindowListen = (event, handler) =>
  getCurrentWebviewWindow().listen(event, handler);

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
