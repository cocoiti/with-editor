import { errorMessage } from "./backend";

/** 開始ウィンドウのボタンの文言（docs/spec/app.md の「ウィンドウ」・docs/spec/files.md）。 */
export const OPEN_FILE_LABEL = "ファイルを開く";
export const OPEN_FOLDER_LABEL = "フォルダを開く";
export const NEW_FILE_LABEL = "新規作成";

/** 開始ウィンドウのボタンから本体への呼び出し。単体テストでは模したものを渡す。 */
export interface FileActions {
  /** ファイルを選ぶ画面を出す（メニューの「開く…」と同じ）。 */
  openFile(): Promise<void>;
  /** フォルダを選ぶ画面を出す（メニューの「フォルダを開く…」と同じ。docs/spec/folders.md）。 */
  openFolder(): Promise<void>;
  /** 保存先を決める画面を出す（メニューの「新規作成」と同じ）。 */
  newFile(): Promise<void>;
}

/**
 * 開始ウィンドウの「ファイルを開く」「フォルダを開く」「新規作成」のボタンをこの順に並べた要素を作る。選ぶ画面・
 * ダイアログは本体が出し、選んだあとの処理（文書のウィンドウ・フォルダのウィンドウを開く、開けないことを知らせる）も
 * 本体が続ける。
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
