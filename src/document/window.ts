import * as Y from "yjs";
import { connectEditMenu, listenOnCurrentWindow, type WindowListen } from "../editor/edit-menu";
import { type EditorHandle, mountEditor } from "../editor/editor";
import { notifyFlushed, tauriSyncTransport } from "./backend";
import { createDocumentLayout, type DocumentLayout } from "./layout";
import { createDocumentSync, type DocumentWindowInfo, type SyncTransport } from "./sync";

/** 文書の内容を入れる `Y.Text` の名前（本体の `with_editor_core::document::CONTENT`）。 */
export const CONTENT = "content";

/** 同期できないときの帯（docs/spec/sync.md）。 */
export const SYNC_BANNER_ID = "sync";
export const SYNC_TROUBLE_MESSAGE = "本体と同期できません。つなぎ直しています";

/** 保存できないときの帯（docs/spec/files.md の「自動保存」）。文言は本体が作る（`保存できません: {理由}`）。 */
export const SAVE_BANNER_ID = "save";

/** 閉じる・保存・終了の前に、本体が送り切らせるイベント（src-tauri/src/closing.rs）。 */
export const DOCUMENT_FLUSH = "document-flush";

/** 本体が保存の状態を送るイベント（src-tauri/src/closing.rs）。 */
export const DOCUMENT_SAVE_STATUS = "document-save-status";

/** 本体の保存の状態（`with_editor_core::autosave::SaveStatus`）。題名の未保存の印は本体が付ける。 */
export interface SaveStatus {
  dirty: boolean;
  /** 帯の文言（`保存できません: {理由}`）。書けていれば `null`。 */
  error: string | null;
}

export interface DocumentWindowOptions {
  transport?: SyncTransport;
  /** 本体からのイベント（メニューの「取り消す」「やり直す」・送り切らせる・保存の状態）を受け取る。単体テストでは模したものを渡す。 */
  listen?: WindowListen;
  /** 送り切ったことを本体に知らせる。単体テストでは模したものを渡す。 */
  flushed?: () => Promise<void>;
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
  {
    transport = tauriSyncTransport,
    listen = listenOnCurrentWindow,
    flushed = notifyFlushed,
    setTimer,
  }: DocumentWindowOptions = {},
): Promise<DocumentWindow> {
  const layout = createDocumentLayout();
  root.append(layout.element);

  const doc = new Y.Doc();
  const ytext = doc.getText(CONTENT);
  let markSynced: () => void = () => {};
  const synced = new Promise<void>((resolve) => {
    markSynced = resolve;
  });
  const showSaveError = (error: string | null | undefined) => {
    if (error) layout.showBanner(SAVE_BANNER_ID, error, "error");
    else layout.hideBanner(SAVE_BANNER_ID);
  };
  const sync = createDocumentSync(doc, transport, {
    setTimer,
    onSynced: () => markSynced(),
    // つなぎ直したときも、本体の今の状態に合わせる。
    onConnected: (connected) => showSaveError(connected.saveError),
    onTrouble: (troubled) => {
      if (troubled) layout.showBanner(SYNC_BANNER_ID, SYNC_TROUBLE_MESSAGE, "error");
      else layout.hideBanner(SYNC_BANNER_ID);
    },
  });

  const info = await sync.start();
  const editor = mountEditor(layout.editor, { ytext, fileName: info.name });
  const disconnectMenu = await connectEditMenu(editor, listen);
  const unlisten = await Promise.all([
    listen(DOCUMENT_FLUSH, () => {
      void sync
        .flush()
        .then(flushed)
        .catch((error: unknown) => console.error("送り切ったことを本体に知らせられません", error));
    }),
    listen(DOCUMENT_SAVE_STATUS, (payload) => showSaveError((payload as SaveStatus).error)),
  ]);
  editor.view.focus();

  return {
    doc,
    layout,
    info,
    editor,
    synced,
    destroy() {
      disconnectMenu();
      unlisten.forEach((stop) => stop());
      sync.destroy();
      editor.destroy();
      doc.destroy();
    },
  };
}
