import { describe, expect, it, vi } from "vitest";
import {
  DIAGRAM_LOAD_FAILED_MESSAGE,
  DIAGRAM_TOO_LARGE_MESSAGE,
  MAX_DIAGRAM_SOURCE_LENGTH,
} from "./language";
import { createMermaidRenderer, type MermaidApi } from "./mermaid";

function fakeMermaid(render: (id: string, text: string) => Promise<{ svg: string }>) {
  const initialize = vi.fn<MermaidApi["initialize"]>();
  const api: MermaidApi = { initialize, render: vi.fn(render) };
  return { api, initialize };
}

describe("createMermaidRenderer", () => {
  it("差し替えられる描き手の形で、言語 mermaid を受け持つ", () => {
    const renderer = createMermaidRenderer(async () => fakeMermaid(async () => ({ svg: "" })).api);
    expect(renderer.languages).toEqual(["mermaid"]);
    expect(typeof renderer.render).toBe("function");
  });

  it("strict の設定とテーマで描き、SVG の文字列を返す（PREVIEW-019・PREVIEW-024）", async () => {
    const { api, initialize } = fakeMermaid(async (id) => ({ svg: `<svg id="${id}"></svg>` }));
    const load = vi.fn(async () => api);
    const renderer = createMermaidRenderer(load);
    const light = await renderer.render("graph TD\n  A-->B\n", "default");
    const dark = await renderer.render("graph TD\n  A-->B\n", "dark");
    expect(light).toEqual({ ok: true, svg: '<svg id="with-editor-mermaid-1"></svg>' });
    expect(dark.ok).toBe(true);
    expect(load).toHaveBeenCalledTimes(1);
    expect(initialize.mock.calls.map(([config]) => config)).toEqual([
      expect.objectContaining({
        startOnLoad: false,
        securityLevel: "strict",
        suppressErrorRendering: true,
        maxTextSize: 50_000,
        theme: "default",
      }),
      expect.objectContaining({ theme: "dark" }),
    ]);
  });

  it("描けないときは理由の文の 1 行目を返す（PREVIEW-020）", async () => {
    const { api } = fakeMermaid(async () => {
      throw new Error(`Parse error on line 2:\n${"x".repeat(10)}`);
    });
    const result = await createMermaidRenderer(async () => api).render(
      "graph TD\n  A-->\n",
      "default",
    );
    expect(result).toEqual({ ok: false, message: "Parse error on line 2:" });
  });

  it("50,000 文字を超えるコードは描かない", async () => {
    const { api } = fakeMermaid(async () => ({ svg: "<svg></svg>" }));
    const renderer = createMermaidRenderer(async () => api);
    const result = await renderer.render("a".repeat(MAX_DIAGRAM_SOURCE_LENGTH + 1), "default");
    expect(result).toEqual({ ok: false, message: DIAGRAM_TOO_LARGE_MESSAGE });
    expect(api.render).not.toHaveBeenCalled();
  });

  it("1 つずつ順に描く", async () => {
    const log: string[] = [];
    let release!: () => void;
    const first = new Promise<void>((resolve) => (release = resolve));
    const { api } = fakeMermaid(async (_id, text) => {
      log.push(`start ${text}`);
      if (text === "a") await first;
      log.push(`end ${text}`);
      return { svg: "<svg></svg>" };
    });
    const renderer = createMermaidRenderer(async () => api);
    const a = renderer.render("a", "default");
    const b = renderer.render("b", "default");
    await new Promise((r) => setTimeout(r, 0));
    expect(log).toEqual(["start a"]);
    release();
    await Promise.all([a, b]);
    expect(log).toEqual(["start a", "end a", "start b", "end b"]);
  });

  it("読み込めないときは、retry が呼ばれるまで読み込み直さない", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { api } = fakeMermaid(async () => ({ svg: "<svg></svg>" }));
    const load = vi.fn<() => Promise<MermaidApi>>().mockRejectedValueOnce(new Error("404"));
    load.mockResolvedValue(api);
    const renderer = createMermaidRenderer(load);
    const failed = { ok: false, message: DIAGRAM_LOAD_FAILED_MESSAGE, transient: true };
    expect(await renderer.render("a", "default")).toEqual(failed);
    expect(await renderer.render("a", "default")).toEqual(failed);
    expect(load).toHaveBeenCalledTimes(1);
    renderer.retry?.();
    expect(await renderer.render("a", "default")).toEqual({ ok: true, svg: "<svg></svg>" });
    expect(load).toHaveBeenCalledTimes(2);
    vi.restoreAllMocks();
  });
});
