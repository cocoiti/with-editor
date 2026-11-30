import { errorMessage } from "./backend";
import { t } from "../i18n";

/** 開始ウィンドウのボタンの文言（docs/spec/app.md の「ウィンドウ」・docs/spec/files.md）。 */
export const OPEN_FILE_LABEL = t("app.start.openFile");
export const OPEN_FOLDER_LABEL = t("app.start.openFolder");
export const NEW_FILE_LABEL = t("app.start.newFile");

/** 開始ウィンドウのボタンから本体への呼び出し。単体テストでは模したものを渡す。 */
export interface FileActions {
  /** ファイルを選ぶ画面を出す（メニューの「開く…」と同じ）。 */
  openFile(): Promise<void>;
  /** フォルダを選ぶ画面を出す（メニューの「フォルダを開く…」と同じ。docs/spec/folders.md）。 */
  openFolder(): Promise<void>;
  /** 名称未設定の文書を開く（メニューの「新規作成」と同じ。docs/spec/files.md の「新しく作る」）。 */
  newFile(): Promise<void>;
}

/**
 * 開始ウィンドウの「ファイルを開く」「フォルダを開く」「新規作成」のボタンをこの順に並べた要素を作る。選ぶ画面・
 * ダイアログは本体が出し、選んだあとの処理（文書のウィンドウ・フォルダのウィンドウを開く、開けないことを知らせる）も
 * 本体が続ける。「新規作成」は本体が名称未設定の文書のウィンドウを開く。
 */
export function createStartActions(actions: FileActions): HTMLElement {
  const element = document.createElement("div");
  element.className = "start-actions";
  const button = (label: string, action: string, run: () => Promise<void>) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = label;
    b.dataset.action = action;
    b.addEventListener("click", () => {
      run().catch((e) => console.error(`${label}: ${errorMessage(e)}`));
    });
    return b;
  };
  element.append(
    button(OPEN_FILE_LABEL, "open-file", () => actions.openFile()),
    button(OPEN_FOLDER_LABEL, "open-folder", () => actions.openFolder()),
    button(NEW_FILE_LABEL, "new-file", () => actions.newFile()),
  );
  return element;
}
