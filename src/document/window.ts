import * as Y from "yjs";
import { connectEditMenu, type WindowListen } from "../editor/edit-menu";
import { type EditorHandle, mountEditor } from "../editor/editor";
import { tauriSyncTransport } from "./backend";
import { createDocumentLayout, type DocumentLayout } from "./layout";
import { createDocumentSync, type DocumentWindowInfo, type SyncTransport } from "./sync";

/** 文書の内容を入れる `Y.Text` の名前（本体の `with_editor_core::document::CONTENT`）。 */
export const CONTENT = "content";

/** 同期できないときの帯（docs/spec/sync.md）。 */
export const SYNC_BANNER_ID = "sync";
export const SYNC_TROUBLE_MESSAGE = "本体と同期できません。つなぎ直しています";

export interface DocumentWindowOptions {
  transport?: SyncTransport;
  /** メニューの「取り消す」「やり直す」のイベントを受け取る。単体テストでは模したものを渡す。 */
  listen?: WindowListen;
  /** 単体テストで時計を差し替える。 */
  setTimer?: (callback: () => void, ms: number) => unknown;
}

export interface DocumentWindow {
  readonly doc: Y.Doc;
  readonly layout: DocumentLayout;
  readonly info: DocumentWindowInfo;
  readonly editor: EditorHandle;
  /** 本体から正本の内容が初めて届いたら解決する。 */
  readonly synced: Promise<void>;
  destroy(): void;
}

/**
 * 文書のウィンドウを root の中に作る。枠（docs/spec/app.md）を出し、本体の正本と同期を始め
 * （docs/spec/sync.md）、エディタ（docs/spec/editor.md）とメニューの「取り消す」「やり直す」をつなぐ。
 * 画面の `Y.Doc` の client ID は Yjs の既定の乱数にする（本体とは別）。
 */
export async function mountDocumentWindow(
  root: HTMLElement,
  { transport = tauriSyncTransport, listen, setTimer }: DocumentWindowOptions = {},
): Promise<DocumentWindow> {
  const layout = createDocumentLayout();
  root.append(layout.element);

  const doc = new Y.Doc();
  const ytext = doc.getText(CONTENT);
  let markSynced: () => void = () => {};
  const synced = new Promise<void>((resolve) => {
    markSynced = resolve;
  });
  const sync = createDocumentSync(doc, transport, {
    setTimer,
    onSynced: () => markSynced(),
    onTrouble: (troubled) => {
      if (troubled) layout.showBanner(SYNC_BANNER_ID, SYNC_TROUBLE_MESSAGE, "error");
      else layout.hideBanner(SYNC_BANNER_ID);
    },
  });

  const info = await sync.start();
  const editor = mountEditor(layout.editor, { ytext, fileName: info.name });
  const disconnectMenu = await connectEditMenu(editor, listen);
  editor.view.focus();

  return {
    doc,
    layout,
    info,
    editor,
    synced,
    destroy() {
      disconnectMenu();
      sync.destroy();
      editor.destroy();
      doc.destroy();
    },
  };
}
