import MarkdownIt from "markdown-it";
import type Token from "markdown-it/lib/token.mjs";
import {
  fenceLanguage,
  MAX_DIAGRAMS,
  PLANTUML_UNSUPPORTED_MESSAGE,
  TOO_MANY_DIAGRAMS_MESSAGE,
  UNSUPPORTED_DIAGRAM_LANGUAGES,
} from "./diagrams/language";

/** 描かずに止める文書の長さ（UTF-16 の単位。docs/spec/preview.md の「描き方」）。これを超えたら止める。 */
export const MAX_PREVIEW_LENGTH = 1_000_000;

/** プレビューの欄に出す文言（docs/spec/preview.md）。 */
export const EMPTY_MESSAGE = "プレビューする内容がありません";
export const TOO_LARGE_MESSAGE = "文書が大きいため、プレビューを止めています（100 万文字まで）";
export const RENDER_FAILED_MESSAGE = "プレビューを描けません";

/** 描いたブロックの要素に付ける、文書の中の始まりの行（0 から）の属性。描き直したときのスクロールの位置に使う。 */
export const SOURCE_LINE_ATTRIBUTE = "data-source-line";

/** 図を描くコードブロックの要素の class。描き終わるまでは中にコードブロックを出しておく。 */
export const DIAGRAM_CLASS = "preview-diagram";
/** コードブロックの下に添える文の要素の class。 */
export const DIAGRAM_NOTE_CLASS = "preview-diagram-note";

/** 図に描くコードブロック。描いた中身の {@link DIAGRAM_CLASS} の要素と同じ順に並ぶ。 */
export interface DiagramBlock {
  language: string;
  source: string;
}

/** 描くときに markdown-it の `env` で受け渡すもの。 */
interface RenderEnv {
  diagrams?: DiagramBlock[];
}

/** 画像の代わりの枠の文字。 */
export const imageLabel = (alt: string) => `画像: ${alt}`;

/**
 * 見出しの文字から GitHub と同じ規則で id の元を作る: 小文字にし、Unicode の文字・数字・空白・`-`・`_` 以外を除き、
 * 空白を 1 つずつ `-` にする（docs/spec/preview.md の「描き方」）。結合文字（濁点など）は文字の一部として残す。
 */
export function headingSlug(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^\p{L}\p{M}\p{N}\s_-]/gu, "")
    .replace(/\s/g, "-");
}

/** 同じ文書の中で同じ id が既にあれば、後ろの見出しから順に `-1`・`-2`… を付ける。 */
export function createSlugger(): (text: string) => string {
  const used = new Set<string>();
  const counts = new Map<string, number>();
  return (text) => {
    const base = headingSlug(text);
    let slug = base;
    let count = counts.get(base) ?? 0;
    while (used.has(slug)) {
      count += 1;
      slug = `${base}-${count}`;
    }
    counts.set(base, count);
    used.add(slug);
    return slug;
  };
}

/** 行内のトークンの見える文字。 */
function inlineText(token: Token): string {
  return (token.children ?? [])
    .map((child) => {
      if (child.type === "text" || child.type === "code_inline") return child.content;
      if (child.type === "image") return inlineText(child);
      return "";
    })
    .join("");
}

const TASK_MARKER = /^\[([ xX])\][ \t]/;

/**
 * フェンスのコードブロックのうち、`diagramLanguages` の言語のものは図を描く要素で包み、上から
 * {@link MAX_DIAGRAMS} 個までを `env.diagrams` に集める。それを超えたもの・PlantUML のものは、
 * コードブロックの下に描かない理由を添える（docs/spec/preview.md の「図」）。
 */
function diagramFences(md: MarkdownIt, diagramLanguages: readonly string[]): void {
  const fence =
    md.renderer.rules.fence ??
    ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options));
  const escape = md.utils.escapeHtml;
  const note = (text: string) => `<div class="${DIAGRAM_NOTE_CLASS}">${escape(text)}</div>\n`;
  md.renderer.rules.fence = (tokens, idx, options, env: RenderEnv, self) => {
    const token = tokens[idx];
    const html = fence(tokens, idx, options, env, self);
    const language = fenceLanguage(md.utils.unescapeAll(token.info));
    if (diagramLanguages.includes(language)) {
      const diagrams = (env.diagrams ??= []);
      if (diagrams.length >= MAX_DIAGRAMS) return html + note(TOO_MANY_DIAGRAMS_MESSAGE);
      diagrams.push({ language, source: token.content });
      const line = token.attrGet(SOURCE_LINE_ATTRIBUTE);
      const lineAttr = line === null ? "" : ` ${SOURCE_LINE_ATTRIBUTE}="${escape(line)}"`;
      return `<div class="${DIAGRAM_CLASS}"${lineAttr}>${html}</div>\n`;
    }
    if (UNSUPPORTED_DIAGRAM_LANGUAGES.includes(language)) {
      return html + note(PLANTUML_UNSUPPORTED_MESSAGE);
    }
    return html;
  };
}

