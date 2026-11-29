import type { ImageResult } from "./backend";
import { type ImageProblem, imageKey, imageMimeType, imageProblemMessage } from "./links";
import {
  IMAGE_ALT_CLASS,
  IMAGE_CLASS,
  IMAGE_FRAME_CLASS,
  IMAGE_PATH_ATTRIBUTE,
  IMAGE_REASON_CLASS,
} from "./render";

/** 読んで確かめた手元の画像。 */
type Loaded =
  { ok: true; url: string; width: number; height: number } | { ok: false; problem: ImageProblem };

interface Entry {
  promise: Promise<Loaded>;
  result?: Loaded;
  /** 使わなくなって捨てた。読み終わったら Blob の URL をすぐ捨てる。 */
  discarded?: boolean;
}

export interface ImageLoaderOptions {
  /** 手元の画像の中身を本体から読む。 */
  read(path: string): Promise<ImageResult>;
  /** 画像の中身の Blob の URL を作る・捨てる（単体テストで差し替える）。 */
  createObjectURL?: (blob: Blob) => string;
  revokeObjectURL?: (url: string) => void;
  /** Blob の URL の画像を読み、縦横の大きさを返す。画像として壊れていれば `null`（単体テストで差し替える）。 */
  measure?: (url: string) => Promise<{ width: number; height: number } | null>;
}

export interface ImageLoader {
  /**
   * 描いた中身 `content` の手元の画像の枠を、読んだ画像（出せなければ理由の枠）に替える。同じ行き先の画像は読み直さず、
   * まだ読んでいない画像は読み終わったときに、差し替えを `around` に渡して替えさせる（上端の要素を戻すため）。
   * 今の中身で使わなくなった画像の中身は捨てる。
   */
  paint(content: ParentNode, around?: (replace: () => void) => void): void;
  /** 覚えている画像の中身をすべて捨てる（プレビューを出し直す・タブを閉じる）。次に描くときに読み直す。 */
  reset(): void;
}

/** 画像の要素の読み込みを待ち、縦横の大きさを返す。 */
function measureImage(url: string): Promise<{ width: number; height: number } | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => resolve({ width: img.naturalWidth, height: img.naturalHeight });
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

/**
 * プレビューの手元の画像を本体から読んで出す（docs/spec/preview.md の「画像」）。画面は画像のファイルを直に読まず、
 * 本体が確かめて返した中身を Blob の URL にして出す（docs/adr/2026-11-29-preview-local-images-via-backend.md）。
 */
export function createImageLoader({
  read,
  createObjectURL = (blob) => URL.createObjectURL(blob),
  revokeObjectURL = (url) => URL.revokeObjectURL(url),
  measure = measureImage,
}: ImageLoaderOptions): ImageLoader {
  const cache = new Map<string, Entry>();
  let generation = 0;

  const discard = (entry: Entry) => {
    entry.discarded = true;
    if (entry.result?.ok) revokeObjectURL(entry.result.url);
  };

  const load = async (path: string, entry: Entry): Promise<Loaded> => {
    const result = await read(path).catch((): ImageResult => ({
      ok: false,
      problem: "unreadable",
    }));
    if (!result.ok) return result;
    const blob = new Blob([result.bytes as Uint8Array<ArrayBuffer>], {
      type: imageMimeType(result.bytes),
    });
    const url = createObjectURL(blob);
    const size = await measure(url);
    if (!size) {
      revokeObjectURL(url);
      return { ok: false, problem: "unreadable" };
    }
    if (entry.discarded) revokeObjectURL(url);
    return { ok: true, url, ...size };
  };

  const entryFor = (key: string, path: string): Entry => {
    const cached = cache.get(key);
    if (cached) return cached;
    const entry: Entry = { promise: Promise.resolve({ ok: false, problem: "unreadable" }) };
    entry.promise = load(path, entry).then((result) => {
      entry.result = result;
      return result;
    });
    cache.set(key, entry);
    return entry;
  };

  /** 枠 `frame` を結果に替える。 */
  const fill = (frame: HTMLElement, result: Loaded) => {
    const doc = frame.ownerDocument;
    const alt = frame.dataset.alt ?? "";
    if (result.ok) {
      const img = doc.createElement("img");
      img.className = IMAGE_CLASS;
      img.src = result.url;
      img.alt = alt;
      // 縦横の比を先に決めておき、描き直したときに高さが後から変わらないようにする。
      img.width = result.width;
      img.height = result.height;
      if (frame.dataset.title) img.title = frame.dataset.title;
      frame.replaceWith(img);
      return;
    }
    const reason = doc.createElement("span");
    reason.className = IMAGE_REASON_CLASS;
    reason.textContent = imageProblemMessage(
      result.problem,
      frame.getAttribute(IMAGE_PATH_ATTRIBUTE) ?? "",
    );
    const box = doc.createElement("span");
    box.className = IMAGE_FRAME_CLASS;
    if (alt) {
      const altLine = doc.createElement("span");
      altLine.className = IMAGE_ALT_CLASS;
      altLine.textContent = alt;
      box.append(altLine);
    }
    box.append(reason);
    frame.replaceWith(box);
  };

  return {
    paint(content, around = (replace) => replace()) {
      generation += 1;
      const current = generation;
      const used = new Set<string>();
      for (const frame of content.querySelectorAll<HTMLElement>(`[${IMAGE_PATH_ATTRIBUTE}]`)) {
        const path = frame.getAttribute(IMAGE_PATH_ATTRIBUTE) ?? "";
        const key = imageKey(path);
        used.add(key);
        const entry = entryFor(key, path);
        if (entry.result) {
          fill(frame, entry.result);
          continue;
        }
        void entry.promise.then((result) => {
          if (current !== generation || !frame.isConnected || entry.discarded) return;
          around(() => fill(frame, result));
        });
      }
      for (const [key, entry] of cache) {
        if (used.has(key)) continue;
        discard(entry);
        cache.delete(key);
      }
    },
    reset() {
      generation += 1;
      for (const entry of cache.values()) discard(entry);
      cache.clear();
    },
  };
}
