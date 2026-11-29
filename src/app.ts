import { type AppBackend, type ConnectionInfo, tauriBackend } from "./app/backend";
import { createConnectionInfoView } from "./app/connection-info";
import type { ClipboardWriter } from "./app/copy-button";
import { createSettingsView } from "./app/settings-view";
import { createStartActions } from "./app/start-actions";
import type { ChatBackend } from "./chat/backend";
import { mountChatWindow } from "./chat/window";
import {
  type EditorDisplayBackend,
  loadEditorDisplay,
  tauriEditorDisplayBackend,
} from "./editor/display";
import { type DocumentWindowOptions, mountDocumentWindow } from "./document/window";

/** ウィンドウのラベル（src-tauri/src/windows.rs）。文書のウィンドウは `window-` で始まる。 */
export const WINDOW_LABELS = {
  start: "main",
  settings: "settings",
  connection: "connection",
  chat: "chat",
} as const;

/** 文書のウィンドウのラベルの頭（src-tauri/src/windows.rs・with_editor_core::tabs）。 */
export const DOCUMENT_LABEL_PREFIX = "window-";

export interface MountOptions {
  /** 今のウィンドウのラベル。これで出す画面を振り分ける。 */
  label: string;
  backend?: AppBackend;
  writeText?: ClipboardWriter;
  /** 文書のウィンドウの本体とのやりとり。単体テストでは模したものを渡す。 */
  documentWindow?: DocumentWindowOptions;
  /** チャットのウィンドウの本体とのやりとり。単体テストでは模したものを渡す。 */
  chat?: ChatBackend;
  /** エディタの表示の設定（設定のウィンドウの「フォント」「大きさ」）の本体とのやりとり。単体テストでは模したものを渡す。 */
  editorDisplay?: EditorDisplayBackend;
}

/**
 * 画面の入口。ウィンドウのラベルで出すものを振り分ける（docs/spec/app.md の「ウィンドウ」）。
 * 開始ウィンドウ・MCP の接続情報のウィンドウ・設定のウィンドウは、開いたときに接続情報を取り、
 * 本体から変わったことを受け取るたびに出し直す。文書のウィンドウ（ラベルが `window-` で始まる）は、
 * タブの列・枠とエディタを出して、タブの文書を本体の正本と同期する。チャットのウィンドウは履歴と送る欄を出す
 * （docs/spec/chat.md）。出し終えたら root に準備ができた印を付ける。
 */
export async function mountApp(
  root: HTMLElement,
  {
    label,
    backend = tauriBackend,
    writeText,
    documentWindow,
    chat,
    editorDisplay = tauriEditorDisplayBackend,
  }: MountOptions,
): Promise<void> {
  root.replaceChildren();
  root.dataset.window = label;

  if (label.startsWith(DOCUMENT_LABEL_PREFIX)) {
    // 文書のウィンドウは、選んでいるタブの文書の正本の内容が届いてから準備ができた印を付ける。
    root.dataset.kind = "document";
    const mounted = await mountDocumentWindow(root, { editorDisplay, ...documentWindow });
    await mounted.synced;
    root.dataset.ready = "true";
    return;
  }

  if (label === WINDOW_LABELS.chat) {
    root.dataset.kind = "chat";
    await mountChatWindow(root, chat);
    root.dataset.ready = "true";
    return;
  }

  let update: ((info: ConnectionInfo) => void) | null = null;
  if (label === WINDOW_LABELS.start || label === WINDOW_LABELS.connection) {
    const view = createConnectionInfoView(writeText);
    root.append(view.element);
    if (label === WINDOW_LABELS.start) {
      // 「ファイルを開く」「新規作成」のボタン（docs/spec/files.md）。
      root.append(createStartActions(backend));
      // ファイルをドラッグして入れている間は、ウィンドウの中身の全体の内側に枠を出す（docs/spec/files.md の「ドロップの印」）。
      await backend.onDropTarget((active) => {
        if (active) root.dataset.dropTarget = "true";
        else delete root.dataset.dropTarget;
      });
    }
    update = view.update;
  } else if (label === WINDOW_LABELS.settings) {
    const view = createSettingsView(backend, editorDisplay);
    root.append(view.element);
    update = view.update;
    // メニューの「拡大」などで変わったら、開き直さずに「大きさ」の欄を出し直す（docs/spec/app.md の「設定のウィンドウ」）。
    let displayChanged = false;
    await editorDisplay
      .onChange((display) => {
        displayChanged = true;
        view.updateDisplay(display);
      })
      .catch(() => {});
    const display = await loadEditorDisplay(editorDisplay);
    if (!displayChanged) view.updateDisplay(display);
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
