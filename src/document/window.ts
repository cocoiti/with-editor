import * as Y from "yjs";
import { createAgentEditsUi } from "../agent-edits/agent-edits";
import { type AgentEditsBackend, tauriAgentEditsBackend } from "../agent-edits/backend";
import { connectEditMenu, listenOnCurrentWindow, type WindowListen } from "../editor/edit-menu";
import { type EditorHandle, mountEditor } from "../editor/editor";
import { notifyFlushed, tauriFileActions, tauriSyncTransport } from "./backend";
import { createDocumentLayout, type DocumentLayout } from "./layout";
import { createDocumentSync, type DocumentWindowInfo, type SyncTransport } from "./sync";
import { createToast } from "./toast";

/** 文書の内容を入れる `Y.Text` の名前（本体の `with_editor_core::document::CONTENT`）。 */
export const CONTENT = "content";

/** 同期できないときの帯（docs/spec/sync.md）。 */
export const SYNC_BANNER_ID = "sync";
export const SYNC_TROUBLE_MESSAGE = "本体と同期できません。つなぎ直しています";

/** 保存できないときの帯（docs/spec/files.md の「自動保存」）。文言は本体が作る（`保存できません: {理由}`）。 */
export const SAVE_BANNER_ID = "save";

/** ファイルがなくなったときの帯（docs/spec/files.md の「ファイルがなくなったとき」）。 */
export const MISSING_BANNER_ID = "missing";
export const MISSING_MESSAGE = "ファイルが見つかりません";
export const SAVE_IN_PLACE_LABEL = "元の場所に保存";
export const SAVE_AS_LABEL = "別の場所に保存";

/** アプリの外で UTF-8 でない内容に変わったときの帯（docs/spec/files.md の「外部の変更」）。 */
export const NOT_UTF8_BANNER_ID = "not-utf8";
export const NOT_UTF8_MESSAGE = "アプリの外で UTF-8 でない内容に変わったため、取り込みませんでした";

/** 外部の変更を取り込んだときの知らせ（docs/spec/files.md の「外部の変更」）。 */
export const IMPORTED_MESSAGE = "アプリの外での変更を取り込みました";
export const IMPORTED_NOTICE_MS = 3000;

/** 本体が外部の変更を取り込んだことを知らせるイベント（src-tauri/src/closing.rs）。 */
export const DOCUMENT_IMPORTED = "document-imported";

/** 閉じる・保存・終了の前に、本体が送り切らせるイベント（src-tauri/src/closing.rs）。 */
export const DOCUMENT_FLUSH = "document-flush";

/** 本体が保存の状態を送るイベント（src-tauri/src/closing.rs）。 */
export const DOCUMENT_SAVE_STATUS = "document-save-status";

/** 本体の保存の状態（`with_editor_core::autosave::SaveStatus`）。題名の未保存の印は本体が付ける。 */
export interface SaveStatus {
  dirty: boolean;
  /** 帯の文言（`保存できません: {理由}`）。書けていれば `null`。 */
  error: string | null;
  /** ファイルがなくなっている。 */
  missing?: boolean;
  /** アプリの外で UTF-8 でない内容に変わった。 */
  notUtf8?: boolean;
}

/** 帯の「元の場所に保存」「別の場所に保存」で本体に頼むこと。 */
export interface FileActions {
  saveInPlace(): Promise<void>;
  saveAs(): Promise<void>;
}

