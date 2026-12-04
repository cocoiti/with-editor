import MarkdownIt, {
  type Env,
  type MarkdownIt as MarkdownItInstance,
  type Token,
} from "markdown-it";
import {
  fenceLanguage,
  MAX_DIAGRAMS,
  PLANTUML_UNSUPPORTED_MESSAGE,
  TOO_MANY_DIAGRAMS_MESSAGE,
  UNSUPPORTED_DIAGRAM_LANGUAGES,
} from "./diagrams/language";
import { classifyImage, imageProblemMessage } from "./links";
import { t } from "../i18n";

/** 描かずに止める文書の長さ（UTF-16 の単位。docs/spec/preview.md の「描き方」）。これを超えたら止める。 */
export const MAX_PREVIEW_LENGTH = 1_000_000;

/** プレビューの欄に出す文言（docs/spec/preview.md）。 */
export const EMPTY_MESSAGE = t("preview.empty");
export const TOO_LARGE_MESSAGE = t("preview.tooLarge");
export const RENDER_FAILED_MESSAGE = t("preview.failed");

/**
 * 描いたブロックの要素に付ける、文書の中の元の行の範囲 [始め, 終わり)（0 から。markdown-it のトークンの `map`）の属性
 * （docs/spec/preview.md の「行の対応」）。エディタとのスクロールの連動と、描き直したときのスクロールの位置に使う。
 */
export const LINE_START_ATTRIBUTE = "data-line-start";
export const LINE_END_ATTRIBUTE = "data-line-end";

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
interface RenderEnv extends Env {
  diagrams?: DiagramBlock[];
}

/** 手元の画像を読み込んでいる間の枠の文字。 */
export const imageLabel = (alt: string) => t("preview.image", { alt });

/** 画像の枠（読み込んでいる間・出せないとき）の要素の class。 */
export const IMAGE_FRAME_CLASS = "preview-image";
/** 出せない画像の枠の 1 行目（代替の文字）と 2 行目（理由）の要素の class。 */
export const IMAGE_ALT_CLASS = "preview-image-alt";
export const IMAGE_REASON_CLASS = "preview-image-reason";
/** 出した画像の要素の class。 */
export const IMAGE_CLASS = "preview-img";
/** 読み込む手元の画像の枠に付ける、書いたままの行き先の属性。 */
export const IMAGE_PATH_ATTRIBUTE = "data-image-path";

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
/** トークンの属性を文字で取る（markdown-it 15 の型は数も返す。ここで使う属性は文字）。無ければ null。 */
function attrText(token: Token, name: string): string | null {
  const value = token.attrGet(name);
  return value === null ? null : String(value);
}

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
function diagramFences(md: MarkdownItInstance, diagramLanguages: readonly string[]): void {
  const fence =
    md.renderer.rules.fence ??
    ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options));
  const escape = md.utils.escapeHtml;
  const note = (text: string) => `<div class="${DIAGRAM_NOTE_CLASS}">${escape(text)}</div>\n`;
  md.renderer.rules.fence = (tokens, idx, options, renderEnv, self) => {
    const env: RenderEnv = renderEnv ?? {};
    const token = tokens[idx];
    const html = fence(tokens, idx, options, env, self);
    const language = fenceLanguage(md.utils.unescapeAll(token.info));
    if (diagramLanguages.includes(language)) {
      const diagrams = (env.diagrams ??= []);
      if (diagrams.length >= MAX_DIAGRAMS) return html + note(TOO_MANY_DIAGRAMS_MESSAGE);
      diagrams.push({ language, source: token.content });
      const lineAttrs = [LINE_START_ATTRIBUTE, LINE_END_ATTRIBUTE]
        .map((name) => {
          const value = attrText(token, name);
          return value === null ? "" : ` ${name}="${escape(value)}"`;
        })
        .join("");
      return `<div class="${DIAGRAM_CLASS}"${lineAttrs}>${html}</div>\n`;
    }
    if (UNSUPPORTED_DIAGRAM_LANGUAGES.includes(language)) {
      return html + note(PLANTUML_UNSUPPORTED_MESSAGE);
    }
    return html;
  };
}

