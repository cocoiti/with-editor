import { afterEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { fakeTimers, flush } from "../document/test-support";
import {
  DIAGRAM_FAILED_MESSAGE,
  DIAGRAM_LABEL,
  DIAGRAM_LOAD_FAILED_MESSAGE,
} from "./diagrams/language";
import type { DiagramRenderer, DiagramResult, DiagramTheme } from "./diagrams/types";
import { DIAGRAM_ERROR, DIAGRAM_READY } from "./diagrams/view";
import type { LinkOutcome, PreviewBackend } from "./backend";
import {
  type ColorSchemeQuery,
  createPreview,
  DEFAULT_EDITOR_PERCENT,
  nextPreviewMode,
  type Preview,
  PREVIEW_LABEL,
  type PreviewOptions,
  SEPARATOR_LABEL,
} from "./preview";
import {
  DIAGRAM_CLASS,
  EMPTY_MESSAGE,
  LINE_END_ATTRIBUTE,
  LINE_START_ATTRIBUTE,
  TOO_LARGE_MESSAGE,
} from "./render";
import { RENDER_DEBOUNCE_MS } from "./schedule";

function setup(content: string, extra: Partial<PreviewOptions> = {}) {
  const doc = new Y.Doc();
  const ytext = doc.getText("content");
  ytext.insert(0, content);
  const host = document.createElement("div");
  const editor = document.createElement("div");
  host.append(editor);
  document.body.append(host);
  const timers = fakeTimers();
  const preview = createPreview({ host, editor, ytext, setTimer: timers.setTimer, ...extra });
  preview.activate();
  return { doc, ytext, host, editor, timers, preview };
}

/** 模したプレビューの本体。開いた URL・ファイルと読んだ画像を覚える。 */
function fakePreviewBackend(outcomes: Record<string, LinkOutcome> = {}) {
  const opened: string[] = [];
  const files: string[] = [];
  const images: string[] = [];
  let failUrl = false;
  const backend: PreviewBackend = {
    readImage: (path) => {
      images.push(path);
      return Promise.resolve({ ok: true, bytes: Uint8Array.of(0x89, 0x50, 0x4e, 0x47) });
    },
    openFile: (path) => {
      files.push(path);
      return Promise.resolve(outcomes[path] ?? { kind: "opened" });
    },
    openUrl: (url) => {
      opened.push(url);
      return failUrl ? Promise.reject(new Error("既定のアプリがありません")) : Promise.resolve();
    },
  };
  return {
    backend,
    opened,
    files,
    images,
    failOpenUrl() {
      failUrl = true;
    },
  };
}

/** リンクを押し、既定の動きを止めたか。 */
function click(a: Element): boolean {
  const event = new MouseEvent("click", { bubbles: true, cancelable: true });
  a.dispatchEvent(event);
  return event.defaultPrevented;
}

const imageOptions = {
  createObjectURL: (() => {
    let next = 0;
    return () => `blob:test/${++next}`;
  })(),
  revokeObjectURL: () => {},
  measure: () => Promise.resolve({ width: 100, height: 50 }),
};

const message = (preview: ReturnType<typeof setup>["preview"]) =>
  preview.pane.querySelector<HTMLElement>(".preview-message")!;

afterEach(() => {
  document.body.replaceChildren();
});

describe("nextPreviewMode", () => {
  it("チェックの付いた項目なら「エディタだけ」、ほかはその項目の状態", () => {
    expect(nextPreviewMode("editor", "split")).toBe("split");
    expect(nextPreviewMode("split", "split")).toBe("editor");
    expect(nextPreviewMode("split", "only")).toBe("only");
    expect(nextPreviewMode("only", "only")).toBe("editor");
    expect(nextPreviewMode("only", "split")).toBe("split");
  });
});

describe("createPreview", () => {
  it("エディタの右に境目と欄を並べ、読み上げの役割と名前を付ける", () => {
    const { host, editor, preview } = setup("# a\n");
    expect(Array.from(host.children)).toEqual([editor, preview.separator, preview.pane]);
    expect(preview.pane.getAttribute("role")).toBe("region");
    expect(preview.pane.getAttribute("aria-label")).toBe(PREVIEW_LABEL);
    expect(preview.pane.tabIndex).toBe(0);
    const sep = preview.separator;
    expect(sep.getAttribute("role")).toBe("separator");
    expect(sep.getAttribute("aria-orientation")).toBe("vertical");
    expect(sep.getAttribute("aria-label")).toBe(SEPARATOR_LABEL);
    expect([sep.getAttribute("aria-valuemin"), sep.getAttribute("aria-valuemax")]).toEqual([
      "20",
      "80",
    ]);
    expect(sep.getAttribute("aria-valuenow")).toBe("50");
    expect(preview.mode).toBe("editor");
    expect(preview.pane.hidden).toBe(true);
    expect(sep.hidden).toBe(true);
  });

  it("「プレビューだけ」ではエディタを隠し、境目を出さない", () => {
    const { editor, preview } = setup("# a\n");
    preview.setMode("only");
    expect(editor.style.display).toBe("none");
    expect(preview.separator.hidden).toBe(true);
    expect(preview.pane.hidden).toBe(false);
    preview.setMode("split");
    expect(editor.style.display).toBe("");
    expect(preview.separator.hidden).toBe(false);
  });

  it("境目は ← → で 5% ずつ動き、20%〜80% で止まり、ダブルクリックで 1:1 に戻る（PREVIEW-011）", () => {
    const { host, preview } = setup("# a\n");
    preview.setMode("split");
    const key = (key: string) =>
      preview.separator.dispatchEvent(new KeyboardEvent("keydown", { key, cancelable: true }));
    key("ArrowRight");
    key("ArrowRight");
    expect(preview.percent).toBe(60);
    expect(preview.separator.getAttribute("aria-valuenow")).toBe("60");
    expect(host.style.getPropertyValue("--editor-ratio")).toBe("0.6");
    for (let i = 0; i < 10; i++) key("ArrowRight");
    expect(preview.percent).toBe(80);
    for (let i = 0; i < 20; i++) key("ArrowLeft");
    expect(preview.percent).toBe(20);

    preview.separator.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(preview.percent).toBe(DEFAULT_EDITOR_PERCENT);
  });

  it("境目をドラッグすると、範囲の外では端で止まる（PREVIEW-011）", () => {
    const { host, preview } = setup("# a\n");
    preview.setMode("split");
    host.getBoundingClientRect = () => ({ left: 100, width: 1000 }) as DOMRect;
    const pointer = (type: string, clientX: number) => {
      const event = new MouseEvent(type, { clientX, button: 0, bubbles: true, cancelable: true });
      Object.defineProperty(event, "pointerId", { value: 1 });
      preview.separator.dispatchEvent(event);
    };
    pointer("pointerdown", 600);
    pointer("pointermove", 400);
    expect(preview.percent).toBe(30);
    pointer("pointermove", 0);
    expect(preview.percent).toBe(20);
    pointer("pointerup", 0);
    pointer("pointermove", 900);
    expect(preview.percent).toBe(20);
  });

  it("空・空白と改行だけ・大きすぎる文書では文言を出し、減ると描く（PREVIEW-012・PREVIEW-015）", async () => {
    const { ytext, timers, preview } = setup(" \n\n\t\n");
    preview.setMode("split");
    expect(message(preview).hidden).toBe(false);
    expect(message(preview).textContent).toBe(EMPTY_MESSAGE);

    ytext.delete(0, ytext.length);
    ytext.insert(0, "a".repeat(1_000_001));
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(message(preview).textContent).toBe(TOO_LARGE_MESSAGE);

    ytext.delete(0, 2);
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(message(preview).hidden).toBe(true);
    expect(preview.pane.querySelector("p")?.textContent).toHaveLength(999_999);
  });

  it("1,000,001 文字の文書の末尾で 1 文字ずつ 2 回消すと、0.5 秒以内に描く（PREVIEW-015）", async () => {
    const { ytext, timers, preview } = setup("aaaaaaaaa\n".repeat(100_000) + "b");
    preview.setMode("split");
    expect(message(preview).textContent).toBe(TOO_LARGE_MESSAGE);

    ytext.delete(ytext.length - 1, 1);
    ytext.delete(ytext.length - 1, 1);
    expect(ytext.length).toBe(999_999);
    expect(message(preview).textContent).toBe(TOO_LARGE_MESSAGE);
    await timers.advance(500);
    expect(message(preview).hidden).toBe(true);
    expect(preview.pane.querySelector("p")?.textContent).toContain("aaaaaaaaa");
    expect(timers.pending()).toBe(0);
  });

  it("「エディタだけ」の間は描かず、出したときに今の内容で描く", async () => {
    const { ytext, timers, preview } = setup("# a\n");
    ytext.insert(ytext.length, "\n## b\n");
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(timers.pending()).toBe(0);
    expect(preview.pane.querySelector("h2")).toBeNull();
    preview.setMode("split");
    expect(preview.pane.querySelector("h2")?.textContent).toBe("b");
  });

  it("リンクを押しても移らず、見出しへのリンクは見出しを欄の上端までスクロールする（PREVIEW-008）", () => {
    const { preview } = setup("[目的へ](#目的) [外へ](https://example.com)\n\n本文\n\n## 目的\n");
    preview.setMode("split");
    let scrollTop = 0;
    Object.defineProperty(preview.pane, "scrollTop", {
      get: () => scrollTop,
      set: (value: number) => (scrollTop = value),
    });
    preview.pane.getBoundingClientRect = () => ({ top: 50 }) as DOMRect;
    const heading = preview.pane.querySelector("h2")!;
    expect(heading.id).toBe("目的");
    heading.getBoundingClientRect = () => ({ top: 50 + 2000 - scrollTop }) as DOMRect;
    const [inner, outer] = Array.from(preview.pane.querySelectorAll("a"));
    const click = (a: Element) => {
      const event = new MouseEvent("click", { bubbles: true, cancelable: true });
      a.dispatchEvent(event);
      return event.defaultPrevented;
    };

    expect(click(inner)).toBe(true);
    expect(scrollTop).toBe(2000);
    expect(click(outer)).toBe(true);
    expect(scrollTop).toBe(2000);
    expect(outer.getAttribute("title")).toBe("https://example.com");
  });

  it("https のリンクは確かめずに既定のアプリで 1 回だけ開き、ページを移らない（PREVIEW-029）", async () => {
    const fake = fakePreviewBackend();
    const { preview } = setup("[外へ](https://example.com) [手紙](mailto:a@example.com)\n", {
      backend: fake.backend,
    });
    preview.setMode("split");
    const [web, mail] = Array.from(preview.pane.querySelectorAll("a"));
    expect(click(web)).toBe(true);
    expect(click(mail)).toBe(true);
    await flush();
    expect(fake.opened).toEqual(["https://example.com", "mailto:a@example.com"]);
    expect(fake.files).toEqual([]);
  });

  it("既定のアプリで開けなければ リンクを開けません を知らせる", async () => {
    const fake = fakePreviewBackend();
    fake.failOpenUrl();
    const notify = vi.fn();
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    const { preview } = setup("[外へ](https://example.com)\n", { backend: fake.backend, notify });
    preview.setMode("split");
    click(preview.pane.querySelector("a")!);
    await flush();
    expect(notify).toHaveBeenCalledWith("リンクを開けません: https://example.com", 3000);
    error.mockRestore();
  });

  it("ファイルへのパスのリンクは書いたままの行き先を本体に渡してタブで開いてもらう（PREVIEW-030）", async () => {
    const fake = fakePreviewBackend();
    const notify = vi.fn();
    const { preview } = setup("[次](b.md#目的)\n", { backend: fake.backend, notify });
    preview.setMode("split");
    const link = preview.pane.querySelector("a")!;
    expect(click(link)).toBe(true);
    expect(click(link)).toBe(true);
    await flush();
    expect(fake.files).toEqual(["b.md#目的", "b.md#目的"]);
    expect(fake.opened).toEqual([]);
    expect(notify).not.toHaveBeenCalled();
  });

  it("ないファイルとバイナリのファイルへのリンクは 3 秒の知らせを出すだけにする（PREVIEW-031）", async () => {
    const fake = fakePreviewBackend({
      "none.md": { kind: "notFound" },
      "b.png": { kind: "notOpenable", name: "b.png" },
    });
    const notify = vi.fn();
    const { preview } = setup("[無い](none.md)\n\n[絵](b.png)\n", {
      backend: fake.backend,
      notify,
    });
    preview.setMode("split");
    const [none, picture] = Array.from(preview.pane.querySelectorAll("a"));
    click(none);
    await flush();
    click(picture);
    await flush();
    expect(notify.mock.calls).toEqual([
      ["リンク先のファイルが見つかりません: none.md", 3000],
      ["このアプリで開けない種類のファイルです: b.png", 3000],
    ]);
    expect(fake.opened).toEqual([]);
  });

  it("ftp: のリンクは開けない種類と知らせ、javascript: のリンクはリンクにしない（PREVIEW-032）", async () => {
    const fake = fakePreviewBackend();
    const notify = vi.fn();
    const { preview } = setup("[x](ftp://example.com)\n\n[y](javascript:alert(1))\n", {
      backend: fake.backend,
      notify,
    });
    preview.setMode("split");
    const links = Array.from(preview.pane.querySelectorAll("a"));
    expect(links).toHaveLength(1);
    expect(click(links[0])).toBe(true);
    await flush();
    expect(notify).toHaveBeenCalledWith("この種類のリンクは開けません: ftp:", 3000);
    expect(fake.opened).toEqual([]);
    expect(fake.files).toEqual([]);
    expect(preview.pane.textContent).toContain("[y](javascript:alert(1))");
  });

  it("手元の画像は描き直しでは読み直さず、プレビューを出し直したときに読み直す（PREVIEW-025）", async () => {
    const fake = fakePreviewBackend();
    const { ytext, timers, preview } = setup("![図](img/b.png)\n", {
      backend: fake.backend,
      imageOptions,
    });
    preview.setMode("split");
    await flush();
    expect(preview.pane.querySelector("img")?.alt).toBe("図");
    ytext.insert(ytext.length, "\n段落\n");
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(preview.pane.querySelector("img")?.alt).toBe("図");
    expect(fake.images).toEqual(["img/b.png"]);
    preview.setMode("editor");
    preview.setMode("split");
    await flush();
    expect(fake.images).toEqual(["img/b.png", "img/b.png"]);
    preview.deactivate();
    preview.activate();
    await flush();
    expect(fake.images).toHaveLength(3);
  });

  it("文書のパスが変わったら画像を読み直す（名称未設定の文書の最初の保存。PREVIEW-037）", async () => {
    const fake = fakePreviewBackend();
    const { preview } = setup("![図](b.png)\n", { backend: fake.backend, imageOptions });
    preview.setMode("split");
    await flush();
    expect(fake.images).toEqual(["b.png"]);

    preview.reloadImages();
    await flush();
    expect(fake.images).toEqual(["b.png", "b.png"]);
    expect(preview.pane.querySelector("img")?.alt).toBe("図");
  });

  it("描き直す前に上端にあった要素を、前に入った変更に合わせて上端に戻す（PREVIEW-013）", async () => {
    const source = Array.from(
      { length: 200 },
      (_, i) => `## 見出し${i + 1}\n\n本文${i + 1}\n`,
    ).join("\n");
    const { ytext, timers, preview } = setup(source);
    preview.setMode("only");
    // 要素の上端は、元の行の 20px ごとに並んでいることにする。
    let scrollTop = 0;
    Object.defineProperty(preview.pane, "scrollTop", {
      get: () => scrollTop,
      set: (value: number) => (scrollTop = value),
    });
    const rect = vi
      .spyOn(HTMLElement.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: HTMLElement) {
        if (this === preview.pane) return { top: 0, bottom: 600 } as DOMRect;
        const top = Number(this.getAttribute(LINE_START_ATTRIBUTE) ?? 0) * 20 - scrollTop;
        return { top, bottom: top + 20 } as DOMRect;
      });
    const heading = () =>
      Array.from(preview.pane.querySelectorAll("h2")).find((h) => h.textContent === "見出し100")!;
    scrollTop = heading().getBoundingClientRect().top;
    expect(heading().getBoundingClientRect().top).toBe(0);

    const lines = Array.from({ length: 30 }, (_, i) => `段落${i}`).join("\n");
    ytext.insert(0, `${lines}\n\n`);
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(heading().getBoundingClientRect().top).toBe(0);
    expect(scrollTop).toBeGreaterThan(0);
    rect.mockRestore();
  });
});

