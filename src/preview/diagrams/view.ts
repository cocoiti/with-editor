import { DIAGRAM_CLASS, type DiagramBlock } from "../render";
import { DIAGRAM_FAILED_MESSAGE, DIAGRAM_LABEL } from "./language";
import type { DiagramRenderer, DiagramResult, DiagramTheme } from "./types";

/** 描いた図の要素の `data-state`。描き終わるまでは付けない。 */
export const DIAGRAM_READY = "ready";
export const DIAGRAM_ERROR = "error";

/** 描き直す前に出していた図の中身。 */
export interface ShownDiagram {
  state: string;
  /** 出していた図のコードとテーマの組。 */
  key: string | undefined;
  nodes: Node[];
}

interface Entry {
  promise: Promise<DiagramResult>;
  result?: DiagramResult;
}

export interface DiagramPainter {
  /** 描き直す前に、今出している図の中身（描き終わったものだけ）を図の順に取り出す。 */
  take(content: ParentNode): (ShownDiagram | null)[];
  /**
   * 描いた中身 `content` の図の要素に `blocks` の図を `theme` の色で描く。コードとテーマが前と同じ図は前の結果を
   * そのまま出し、まだ描いていない図は描き終わるまで同じ順の前の図（`previous`）か、コードブロックを出しておく。
   * 描き終わって図を後から差し替えるときは、差し替えを `around` に渡して呼ばせる（上端の要素を戻すため）。
   */
  paint(
    content: ParentNode,
    blocks: readonly DiagramBlock[],
    theme: DiagramTheme,
    previous: readonly (ShownDiagram | null)[],
    around?: (replace: () => void) => void,
  ): void;
  /**
   * 写した中身 `content`（プレビューの欄の外。印刷の中身など）の図の要素に、`blocks` の図を `theme` の色で描き直す。
   * どれも前に描いた結果があればすぐに描き直して `null` を返し、まだ描いていない図があれば、すべてを描き終えて
   * から描き直して解決する Promise を返す。プレビューの欄の図・覚えている結果の組は変えない。
   */
  paintCopy(
    content: ParentNode,
    blocks: readonly DiagramBlock[],
    theme: DiagramTheme,
  ): Promise<void> | null;
  /** 読み込めなかった描き手を、次に描くときにもう一度読み込ませる。 */
  retry(): void;
}

/** SVG の文字列から要素を作る。スクリプトとイベントの属性・スクリプトのリンクは除く。 */
function parseSvg(svg: string, doc: Document): SVGSVGElement | null {
  const template = doc.createElement("template");
  template.innerHTML = svg;
  const el = template.content.querySelector("svg");
  if (!el) return null;
  for (const script of el.querySelectorAll("script")) script.remove();
  for (const node of [el, ...el.querySelectorAll("*")]) {
    for (const attr of Array.from(node.attributes)) {
      const name = attr.name.toLowerCase();
      if (name.startsWith("on")) node.removeAttribute(attr.name);
      else if (
        (name === "href" || name === "xlink:href") &&
        /^\s*(javascript|vbscript|data):/i.test(attr.value)
      ) {
        node.removeAttribute(attr.name);
      }
    }
  }
  return el;
}

/** 図の要素に結果を出す。 */
function fill(el: HTMLElement, result: DiagramResult, source: string): void {
  const doc = el.ownerDocument;
  const svg = result.ok ? parseSvg(result.svg, doc) : null;
  if (svg) {
    // 読み上げの名前は図の accTitle（mermaid が `<title>` にする）、なければ「Mermaid の図」。
    const title = svg.querySelector(":scope > title")?.textContent?.trim();
    svg.setAttribute("role", "img");
    svg.setAttribute("aria-label", title || DIAGRAM_LABEL);
    svg.removeAttribute("aria-labelledby");
    el.replaceChildren(svg);
    el.dataset.state = DIAGRAM_READY;
    return;
  }
  const heading = doc.createElement("strong");
  heading.textContent = DIAGRAM_FAILED_MESSAGE;
  const reason = doc.createElement("p");
  reason.className = "preview-diagram-reason";
  reason.textContent = result.ok ? DIAGRAM_FAILED_MESSAGE : result.message;
  const pre = doc.createElement("pre");
  const code = doc.createElement("code");
  code.textContent = source;
  pre.append(code);
  el.replaceChildren(heading, reason, pre);
  el.dataset.state = DIAGRAM_ERROR;
}

