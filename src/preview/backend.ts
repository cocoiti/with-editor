import { invoke } from "@tauri-apps/api/core";
import { type ImageProblem, imageProblemFromCode } from "./links";

/** 本体のコマンドの名前（src-tauri/src/commands/preview.rs と opener のプラグイン）。 */
export const PREVIEW_IMAGE = "preview_image";
export const PREVIEW_OPEN_LINK = "preview_open_link";
export const OPEN_URL = "plugin:opener|open_url";

/** ファイルへのパスのリンクを押した結果（本体の `LinkOutcome`）。 */
export type LinkOutcome =
  | { kind: "opened" }
  | { kind: "notFound" }
  | { kind: "notOpenable"; name: string }
  | { kind: "dialog" };

/** 手元の画像を読んだ結果。 */
export type ImageResult = { ok: true; bytes: Uint8Array } | { ok: false; problem: ImageProblem };

/** プレビューのリンクと画像のために本体とやりとりする（1 つの文書のもの）。 */
export interface PreviewBackend {
  /** 手元の画像 `path`（書いたままの行き先）の中身を読む。 */
  readImage(path: string): Promise<ImageResult>;
  /** ファイルへのパスのリンク `path`（書いたままの行き先）を、このウィンドウのタブで開く。 */
  openFile(path: string): Promise<LinkOutcome>;
  /** `http:`・`https:`・`mailto:` の URL を既定のアプリで開く。 */
  openUrl(url: string): Promise<void>;
}

/** 本体から届いたバイト列（生のものは ArrayBuffer、模したものは配列のこともある）。 */
function bytesOf(value: ArrayBuffer | ArrayLike<number>): Uint8Array {
  return value instanceof ArrayBuffer ? new Uint8Array(value) : Uint8Array.from(value);
}

/** 文書 `documentId` のプレビューのために、Tauri の IPC で本体とやりとりする。 */
export function tauriPreviewBackend(documentId: string): PreviewBackend {
  return {
    async readImage(path) {
      try {
        const bytes = await invoke<ArrayBuffer | number[]>(PREVIEW_IMAGE, {
          documentId,
          target: path,
        });
        return { ok: true, bytes: bytesOf(bytes) };
      } catch (error) {
        return { ok: false, problem: imageProblemFromCode(error) };
      }
    },
    openFile: (path) => invoke<LinkOutcome>(PREVIEW_OPEN_LINK, { documentId, target: path }),
    async openUrl(url) {
      await invoke(OPEN_URL, { url });
    },
  };
}