export interface DocumentWindowOptions {
  transport?: SyncTransport;
  /** 本体からのイベント（メニューの「取り消す」「やり直す」・送り切らせる・保存の状態）を受け取る。単体テストでは模したものを渡す。 */
  listen?: WindowListen;
  /** 送り切ったことを本体に知らせる。単体テストでは模したものを渡す。 */
  flushed?: () => Promise<void>;
  /** 帯のボタンで本体に頼む。単体テストでは模したものを渡す。 */
  fileActions?: FileActions;
  /** エージェントの編集の見え方のために本体とやりとりする。単体テストでは模したものを渡す。 */
  agentEdits?: AgentEditsBackend;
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
 * 下端の欄・右の欄・エディタに、エージェントの編集の見え方（docs/spec/agent-edits.md）を入れる。
 * 画面の `Y.Doc` の client ID は Yjs の既定の乱数にする（本体とは別）。
 */
export async function mountDocumentWindow(
  root: HTMLElement,
  {
    transport = tauriSyncTransport,
    listen = listenOnCurrentWindow,
    flushed = notifyFlushed,
    fileActions = tauriFileActions,
    agentEdits = tauriAgentEditsBackend,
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
  const toast = createToast(setTimer);
  layout.element.append(toast.element);
  const ask = (action: () => Promise<void>) => () => {
    action().catch((error: unknown) => console.error("保存を本体に頼めません", error));
  };
  const missingBanner = () => {
    const content = document.createDocumentFragment();
    const text = document.createElement("span");
    text.textContent = MISSING_MESSAGE;
    content.append(text);
    for (const [label, action] of [
      [SAVE_IN_PLACE_LABEL, fileActions.saveInPlace],
      [SAVE_AS_LABEL, fileActions.saveAs],
    ] as const) {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = label;
      button.addEventListener("click", ask(action));
      content.append(button);
    }
    return content;
  };
  const showStatus = ({
    error,
    missing,
    notUtf8,
  }: {
    error?: string | null;
    missing?: boolean;
    notUtf8?: boolean;
  }) => {
    if (error) layout.showBanner(SAVE_BANNER_ID, error, "error");
    else layout.hideBanner(SAVE_BANNER_ID);
    // ボタンを押している間に作り直さないよう、出ていないときだけ作る。
    if (!missing) layout.hideBanner(MISSING_BANNER_ID);
    else if (!layout.banners.querySelector(`[data-banner="${MISSING_BANNER_ID}"]`))
      layout.showBanner(MISSING_BANNER_ID, missingBanner(), "warning");
    if (notUtf8) layout.showBanner(NOT_UTF8_BANNER_ID, NOT_UTF8_MESSAGE, "warning");
    else layout.hideBanner(NOT_UTF8_BANNER_ID);
  };
  const sync = createDocumentSync(doc, transport, {
    setTimer,
    onSynced: () => markSynced(),
    // つなぎ直したときも、本体の今の状態に合わせる。
    onConnected: (connected) => showStatus({ ...connected, error: connected.saveError }),
    onTrouble: (troubled) => {
      if (troubled) layout.showBanner(SYNC_BANNER_ID, SYNC_TROUBLE_MESSAGE, "error");
      else layout.hideBanner(SYNC_BANNER_ID);
    },
  });

  const info = await sync.start();
  const agentEditsUi = createAgentEditsUi(layout, doc, { listen, backend: agentEdits });
  const editor = mountEditor(layout.editor, {
    ytext,
    fileName: info.name,
    extensions: [agentEditsUi.extension],
  });
  const disconnectMenu = await connectEditMenu(editor, listen);
  const disconnectAgentEdits = await agentEditsUi.connect(editor.view, {
    ytext,
    undoManager: editor.undoManager,
  });
  const unlisten = await Promise.all([
    listen(DOCUMENT_FLUSH, () => {
      void sync
        .flush()
        .then(flushed)
        .catch((error: unknown) => console.error("送り切ったことを本体に知らせられません", error));
    }),
    listen(DOCUMENT_SAVE_STATUS, (payload) => showStatus(payload as SaveStatus)),
    listen(DOCUMENT_IMPORTED, () => toast.show(IMPORTED_MESSAGE, IMPORTED_NOTICE_MS)),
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
      disconnectAgentEdits();
      unlisten.forEach((stop) => stop());
      sync.destroy();
      editor.destroy();
      doc.destroy();
    },
  };
}
