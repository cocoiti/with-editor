import { describe, expect, it, vi } from "vitest";
import { flush } from "../document/test-support";
import type { ImageResult } from "./backend";
import { createImageLoader } from "./images";
import {
  createMarkdownRenderer,
  IMAGE_ALT_CLASS,
  IMAGE_CLASS,
  IMAGE_FRAME_CLASS,
  IMAGE_REASON_CLASS,
  renderPreview,
} from "./render";

const md = createMarkdownRenderer();
const PNG = Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a);

function content(source: string): HTMLElement {
  const result = renderPreview(md, source);
  if (result.kind !== "html") throw new Error(result.message);
  const el = document.createElement("div");
  el.innerHTML = result.html;
  document.body.append(el);
  return el;
}

function setup(read: (path: string) => Promise<ImageResult>) {
  let next = 0;
  const revoked: string[] = [];
  const types: string[] = [];
  const reads = vi.fn(read);
  const loader = createImageLoader({
    read: reads,
    createObjectURL: (blob) => {
      types.push(blob.type);
      next += 1;
      return `blob:test/${next}`;
    },
    revokeObjectURL: (url) => revoked.push(url),
    measure: (url) => Promise.resolve(url ? { width: 100, height: 50 } : null),
  });
  return { loader, reads, revoked, types };
}

const found = (): Promise<ImageResult> => Promise.resolve({ ok: true, bytes: PNG });

describe("createImageLoader", () => {
  it("手元の画像を本体から読み、縦横の大きさと代替の文字とタイトルの付いた画像にする（PREVIEW-025）", async () => {
    const { loader, reads, types } = setup(found);
    const el = content('![図](img/b.png)\n\n![図2](img%20c/b.png "題")\n');
    const around = vi.fn((replace: () => void) => replace());
    loader.paint(el, around);
    expect(el.querySelectorAll(`.${IMAGE_FRAME_CLASS}`)).toHaveLength(2);
    await flush();
    expect(reads.mock.calls.map(([path]) => path)).toEqual(["img/b.png", "img%20c/b.png"]);
    const imgs = Array.from(el.querySelectorAll<HTMLImageElement>(`img.${IMAGE_CLASS}`));
    expect(imgs.map((img) => [img.alt, img.width, img.height])).toEqual([
      ["図", 100, 50],
      ["図2", 100, 50],
    ]);
    expect(imgs.map((img) => img.getAttribute("src"))).toEqual(["blob:test/1", "blob:test/2"]);
    expect(imgs[1].title).toBe("題");
    expect(types).toEqual(["image/png", "image/png"]);
    // 差し替えは上端の要素を保つ関数を通す。
    expect(around).toHaveBeenCalledTimes(2);
    expect(el.querySelector(`.${IMAGE_FRAME_CLASS}`)).toBeNull();
  });

  it("出せない画像は代替の文字と理由の枠にする（PREVIEW-026・PREVIEW-028）", async () => {
    const problems: Record<string, ImageResult> = {
      "none.png": { ok: false, problem: "notFound" },
      "../.ssh/id_rsa": { ok: false, problem: "unsupported" },
      "big.png": { ok: false, problem: "tooLarge" },
    };
    const { loader } = setup((path) => Promise.resolve(problems[path]));
    const el = content("![図](none.png)\n\n![鍵](../.ssh/id_rsa)\n\n![](big.png)\n");
    loader.paint(el);
    await flush();
    const frames = Array.from(el.querySelectorAll(`.${IMAGE_FRAME_CLASS}`));
    expect(
      frames.map((f) => [
        f.querySelector(`.${IMAGE_ALT_CLASS}`)?.textContent ?? null,
        f.querySelector(`.${IMAGE_REASON_CLASS}`)?.textContent,
      ]),
    ).toEqual([
      ["図", "画像が見つかりません: none.png"],
      ["鍵", "この種類の画像は出せません: ../.ssh/id_rsa"],
      [null, "画像が大きすぎます（20 MB まで）: big.png"],
    ]);
  });

  it("画像として壊れているものは読み込めないとし、Blob の URL を捨てる", async () => {
    let next = 0;
    const revoked: string[] = [];
    const loader = createImageLoader({
      read: found,
      createObjectURL: () => `blob:test/${++next}`,
      revokeObjectURL: (url) => revoked.push(url),
      measure: () => Promise.resolve(null),
    });
    const el = content("![壊](a.png)\n");
    loader.paint(el);
    await flush();
    expect(el.querySelector(`.${IMAGE_REASON_CLASS}`)?.textContent).toBe(
      "画像を読み込めません: a.png",
    );
    expect(revoked).toEqual(["blob:test/1"]);
  });

  it("描き直しても同じ行き先の画像は読み直さずにすぐ出し、使わなくなった画像は捨てる", async () => {
    const { loader, reads, revoked } = setup(found);
    loader.paint(content("![a](a.png)\n\n![b](b.png)\n"));
    await flush();
    const again = content("![a](a.png?v=2)\n");
    loader.paint(again);
    expect(again.querySelector("img")?.getAttribute("src")).toBe("blob:test/1");
    expect(reads).toHaveBeenCalledTimes(2);
    expect(revoked).toEqual(["blob:test/2"]);
  });

  it("出し直したら覚えている画像を捨て、次に描くときに読み直す", async () => {
    const { loader, reads, revoked } = setup(found);
    loader.paint(content("![a](a.png)\n"));
    await flush();
    loader.reset();
    expect(revoked).toEqual(["blob:test/1"]);
    const el = content("![a](a.png)\n");
    loader.paint(el);
    await flush();
    expect(reads).toHaveBeenCalledTimes(2);
    expect(el.querySelector("img")?.getAttribute("src")).toBe("blob:test/2");
  });

  it("読んでいる間に使わなくなった画像は、読み終わったら出さずに捨てる", async () => {
    let finish: (result: ImageResult) => void = () => {};
    const { loader, revoked } = setup(() => new Promise((resolve) => (finish = resolve)));
    const first = content("![a](a.png)\n");
    loader.paint(first);
    loader.paint(content("段落\n"));
    finish({ ok: true, bytes: PNG });
    await flush();
    expect(first.querySelector("img")).toBeNull();
    expect(revoked).toEqual(["blob:test/1"]);
  });
});