/** 見出しの id・タスクリスト・ブロックの元の行を付ける。 */
function decorate(md: MarkdownItInstance): void {
  md.core.ruler.push("with_editor_preview", (state) => {
    const slug = createSlugger();
    const tokens = state.tokens;
    for (let i = 0; i < tokens.length; i++) {
      const token = tokens[i];
      if (token.map && token.nesting !== -1 && token.block && token.type !== "inline") {
        token.attrSet(LINE_START_ATTRIBUTE, String(token.map[0]));
        token.attrSet(LINE_END_ATTRIBUTE, String(token.map[1]));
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
  // 画像は `data:` の画像だけをその場で出し、手元の画像は本体から読むまで枠を出しておく（src/preview/images.ts）。
  // 外部の画像は読み込まない（docs/spec/preview.md の「画像」）。
  md.renderer.rules.image = (tokens, idx, options, env, self) => {
    const token = tokens[idx];
    const alt = self.renderInlineAsText(token.children ?? [], options, env);
    const src = attrText(token, "src") ?? "";
    const title = attrText(token, "title");
    const target = classifyImage(src);
    if (target.kind === "data") {
      const titleAttr = title ? ` title="${escape(title)}"` : "";
      return `<img class="${IMAGE_CLASS}" src="${escape(target.src)}" alt="${escape(alt)}"${titleAttr}>`;
    }
    if (target.kind === "local") {
      const titleAttr = title ? ` data-title="${escape(title)}"` : "";
      return `<span class="${IMAGE_FRAME_CLASS}" ${IMAGE_PATH_ATTRIBUTE}="${escape(target.path)}" data-alt="${escape(alt)}"${titleAttr}>${escape(imageLabel(alt))}</span>`;
    }
    return imageFrameHtml(alt, imageProblemMessage(target.problem, src), escape);
  };
  // リンクにポインタを置くと、リンク先の文字（書いたままの文字）をツールチップで出す。
  const linkOpen =
    md.renderer.rules.link_open ??
    ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options));
  md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
    tokens[idx].attrSet("title", tokens[idx].attrGet("href") ?? "");
    return linkOpen(tokens, idx, options, env, self);
  };
}

/** 出せない画像の枠。1 行目に代替の文字（空なら出さない）、2 行目に理由を出す。 */
function imageFrameHtml(alt: string, reason: string, escape: (text: string) => string): string {
  const altLine = alt ? `<span class="${IMAGE_ALT_CLASS}">${escape(alt)}</span>` : "";
  return `<span class="${IMAGE_FRAME_CLASS}">${altLine}<span class="${IMAGE_REASON_CLASS}">${escape(reason)}</span></span>`;
}

/**
 * プレビューの描き方（docs/spec/preview.md の「描き方」、docs/adr/2026-11-29-preview-local-images-via-backend.md）。
 * CommonMark に GitHub の表・取り消し線・URL の自動リンク・タスクリストを足し、HTML のタグは解釈せず文字のまま出す。
 * `diagramLanguages`（小文字）の言語のコードブロックは、図を描く要素で包む。
 */
export function createMarkdownRenderer(
  diagramLanguages: readonly string[] = [],
): MarkdownItInstance {
  const md = new MarkdownIt("default", {
    html: false,
    linkify: true,
    typographer: false,
    breaks: false,
  });
  // リンク・画像の行き先は書いたままの文字で持つ（ツールチップ・枠の文に出し、本体に渡して解く）。
  // markdown-it の既定の validateLink（javascript:・vbscript:・file:・画像でない data: を断る）はそのまま使う。
  md.normalizeLink = (url) => url;
  decorate(md);
  diagramFences(md, diagramLanguages);
  return md;
}

/** 文書の中身をどう描くか。 */
export type PreviewContent =
  | { kind: "html"; html: string; diagrams: DiagramBlock[] }
  | { kind: "message"; message: string; error?: boolean };

/** 文書の中身 `source` を描く。空・空白と改行だけ・大きすぎる・失敗したときは欄に出す文言にする。 */
export function renderPreview(md: MarkdownItInstance, source: string): PreviewContent {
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