describe("図", () => {
  /** 描くたびに呼ばれた引数を覚え、`resolveAll` で描き終える描き手。 */
  function fakeRenderer() {
    const calls: { source: string; theme: DiagramTheme; resolve: (r: DiagramResult) => void }[] =
      [];
    const renderer: DiagramRenderer = {
      languages: ["mermaid"],
      render: (source, theme) => new Promise((resolve) => calls.push({ source, theme, resolve })),
      retry: vi.fn(),
    };
    const resolveAll = async () => {
      for (const call of calls.splice(0)) {
        call.resolve(
          call.source.includes("-->\n") && !/-->\w/.test(call.source)
            ? { ok: false, message: "Parse error on line 2:" }
            : {
                ok: true,
                svg: `<svg data-theme="${call.theme}"><text>${call.source}</text></svg>`,
              },
        );
      }
      await flush();
    };
    return { renderer, calls, resolveAll };
  }

  function fakeScheme(dark = false) {
    const listeners = new Set<() => void>();
    const scheme = {
      matches: dark,
      addEventListener: (_: string, cb: () => void) => listeners.add(cb),
      removeEventListener: (_: string, cb: () => void) => listeners.delete(cb),
    } as unknown as ColorSchemeQuery;
    const set = (next: boolean) => {
      (scheme as { matches: boolean }).matches = next;
      for (const cb of listeners) cb();
    };
    return { scheme, set, listeners };
  }

  function setupDiagrams(content: string, dark = false) {
    const doc = new Y.Doc();
    const ytext = doc.getText("content");
    ytext.insert(0, content);
    const host = document.createElement("div");
    const editor = document.createElement("div");
    host.append(editor);
    document.body.append(host);
    const timers = fakeTimers();
    const fake = fakeRenderer();
    const scheme = fakeScheme(dark);
    const preview = createPreview({
      host,
      editor,
      ytext,
      setTimer: timers.setTimer,
      diagramRenderers: [fake.renderer],
      colorScheme: scheme.scheme,
    });
    preview.activate();
    preview.setMode("split");
    return { ytext, timers, preview, ...fake, scheme };
  }

  const diagram = (preview: Preview, i = 0) =>
    preview.pane.querySelectorAll<HTMLElement>(`.${DIAGRAM_CLASS}`)[i];

  it("印刷のために写した中身の図は、ダークの外観でもライトのテーマで描き直し、欄の図は変えない（EDIT-022）", async () => {
    const { preview, calls, resolveAll } = setupDiagrams(
      "```mermaid\ngraph TD\n  A-->B\n```\n\n```mermaid\ngraph TD\n  C-->D\n```\n",
      true,
    );
    await resolveAll();
    expect(diagram(preview).querySelector("svg")?.dataset.theme).toBe("dark");
    const copy = preview.pane.cloneNode(true) as HTMLElement;

    const waiting = preview.paintLightDiagrams(copy);
    expect(waiting).not.toBeNull();
    expect(calls.map((c) => c.theme)).toEqual(["default", "default"]);
    await resolveAll();
    await waiting;
    const svgs = [...copy.querySelectorAll<SVGElement>(`.${DIAGRAM_CLASS} svg`)];
    expect(svgs.map((svg) => [svg.dataset.theme, svg.textContent])).toEqual([
      ["default", "graph TD\n  A-->B\n"],
      ["default", "graph TD\n  C-->D\n"],
    ]);
    expect(svgs[0].getAttribute("aria-label")).toBe(DIAGRAM_LABEL);
    expect(diagram(preview).querySelector("svg")?.dataset.theme).toBe("dark");
    expect(diagram(preview, 1).querySelector("svg")?.dataset.theme).toBe("dark");

    // ライトの外観で描き終えた図は、待たずにそのまま描き直す。
    const light = setupDiagrams("```mermaid\ngraph TD\n  A-->B\n```\n");
    await light.resolveAll();
    const lightCopy = light.preview.pane.cloneNode(true) as HTMLElement;
    expect(light.preview.paintLightDiagrams(lightCopy)).toBeNull();
    expect(light.calls).toEqual([]);
    expect(lightCopy.querySelector<SVGElement>(`.${DIAGRAM_CLASS} svg`)?.dataset.theme).toBe(
      "default",
    );
  });

  it("描き終わるまではコードブロックを出し、描けたら読み上げで img・名前「Mermaid の図」の SVG にする（PREVIEW-019）", async () => {
    const { preview, calls, resolveAll } = setupDiagrams("```mermaid\ngraph TD\n  A-->B\n```\n");
    expect(diagram(preview).querySelector("pre code")?.textContent).toBe("graph TD\n  A-->B\n");
    expect(calls.map((c) => [c.source, c.theme])).toEqual([["graph TD\n  A-->B\n", "default"]]);
    await resolveAll();
    const svg = diagram(preview).querySelector("svg")!;
    expect(diagram(preview).dataset.state).toBe(DIAGRAM_READY);
    expect(svg.getAttribute("role")).toBe("img");
    expect(svg.getAttribute("aria-label")).toBe(DIAGRAM_LABEL);
    expect(diagram(preview).querySelector("pre")).toBeNull();
  });

  it("accTitle の <title> があれば、それを読み上げの名前にし、SVG のスクリプトとイベントの属性は除く", async () => {
    const { preview, calls } = setupDiagrams("```mermaid\ngraph TD\n```\n");
    calls[0].resolve({
      ok: true,
      svg: '<svg onload="window.__z=1"><title>流れ</title><script>window.__z=2</script><a href="javascript:x"><text>A</text></a></svg>',
    });
    await flush();
    const svg = diagram(preview).querySelector("svg")!;
    expect(svg.getAttribute("aria-label")).toBe("流れ");
    expect(svg.hasAttribute("onload")).toBe(false);
    expect(svg.querySelector("script")).toBeNull();
    expect(svg.querySelector("a")?.hasAttribute("href")).toBe(false);
  });

  it("描けない図は、理由とコードの枠を出し、後の段落も描く（PREVIEW-020）", async () => {
    const { preview, resolveAll } = setupDiagrams(
      "```mermaid\ngraph TD\n  A-->\n```\n\n後の段落\n",
    );
    await resolveAll();
    const el = diagram(preview);
    expect(el.dataset.state).toBe(DIAGRAM_ERROR);
    expect(el.querySelector("strong")?.textContent).toBe(DIAGRAM_FAILED_MESSAGE);
    expect(el.querySelector(".preview-diagram-reason")?.textContent).toBe("Parse error on line 2:");
    expect(el.querySelector("pre code")?.textContent).toContain("graph TD");
    expect(preview.pane.querySelector("p:not(.preview-diagram-reason)")?.textContent).toBe(
      "後の段落",
    );
  });

  it("コードとテーマが同じ図は描き直さず、変わった図は描き終わるまで前の図を出しておく（PREVIEW-022）", async () => {
    const { ytext, timers, preview, calls, resolveAll } = setupDiagrams(
      "```mermaid\ngraph TD\n  A-->B\n```\n\n本文\n",
    );
    await resolveAll();
    const first = diagram(preview).querySelector("svg");

    ytext.insert(ytext.length, "\n追加\n");
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(calls).toHaveLength(0);
    expect(diagram(preview).querySelector("svg")).toBe(first);

    const at = ytext.toString().indexOf("A-->B");
    ytext.delete(at, 5);
    ytext.insert(at, "A-->C");
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(calls.map((c) => c.source)).toEqual(["graph TD\n  A-->C\n"]);
    expect(diagram(preview).querySelector("svg")?.textContent).toContain("A-->B");
    expect(diagram(preview).querySelector("pre")).toBeNull();

    // 描き終わる前にもう一度変わっても、前の図を出したまま。
    ytext.insert(ytext.length, "\n更に\n");
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(diagram(preview).querySelector("svg")?.textContent).toContain("A-->B");
    await resolveAll();
    expect(diagram(preview).querySelector("svg")?.textContent).toContain("A-->C");
  });

  it("上の図が描き終わって高さが変わっても、上端の段落が上端に残る（PREVIEW-013）", async () => {
    const paragraphs = Array.from({ length: 100 }, (_, i) => `段落${i + 1}`).join("\n\n");
    const { preview, resolveAll } = setupDiagrams(
      `\`\`\`mermaid\ngraph TD\n  A-->B\n\`\`\`\n\n${paragraphs}\n`,
    );
    // 要素の上端は元の行の 20px ごとに並び、図を描き終えると図より後の要素が 300px 下がることにする。
    let scrollTop = 0;
    Object.defineProperty(preview.pane, "scrollTop", {
      get: () => scrollTop,
      set: (value: number) => (scrollTop = value),
    });
    const rect = vi
      .spyOn(HTMLElement.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: HTMLElement) {
        if (this === preview.pane) return { top: 0, bottom: 600 } as DOMRect;
        const line = Number(this.getAttribute(LINE_START_ATTRIBUTE) ?? 0);
        const grown = diagram(preview).dataset.state === DIAGRAM_READY && line > 0 ? 300 : 0;
        const top = line * 20 + grown - scrollTop;
        return { top, bottom: top + 20 } as DOMRect;
      });
    const paragraph = () =>
      Array.from(preview.pane.querySelectorAll("p")).find((p) => p.textContent === "段落50")!;
    scrollTop = paragraph().getBoundingClientRect().top;
    expect(paragraph().getBoundingClientRect().top).toBe(0);

    await resolveAll();
    expect(diagram(preview).dataset.state).toBe(DIAGRAM_READY);
    expect(paragraph().getBoundingClientRect().top).toBe(0);
    rect.mockRestore();
  });

  it("本文の反映は図を描き終わるのを待たない（PREVIEW-004）", async () => {
    const { ytext, timers, preview } = setupDiagrams("```mermaid\ngraph TD\n  A-->B\n```\n");
    ytext.insert(ytext.length, "\n## 追加\n");
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(preview.pane.querySelector("h2")?.textContent).toBe("追加");
  });

  it("外観が変わると、開き直さずに図をそのテーマで描き直す（PREVIEW-024）", async () => {
    const { preview, calls, resolveAll, scheme } = setupDiagrams(
      "```mermaid\ngraph TD\n  A-->B\n```\n",
    );
    await resolveAll();
    expect(diagram(preview).querySelector("svg")?.getAttribute("data-theme")).toBe("default");
    scheme.set(true);
    expect(calls.map((c) => c.theme)).toEqual(["dark"]);
    expect(diagram(preview).querySelector("svg")?.getAttribute("data-theme")).toBe("default");
    await resolveAll();
    expect(diagram(preview).querySelector("svg")?.getAttribute("data-theme")).toBe("dark");
    preview.destroy();
    expect(scheme.listeners.size).toBe(0);
  });

  it("読み込めなかった描き手は、プレビューを出し直したときにもう一度読み込ませる", () => {
    const { preview, renderer } = setupDiagrams("```mermaid\ngraph TD\n```\n");
    const retry = vi.mocked(renderer.retry!);
    retry.mockClear();
    preview.setMode("only");
    expect(retry).not.toHaveBeenCalled();
    preview.setMode("editor");
    preview.setMode("split");
    expect(retry).toHaveBeenCalledTimes(1);
    preview.deactivate();
    preview.activate();
    expect(retry).toHaveBeenCalledTimes(2);
  });

  it("読み込めない失敗の結果は使い回さない", async () => {
    const { ytext, timers, calls } = setupDiagrams("```mermaid\ngraph TD\n```\n");
    calls
      .splice(0)[0]
      .resolve({ ok: false, message: DIAGRAM_LOAD_FAILED_MESSAGE, transient: true });
    await flush();
    ytext.insert(ytext.length, "\n本文\n");
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(calls).toHaveLength(1);
  });
});

