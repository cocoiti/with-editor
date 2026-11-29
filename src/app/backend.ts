import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

/** MCP サーバの状態（本体の `ServerStatus`）。 */
export type ServerStatus =
  { state: "listening"; port: number } | { state: "failed"; port: number; reason: string };

/** 接続情報（本体の `ConnectionInfo`）。ポートは設定の値（待ち受けられていないときも設定の値）。 */
export interface ConnectionInfo {
  port: number;
  token: string;
  url: string;
  command: string;
  /** イベントの流れ（docs/spec/chat.md）を受けるコマンド。 */
  eventsCommand: string;
  status: ServerStatus;
  /** 「待ち受け中（127.0.0.1:{ポート}）」「MCP サーバを起動できません: {理由}」。 */
  statusMessage: string;
  /** 「設定を保存できません: {理由}」。保存できているときは null。 */
  saveError: string | null;
  /** 起動のときに以前のデータのフォルダから引き継げなかったときの「以前のデータを引き継げません: {理由}」。ほかは null。 */
  migrationError: string | null;
}

/** 接続情報が変わったときに本体が送るイベント（src-tauri/src/commands/app.rs）。 */
export const CONNECTION_INFO_CHANGED = "connection-info-changed";

/**
 * ファイルをドラッグしてウィンドウの上に入れている間（`active: true`）と、出した・ドロップした・取り消したとき
 * （`active: false`）に、本体がそのウィンドウに送るイベント（src-tauri/src/opening.rs。docs/spec/files.md の
 * 「ドロップの印」）。文字のドラッグでは送らない。
 */
export const DROP_TARGET = "drop-target";

/** {@link DROP_TARGET} の中身から、ファイルをドラッグしてウィンドウの上に入れているかを読む。 */
export function dropTargetActive(payload: unknown): boolean {
  return (payload as { active?: unknown } | null)?.active === true;
}

/** 画面から本体への呼び出し。単体テストでは模したものを渡す。 */
export interface AppBackend {
  connectionInfo(): Promise<ConnectionInfo>;
  /** ポートを変える。変えられなかったときは理由の文で失敗する。 */
  changePort(input: string): Promise<ConnectionInfo>;
  /**
   * 設定のウィンドウのシートで確かめ、「作り直す」を選んだらトークンを作り直して新しい接続情報を返す。「キャンセル」なら
   * 何もせず `null` を返す（docs/spec/app.md の「トークンの作り直し」）。
   */
  regenerateToken(): Promise<ConnectionInfo | null>;
  /** 接続情報が変わるたびに呼ばれる。戻り値で受け取るのをやめる。 */
  onConnectionInfo(handler: (info: ConnectionInfo) => void): Promise<() => void>;
  /** ファイルを選ぶ画面を出す（docs/spec/files.md の「開く」）。画面を出したら戻る。 */
  openFile(): Promise<void>;
  /** 名称未設定の文書を開く（docs/spec/files.md の「新しく作る」）。保存先の画面は出さない。 */
  newFile(): Promise<void>;
  /** フォルダを選ぶ画面を出す（docs/spec/folders.md の「フォルダを開く」）。画面を出したら戻る。 */
  openFolder(): Promise<void>;
  /**
   * このウィンドウの上にファイルをドラッグして入れた（`true`）・出した（`false`）たびに呼ばれる（{@link DROP_TARGET}）。
   * 戻り値で受け取るのをやめる。
   */
  onDropTarget(handler: (active: boolean) => void): Promise<() => void>;
}

/** Tauri の IPC で本体を呼ぶ。 */
export const tauriBackend: AppBackend = {
  connectionInfo: () => invoke<ConnectionInfo>("connection_info"),
  changePort: (input) => invoke<ConnectionInfo>("change_port", { input }),
  regenerateToken: () => invoke<ConnectionInfo | null>("regenerate_token"),
  onConnectionInfo: (handler) =>
    listen<ConnectionInfo>(CONNECTION_INFO_CHANGED, (event) => handler(event.payload)),
  openFile: () => invoke<void>("open_file_dialog"),
  newFile: () => invoke<void>("new_document"),
  openFolder: () => invoke<void>("open_folder_dialog"),
  onDropTarget: (handler) =>
    getCurrentWebviewWindow().listen(DROP_TARGET, (event) =>
      handler(dropTargetActive(event.payload)),
    ),
};

/** 本体が返した失敗を、画面に出す文にする。 */
export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
