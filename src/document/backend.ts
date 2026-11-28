import { Channel, invoke } from "@tauri-apps/api/core";
import type { DocumentWindowInfo, SyncTransport } from "./sync";

/** 本体のコマンドの名前（src-tauri/src/commands/document.rs）。 */
export const DOCUMENT_SYNC_CONNECT = "document_sync_connect";
export const DOCUMENT_SYNC = "document_sync";
export const DOCUMENT_FLUSHED = "document_flushed";
export const DOCUMENT_SAVE_IN_PLACE = "document_save_in_place";
export const DOCUMENT_SAVE_AS = "document_save_as";

/** 閉じる・保存・終了の前に、まだ送っていない変更を送り切ったことを本体に知らせる（src-tauri/src/closing.rs）。 */
export async function notifyFlushed(): Promise<void> {
  await invoke(DOCUMENT_FLUSHED);
}

/** 帯の「元の場所に保存」「別の場所に保存」を本体に頼む（docs/spec/files.md の「ファイルがなくなったとき」）。 */
export const tauriFileActions = {
  async saveInPlace(): Promise<void> {
    await invoke(DOCUMENT_SAVE_IN_PLACE);
  },
  async saveAs(): Promise<void> {
    await invoke(DOCUMENT_SAVE_AS);
  },
};

/** 本体から Channel で届いたもの（生のバイト列は ArrayBuffer、模したものは配列のこともある）をバイト列にする。 */
export function toBytes(message: ArrayBuffer | ArrayLike<number>): Uint8Array {
  return message instanceof ArrayBuffer ? new Uint8Array(message) : Uint8Array.from(message);
}

/**
 * Tauri の IPC で本体の同期の窓口とやりとりする。画面→本体はコマンドの本文にバイト列をそのまま入れ、
 * 本体→画面は Tauri の Channel でバイト列のまま受け取る（docs/adr/2026-11-28-window-sync-over-ipc.md）。
 * どの文書かは、本体がコマンドを呼んだウィンドウのラベルで決める。
 */
export const tauriSyncTransport: SyncTransport = {
  connect(onMessage) {
    const channel = new Channel<ArrayBuffer | number[]>((message) => onMessage(toBytes(message)));
    return invoke<DocumentWindowInfo>(DOCUMENT_SYNC_CONNECT, { channel });
  },
  async send(message) {
    await invoke(DOCUMENT_SYNC, message);
  },
};