describe("スクロールの連動", () => {
  /** 1 行を 20px とし、エディタも欄も、元の行の位置にそのまま並んでいることにする。 */
  const LINE = 20;
  const VIEW = 600;

  /** `## 見出し{n}` と 3 行の本文の段落からなる 200 節の文書（PREVIEW-033）。節 n の見出しは 6(n-1) 行目。 */
  const sections = (count = 200) =>
    Array.from(
      { length: count },
      (_, i) => `## 見出し${i + 1}\n\n本文${i + 1}の1\n本文${i + 1}の2\n本文${i + 1}の3\n`,
    ).join("\n");
  const headingLine = (n: number, offset = 0) => 6 * (n - 1) + offset;

  /** スクロールの位置を読み書きできる要素にする。 */
  function scrollable(el: HTMLElement, height: () => number) {
    let top = 0;
    Object.defineProperty(el, "scrollTop", {
      get: () => top,
      set: (value: number) => (top = Math.max(0, Math.min(value, height() - VIEW))),
    });
    Object.defineProperty(el, "scrollHeight", { get: height });
    Object.defineProperty(el, "clientHeight", { get: () => VIEW });
  }

  /**
   * `grown` は元の行 `line` の要素がずれる高さ（図を描き終えて高さが変わったことにする）。
   */
  function setupLinked(
    content: string,
    {
      diagramRenderers = [],
      grown = () => 0,
    }: { diagramRenderers?: DiagramRenderer[]; grown?: (line: number) => number } = {},
  ) {
    const doc = new Y.Doc();
    const ytext = doc.getText("content");
    ytext.insert(0, content);
    const host = document.createElement("div");
    const editor = document.createElement("div");
    host.append(editor);
    document.body.append(host);
    const timers = fakeTimers();
    const lines = () => ytext.toString().split("\n").length;
    scrollable(editor, () => lines() * LINE);
    const scroller = {
      element: editor,
      topLine: vi.fn(() => editor.scrollTop / LINE),
      scrollToLine: vi.fn((line: number) => {
        editor.scrollTop = line * LINE;
      }),
    };
    const frames: (() => void)[] = [];
    const preview = createPreview({
      host,
      editor,
      ytext,
      setTimer: timers.setTimer,
      editorScroller: scroller,
      requestFrame: (callback) => frames.push(callback),
      diagramRenderers,
      colorScheme: null,
    });
    const pane = preview.pane;
    scrollable(pane, () => lines() * LINE);
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
      this: HTMLElement,
    ) {
      if (this === pane) return { top: 0, bottom: VIEW } as DOMRect;
      const start = Number(this.getAttribute(LINE_START_ATTRIBUTE) ?? 0);
      const end = Number(this.getAttribute(LINE_END_ATTRIBUTE) ?? start + 1);
      const top = start * LINE + grown(start) - pane.scrollTop;
      return {
        top,
        bottom: end * LINE + grown(Math.max(start, end - 1)) - pane.scrollTop,
      } as DOMRect;
    });
    preview.activate();
    const scroll = (el: HTMLElement, top: number) => {
      el.scrollTop = top;
      el.dispatchEvent(new Event("scroll"));
    };
    /** 連動で動かした側のスクロールの知らせ（ブラウザが後から出すもの）を出し、描画のフレームを進める。 */
    const settle = () => {
      editor.dispatchEvent(new Event("scroll"));
      pane.dispatchEvent(new Event("scroll"));
      frames.splice(0).forEach((f) => f());
      editor.dispatchEvent(new Event("scroll"));
      pane.dispatchEvent(new Event("scroll"));
    };
    /** 欄の上端から見出し `text` の上端までの差。 */
    const headingOffset = (text: string) => {
      const h = Array.from(pane.querySelectorAll("h2")).find((e) => e.textContent === text)!;
      return h.getBoundingClientRect().top - pane.getBoundingClientRect().top;
    };
    return { ytext, editor, pane, scroller, timers, preview, scroll, settle, headingOffset };
  }

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("エディタをスクロールすると、エディタの上端の行に当たる位置を欄の上端にし、動かし返さない（PREVIEW-033）", () => {
    const { editor, pane, scroller, preview, scroll, settle, headingOffset } =
      setupLinked(sections());
    preview.setMode("split");
    scroll(editor, headingLine(100) * LINE);
    expect(headingOffset("見出し100")).toBe(0);
    // 段落の中ほどの行は、段落の中で補間する。
    scroll(editor, headingLine(100, 3.5) * LINE);
    expect(pane.scrollTop).toBe(headingLine(100, 3.5) * LINE);
    settle();
    expect(scroller.scrollToLine).not.toHaveBeenCalled();
    expect(editor.scrollTop).toBe(headingLine(100, 3.5) * LINE);
  });

  it("欄をスクロールすると、欄の上端の行をエディタの上端にし、そのあと欄は動かない（PREVIEW-034）", () => {
    const { editor, pane, scroller, preview, scroll, settle, headingOffset } =
      setupLinked(sections());
    preview.setMode("split");
    scroll(pane, headingLine(50) * LINE);
    expect(scroller.scrollToLine).toHaveBeenLastCalledWith(headingLine(50));
    expect(editor.scrollTop).toBe(headingLine(50) * LINE);
    // 連動で動かしたエディタの知らせでは、欄を動かし返さない。
    settle();
    expect(scroller.topLine).not.toHaveBeenCalled();
    expect(headingOffset("見出し50")).toBe(0);
    expect(editor.scrollTop).toBe(headingLine(50) * LINE);
  });

  it("欄から動かしたエディタが測り直しで位置を直しても、動かした先に戻し、欄を動かし返さない。人がエディタを操作したら欄を合わせる", () => {
    const { editor, pane, scroller, preview, scroll, headingOffset } = setupLinked(sections());
    preview.setMode("split");
    scroll(pane, headingLine(50) * LINE);
    expect(editor.scrollTop).toBe(headingLine(50) * LINE);
    // CodeMirror が行の高さを測り直してスクロールの位置を直した（連動の見張りのフレームのあと）。
    scroll(editor, headingLine(50) * LINE + 380);
    expect(scroller.scrollToLine).toHaveBeenLastCalledWith(headingLine(50));
    expect(editor.scrollTop).toBe(headingLine(50) * LINE);
    expect(headingOffset("見出し50")).toBe(0);
    expect(scroller.topLine).not.toHaveBeenCalled();

    // 人がホイールでエディタを動かしたら、エディタの上端の行に欄を合わせる。
    editor.dispatchEvent(new Event("wheel"));
    scroll(editor, headingLine(60) * LINE);
    expect(headingOffset("見出し60")).toBe(0);
  });

  it("片方が先頭・末尾なら、もう一方も先頭・末尾にする", () => {
    const { editor, pane, preview, scroll, settle } = setupLinked(sections());
    preview.setMode("split");
    scroll(editor, editor.scrollHeight);
    expect(pane.scrollTop).toBe(pane.scrollHeight - VIEW);
    settle();
    scroll(editor, 0);
    expect(pane.scrollTop).toBe(0);
    settle();
    scroll(pane, pane.scrollHeight);
    expect(editor.scrollTop).toBe(editor.scrollHeight - VIEW);
    settle();
    scroll(pane, 0);
    expect(editor.scrollTop).toBe(0);
  });

  it("先頭に段落が入っても、描き直したあとはエディタの上端の行に欄を合わせ直す（PREVIEW-035）", async () => {
    const { ytext, editor, timers, preview, scroll, settle, headingOffset } =
      setupLinked(sections());
    preview.setMode("split");
    scroll(editor, headingLine(100) * LINE);
    settle();

    const lines = Array.from({ length: 30 }, (_, i) => `前に入れた行${i + 1}`).join("\n");
    ytext.insert(0, `${lines}\n\n`);
    // エディタは見えている行を保つ（SYNC-007）。描き直すまでは、欄の中身が古いので連動させない。
    scroll(editor, (headingLine(100) + 31) * LINE);
    expect(headingOffset("見出し100")).toBe(0);
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(preview.pane.querySelector("p")?.textContent).toContain("前に入れた行30");
    expect(headingOffset("見出し100")).toBe(0);
    expect(editor.scrollTop).toBe((headingLine(100) + 31) * LINE);
  });

  it("見出しへのリンクを押すと、欄とエディタの上端をその見出しにする（PREVIEW-036）", () => {
    const body = Array.from({ length: 200 }, (_, i) => `本文${i + 1}`).join("\n");
    const { editor, scroller, preview, settle, headingOffset } = setupLinked(
      `[目的へ](#目的)\n\n${body}\n\n## 目的\n\n${body}\n`,
    );
    preview.setMode("split");
    preview.pane
      .querySelector("a")!
      .dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    expect(headingOffset("目的")).toBe(0);
    expect(scroller.scrollToLine).toHaveBeenLastCalledWith(203);
    expect(editor.scrollTop).toBe(203 * LINE);
    settle();
    expect(headingOffset("目的")).toBe(0);
  });

  it("「プレビューだけ」の間は、欄をスクロールしても隠れているエディタに触れない。「エディタとプレビュー」に移ると欄の上端の行にエディタを合わせる", () => {
    const { editor, pane, scroller, preview, scroll, settle, headingOffset } =
      setupLinked(sections());
    preview.setMode("split");
    scroll(editor, headingLine(10) * LINE);
    settle();
    const read = scroller.topLine.mock.calls.length;
    preview.setMode("only");
    scroll(pane, headingLine(70) * LINE);
    settle();
    expect(scroller.scrollToLine).not.toHaveBeenCalled();
    expect(scroller.topLine).toHaveBeenCalledTimes(read);
    expect(editor.scrollTop).toBe(headingLine(10) * LINE);

    preview.setMode("split");
    expect(headingOffset("見出し70")).toBe(0);
    expect(editor.scrollTop).toBe(headingLine(70) * LINE);
  });

  it("図を描き終えて要素の高さが変わったら、エディタの上端の行に欄を合わせ直す（PREVIEW-033）", async () => {
    let resolve: (result: DiagramResult) => void = () => {};
    const renderer: DiagramRenderer = {
      languages: ["mermaid"],
      render: () => new Promise((r) => (resolve = r)),
    };
    let ready = false;
    const { editor, scroll, settle, preview, headingOffset } = setupLinked(
      `\`\`\`mermaid\ngraph TD\n  A-->B\n\`\`\`\n\n${sections()}`,
      { diagramRenderers: [renderer], grown: (line) => (ready && line > 3 ? 300 : 0) },
    );
    preview.setMode("split");
    scroll(editor, headingLine(100, 5) * LINE);
    settle();
    expect(headingOffset("見出し100")).toBe(0);

    ready = true;
    resolve({ ok: true, svg: "<svg></svg>" });
    await flush();
    expect(headingOffset("見出し100")).toBe(0);
  });

  it("欄から動かしたエディタが落ち着く前に図を描き終えても、欄の上端の要素を保ち、エディタをその行に合わせ直す（PREVIEW-033）", async () => {
    let resolve: (result: DiagramResult) => void = () => {};
    const renderer: DiagramRenderer = {
      languages: ["mermaid"],
      render: () => new Promise((r) => (resolve = r)),
    };
    const { editor, pane, scroller, scroll, preview, headingOffset } = setupLinked(
      `\`\`\`mermaid\ngraph TD\n  A-->B\n\`\`\`\n\n${sections()}`,
      {
        diagramRenderers: [renderer],
        // 図を差し替えたら、図より後ろの要素が 300px 下にずれる。
        grown: (line) => (document.querySelector("svg") && line > 3 ? 300 : 0),
      },
    );
    preview.setMode("split");
    // 欄を慣性で動かし続けている間（連動の見張りのフレームを進めない）に、図を描き終える。
    scroll(pane, (headingLine(100) + 5) * LINE);
    expect(editor.scrollTop).toBe((headingLine(100) + 5) * LINE);

    resolve({ ok: true, svg: "<svg></svg>" });
    await flush();
    expect(headingOffset("見出し100")).toBe(0);
    expect(scroller.scrollToLine).toHaveBeenLastCalledWith(headingLine(100) + 5);
    expect(editor.scrollTop).toBe((headingLine(100) + 5) * LINE);
    expect(scroller.topLine).not.toHaveBeenCalled();
  });

  it("欄から動かしたエディタが落ち着く前に描き直しても、欄の上端の要素を保ち、エディタをその行に合わせ直す（PREVIEW-035）", async () => {
    const { ytext, editor, pane, scroller, timers, preview, scroll, headingOffset } =
      setupLinked(sections());
    preview.setMode("split");
    scroll(pane, headingLine(100) * LINE);

    const lines = Array.from({ length: 30 }, (_, i) => `前に入れた行${i + 1}`).join("\n");
    ytext.insert(0, `${lines}\n\n`);
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(preview.pane.querySelector("p")?.textContent).toContain("前に入れた行30");
    expect(headingOffset("見出し100")).toBe(0);
    expect(scroller.scrollToLine).toHaveBeenLastCalledWith(headingLine(100) + 31);
    expect(editor.scrollTop).toBe((headingLine(100) + 31) * LINE);
    expect(scroller.topLine).not.toHaveBeenCalled();
  });

  it("「エディタだけ」から「エディタとプレビュー」に移ると、エディタの上端の行に欄を合わせる", () => {
    const { editor, preview, scroll, headingOffset } = setupLinked(sections());
    scroll(editor, headingLine(30) * LINE);
    preview.setMode("split");
    expect(headingOffset("見出し30")).toBe(0);
  });
});
