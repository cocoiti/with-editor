import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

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
}

/** 接続情報が変わったときに本体が送るイベント（src-tauri/src/commands/app.rs）。 */
export const CONNECTION_INFO_CHANGED = "connection-info-changed";

/** 画面から本体への呼び出し。単体テストでは模したものを渡す。 */
export interface AppBackend {
  connectionInfo(): Promise<ConnectionInfo>;
  /** ポートを変える。変えられなかったときは理由の文で失敗する。 */
  changePort(input: string): Promise<ConnectionInfo>;
  regenerateToken(): Promise<ConnectionInfo>;
  /** 接続情報が変わるたびに呼ばれる。戻り値で受け取るのをやめる。 */
  onConnectionInfo(handler: (info: ConnectionInfo) => void): Promise<() => void>;
  /** ファイルを選ぶ画面を出す（docs/spec/files.md の「開く」）。画面を出したら戻る。 */
  openFile(): Promise<void>;
  /** 保存先を決める画面を出す（docs/spec/files.md の「新しく作る」）。画面を出したら戻る。 */
  newFile(): Promise<void>;
  /** フォルダを選ぶ画面を出す（docs/spec/folders.md の「フォルダを開く」）。画面を出したら戻る。 */
  openFolder(): Promise<void>;
}

/** Tauri の IPC で本体を呼ぶ。 */
export const tauriBackend: AppBackend = {
  connectionInfo: () => invoke<ConnectionInfo>("connection_info"),
  changePort: (input) => invoke<ConnectionInfo>("change_port", { input }),
  regenerateToken: () => invoke<ConnectionInfo>("regenerate_token"),
  onConnectionInfo: (handler) =>
    listen<ConnectionInfo>(CONNECTION_INFO_CHANGED, (event) => handler(event.payload)),
  openFile: () => invoke<void>("open_file_dialog"),
  newFile: () => invoke<void>("new_file_dialog"),
  openFolder: () => invoke<void>("open_folder_dialog"),
};

/** 本体が返した失敗を、画面に出す文にする。 */
export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