/**
 * プレビューの図を描く（docs/spec/preview.md の「図」）。描き手はコードブロックの言語で選ぶ。
 * 描いた結果は、直近に描いた中身で使ったコードとテーマの組の分だけ覚えておく。
 */
export function createDiagramPainter(renderers: readonly DiagramRenderer[]): DiagramPainter {
  const cache = new Map<string, Entry>();
  /** 図の要素に出している結果のコードとテーマの組。 */
  const shownKeys = new WeakMap<HTMLElement, string>();
  let generation = 0;
  const rendererFor = (language: string) => renderers.find((r) => r.languages.includes(language));

  const keyFor = (block: DiagramBlock, theme: DiagramTheme) =>
    `${block.language}\u0000${theme}\u0000${block.source}`;
  const entryFor = (
    block: DiagramBlock,
    theme: DiagramTheme,
    key: string,
    remember = true,
  ): Entry => {
    const cached = cache.get(key);
    if (cached) return cached;
    const renderer = rendererFor(block.language);
    const entry: Entry = {
      promise: renderer
        ? renderer.render(block.source, theme).catch((error: unknown) => ({
            ok: false as const,
            message: error instanceof Error ? error.message : String(error),
          }))
        : Promise.resolve({ ok: false as const, message: DIAGRAM_FAILED_MESSAGE }),
    };
    entry.promise = entry.promise.then((result) => {
      entry.result = result;
      if (!result.ok && result.transient && cache.get(key) === entry) cache.delete(key);
      return result;
    });
    if (remember) cache.set(key, entry);
    return entry;
  };

  return {
    take(content) {
      return Array.from(content.querySelectorAll<HTMLElement>(`.${DIAGRAM_CLASS}`)).map((el) =>
        el.dataset.state
          ? { state: el.dataset.state, nodes: Array.from(el.childNodes), key: shownKeys.get(el) }
          : null,
      );
    },
    paint(content, blocks, theme, previous, around = (replace) => replace()) {
      generation += 1;
      const current = generation;
      const elements = Array.from(content.querySelectorAll<HTMLElement>(`.${DIAGRAM_CLASS}`));
      const used = new Set<string>();
      elements.forEach((el, i) => {
        const block = blocks[i];
        if (!block) return;
        const key = keyFor(block, theme);
        used.add(key);
        const entry = entryFor(block, theme, key);
        const old = previous[i];
        const keep = () => {
          if (!old) return;
          el.replaceChildren(...old.nodes);
          el.dataset.state = old.state;
          if (old.key !== undefined) shownKeys.set(el, old.key);
        };
        if (entry.result) {
          // 同じ結果を出していた図は、要素を作り直さずに移す。
          if (old?.key === key) keep();
          else {
            fill(el, entry.result, block.source);
            shownKeys.set(el, key);
          }
          return;
        }
        keep();
        void entry.promise.then((result) => {
          if (current !== generation || !el.isConnected) return;
          around(() => {
            fill(el, result, block.source);
            shownKeys.set(el, key);
          });
        });
      });
      for (const key of cache.keys()) if (!used.has(key)) cache.delete(key);
    },
    paintCopy(content, blocks, theme) {
      const targets = Array.from(
        content.querySelectorAll<HTMLElement>(`.${DIAGRAM_CLASS}`),
      ).flatMap((el, i) => {
        const block = blocks[i];
        return block
          ? [{ el, block, entry: entryFor(block, theme, keyFor(block, theme), false) }]
          : [];
      });
      const paintAll = () => {
        for (const { el, block, entry } of targets)
          if (entry.result) fill(el, entry.result, block.source);
      };
      if (targets.every(({ entry }) => entry.result)) {
        paintAll();
        return null;
      }
      return Promise.all(targets.map(({ entry }) => entry.promise)).then(paintAll);
    },
    retry() {
      for (const renderer of renderers) renderer.retry?.();
    },
  };
}