/** 見出しの id・タスクリスト・ブロックの元の行を付ける。 */
function decorate(md: MarkdownIt): void {
  md.core.ruler.push("with_editor_preview", (state) => {
    const slug = createSlugger();
    const tokens = state.tokens;
    for (let i = 0; i < tokens.length; i++) {
      const token = tokens[i];
      if (token.map && token.nesting !== -1 && token.block && token.type !== "inline") {
        token.attrSet(SOURCE_LINE_ATTRIBUTE, String(token.map[0]));
      }
      if (token.type === "heading_open") {
        const inline = tokens[i + 1];
        if (inline?.type === "inline") token.attrSet("id", slug(inlineText(inline)));
      }
      if (
        token.type === "inline" &&
        tokens[i - 1]?.type === "paragraph_open" &&
        tokens[i - 2]?.type === "list_item_open"
      ) {
        const first = token.children?.[0];
        const match = first?.type === "text" ? TASK_MARKER.exec(first.content) : null;
        if (first && match) {
          first.content = first.content.slice(match[0].length);
          const box = new state.Token("task_checkbox", "input", 0);
          box.meta = { checked: match[1] !== " " };
          token.children?.unshift(box);
          tokens[i - 2].attrJoin("class", "task-list-item");
        }
      }
    }
  });
  const escape = md.utils.escapeHtml;
  md.renderer.rules.task_checkbox = (tokens, idx) =>
    `<input type="checkbox" class="task-list-item-checkbox" disabled${
      (tokens[idx].meta as { checked: boolean }).checked ? " checked" : ""
    }> `;
  // 画像は読み込まず、代替の文字の枠にする（docs/spec/preview.md の「リンクと画像」）。
  md.renderer.rules.image = (tokens, idx, options, env, self) => {
    const alt = self.renderInlineAsText(tokens[idx].children ?? [], options, env);
    return `<span class="preview-image">${escape(imageLabel(alt))}</span>`;
  };
  // リンクにポインタを置くと、リンク先の文字をツールチップで出す。
  const linkOpen =
    md.renderer.rules.link_open ??
    ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options));
  md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
    const href = tokens[idx].attrGet("href") ?? "";
    tokens[idx].attrSet("title", md.normalizeLinkText(href));
    return linkOpen(tokens, idx, options, env, self);
  };
}

/**
 * プレビューの描き方（docs/spec/preview.md の「描き方」、docs/adr/2026-11-29-markdown-preview-markdown-it-escaped-html.md）。
 * CommonMark に GitHub の表・取り消し線・URL の自動リンク・タスクリストを足し、HTML のタグは解釈せず文字のまま出す。
 * `diagramLanguages`（小文字）の言語のコードブロックは、図を描く要素で包む。
 */
export function createMarkdownRenderer(diagramLanguages: readonly string[] = []): MarkdownIt {
  const md = new MarkdownIt("default", {
    html: false,
    linkify: true,
    typographer: false,
    breaks: false,
  });
  decorate(md);
  diagramFences(md, diagramLanguages);
  return md;
}

/** 文書の中身をどう描くか。 */
export type PreviewContent =
  | { kind: "html"; html: string; diagrams: DiagramBlock[] }
  | { kind: "message"; message: string; error?: boolean };

/** 文書の中身 `source` を描く。空・空白と改行だけ・大きすぎる・失敗したときは欄に出す文言にする。 */
export function renderPreview(md: MarkdownIt, source: string): PreviewContent {
  if (source.length > MAX_PREVIEW_LENGTH) return { kind: "message", message: TOO_LARGE_MESSAGE };
  if (/^[ \t\r\n]*$/.test(source)) return { kind: "message", message: EMPTY_MESSAGE };
  try {
    const env: RenderEnv = {};
    const html = md.render(source, env);
    return { kind: "html", html, diagrams: env.diagrams ?? [] };
  } catch (error) {
    console.error("プレビューを描けません", error);
    return { kind: "message", message: RENDER_FAILED_MESSAGE, error: true };
  }
}

/** `source` の各行の始まりの位置（UTF-16 の単位）。行の区切りは markdown-it と同じく `\r\n`・`\r`・`\n`。 */
export function lineStarts(source: string): number[] {
  const starts = [0];
  const re = /\r\n?|\n/g;
  for (let m = re.exec(source); m; m = re.exec(source)) starts.push(m.index + m[0].length);
  return starts;
}

/** 位置 `offset` を含む行（0 から）。 */
export function lineAt(starts: readonly number[], offset: number): number {
  let lo = 0;
  let hi = starts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (starts[mid] <= offset) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/**
 * 元の行の並び `lines`（描いた要素の文書の順）から、行 `line` の要素を選ぶ。その行の要素がなければ、その前にある
 * 要素のうちいちばん後ろの行のもの。同じ行の要素が複数あれば、後ろのもの（内側の要素）。なければ -1。
 */
export function elementIndexForLine(lines: readonly number[], line: number): number {
  let best = -1;
  for (let i = 0; i < lines.length; i++) {
    if (lines[i] > line) continue;
    if (best === -1 || lines[i] >= lines[best]) best = i;
  }
  return best;
}

/** Yjs の変更（`delta`）の 1 つ。 */
type DeltaOp = { retain?: number; insert?: unknown; delete?: number };

/**
 * 変更の前の位置 `offset` を、変更 `delta` のあとの位置にする。ちょうどその位置に入った文字の分は後ろにずらし
 * （要素の前に入ったものとする）、消えた範囲に入っていれば範囲の始まりにする。
 */
export function mapOffset(offset: number, delta: readonly DeltaOp[]): number {
  let result = offset;
  let pos = 0;
  for (const op of delta) {
    if (pos > offset) break;
    if (op.retain !== undefined) pos += op.retain;
    else if (op.insert !== undefined) {
      result += typeof op.insert === "string" ? op.insert.length : 1;
    } else if (op.delete !== undefined) {
      if (pos < offset) result -= Math.min(op.delete, offset - pos);
      pos += op.delete;
    }
  }
  return result;
}
