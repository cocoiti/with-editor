import { type AppBackend, type ConnectionInfo, tauriBackend } from "./app/backend";
import { createConnectionInfoView } from "./app/connection-info";
import type { ClipboardWriter } from "./app/copy-button";
import { createSettingsView } from "./app/settings-view";

/** ウィンドウのラベル（src-tauri/src/windows.rs）。文書のウィンドウは `doc-` で始まる。 */
export const WINDOW_LABELS = {
  start: "main",
  settings: "settings",
  connection: "connection",
} as const;

export interface MountOptions {
  /** 今のウィンドウのラベル。これで出す画面を振り分ける。 */
  label: string;
  backend?: AppBackend;
  writeText?: ClipboardWriter;
}

/**
 * 画面の入口。ウィンドウのラベルで出すものを振り分ける（docs/spec/app.md の「ウィンドウ」）。
 * 開始ウィンドウ・MCP の接続情報のウィンドウ・設定のウィンドウは、開いたときに接続情報を取り、
 * 本体から変わったことを受け取るたびに出し直す。出し終えたら root に準備ができた印を付ける。
 */
export async function mountApp(
  root: HTMLElement,
  { label, backend = tauriBackend, writeText }: MountOptions,
): Promise<void> {
  root.replaceChildren();
  root.dataset.window = label;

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
