import { invoke } from "@tauri-apps/api/core";

/** 本体のコマンドの名前（src-tauri/src/commands/folders.rs）。 */
export const FOLDER_LIST = "folder_list";
export const FOLDER_WATCH = "folder_watch";
export const FOLDER_OPEN_FILE = "folder_open_file";

/** 本体が、見えている開いたフォルダの中が変わったことを送るイベント（src-tauri/src/folders.rs）。中身は `{ paths }`。 */
export const FOLDER_CHANGED = "folder-changed";

/** 本体が、メニューの「サイドバーを隠す」「サイドバーを表示」で出す・隠すことを送るイベント。中身は `{ visible }`。 */
export const FOLDER_SIDEBAR = "folder-sidebar";

/** フォルダの中の 1 つの行（本体の `with_editor_core::folders::Entry`）。並びは本体が決める。 */
export interface FolderEntry {
  /** 名前（シンボリックリンクはリンクの名前）。 */
  name: string;
  /** 種類（シンボリックリンクは指す先の種類）。 */
  kind: "folder" | "file";
}

/** フォルダを読めなかったこと（本体の `FolderListError`）。 */
export interface FolderListError {
  /** フォルダがない。 */
  notFound: boolean;
  /** OS のエラーの文。 */
  message: string;
}

/** 読めなかったときの値が本体の `FolderListError` の形か。 */
export function isFolderListError(error: unknown): error is FolderListError {
  return (
    typeof error === "object" &&
    error !== null &&
    typeof (error as FolderListError).notFound === "boolean"
  );
}

/** サイドバーが本体に頼むこと。単体テストでは模したものを渡す。 */
export interface FolderBackend {
  /** フォルダ `path`（開いたフォルダからたどった絶対パス）の中身。読めなければ {@link FolderListError} で失敗する。 */
  list(path: string): Promise<FolderEntry[]>;
  /** 見えている開いたフォルダ（開いたフォルダそのものは除いてよい）を本体に知らせ、監視してもらう。 */
  watch(paths: string[]): Promise<void>;
  /** ファイル `path` をこのウィンドウのタブで開いてもらう（開けないときのダイアログは本体が出す）。 */
  openFile(path: string): Promise<void>;
}

export const tauriFolderBackend: FolderBackend = {
  list: (path) => invoke<FolderEntry[]>(FOLDER_LIST, { path }),
  async watch(paths) {
    await invoke(FOLDER_WATCH, { paths });
  },
  async openFile(path) {
    await invoke(FOLDER_OPEN_FILE, { path });
  },
};
