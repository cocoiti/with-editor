import { type AppBackend, type ConnectionInfo, tauriBackend } from "./app/backend";
import { createConnectionInfoView } from "./app/connection-info";
import type { ClipboardWriter } from "./app/copy-button";
import { createSettingsView } from "./app/settings-view";
import type { SyncTransport } from "./document/sync";
import { mountDocumentWindow } from "./document/window";
import type { WindowListen } from "./editor/edit-menu";

/** ウィンドウのラベル（src-tauri/src/windows.rs）。文書のウィンドウは `doc-` で始まる。 */
export const WINDOW_LABELS = {
  start: "main",
  settings: "settings",
  connection: "connection",
} as const;

/** 文書のウィンドウのラベルの頭（src-tauri/src/windows.rs）。 */
export const DOCUMENT_LABEL_PREFIX = "doc-";

export interface MountOptions {
  /** 今のウィンドウのラベル。これで出す画面を振り分ける。 */
  label: string;
  backend?: AppBackend;
  writeText?: ClipboardWriter;
  /** 文書のウィンドウの同期の相手。単体テストでは模したものを渡す。 */
  syncTransport?: SyncTransport;
  /** 文書のウィンドウが、メニューのイベントを受け取る。単体テストでは模したものを渡す。 */
  listen?: WindowListen;
}

/**
 * 画面の入口。ウィンドウのラベルで出すものを振り分ける（docs/spec/app.md の「ウィンドウ」）。
 * 開始ウィンドウ・MCP の接続情報のウィンドウ・設定のウィンドウは、開いたときに接続情報を取り、
 * 本体から変わったことを受け取るたびに出し直す。文書のウィンドウ（ラベルが `doc-` で始まる）は、
 * 枠とエディタを出して本体の正本と同期する。出し終えたら root に準備ができた印を付ける。
 */
export async function mountApp(
  root: HTMLElement,
  { label, backend = tauriBackend, writeText, syncTransport, listen }: MountOptions,
): Promise<void> {
  root.replaceChildren();
  root.dataset.window = label;

  if (label.startsWith(DOCUMENT_LABEL_PREFIX)) {
    // 文書のウィンドウは、正本の内容が届いてから準備ができた印を付ける。
    root.dataset.kind = "document";
    const documentWindow = await mountDocumentWindow(root, { transport: syncTransport, listen });
    await documentWindow.synced;
    root.dataset.ready = "true";
    return;
  }

  let update: ((info: ConnectionInfo) => void) | null = null;
  if (label === WINDOW_LABELS.start || label === WINDOW_LABELS.connection) {
    const view = createConnectionInfoView(writeText);
    root.append(view.element);
    if (label === WINDOW_LABELS.start) {
      // 「ファイルを開く」「新規作成」のボタン（docs/spec/files.md）を置く場所。
      const actions = document.createElement("div");
      actions.className = "start-actions";
      root.append(actions);
    }
    update = view.update;
  } else if (label === WINDOW_LABELS.settings) {
    const view = createSettingsView(backend);
    root.append(view.element);
    update = view.update;
  }

  if (update) {
    const show = update;
    // 取り始めてから届いた変更のほうが新しいので、そのときは取った値で上書きしない。
    let changed = false;
    await backend.onConnectionInfo((info) => {
      changed = true;
      show(info);
    });
    const info = await backend.connectionInfo();
    if (!changed) show(info);
  }
  root.dataset.ready = "true";
}
