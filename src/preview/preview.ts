import type * as Y from "yjs";
import {
  createMarkdownRenderer,
  elementIndexForLine,
  lineAt,
  lineStarts,
  mapOffset,
  renderPreview,
  SOURCE_LINE_ATTRIBUTE,
} from "./render";
import { createRenderScheduler } from "./schedule";

/** Markdown の文書のタブの中身の出し方（docs/spec/preview.md の「配置と切り替え」）。 */
export type PreviewMode = "editor" | "split" | "only";

/** メニューの「表示」の「プレビューを横に表示」「プレビューだけを表示」で、本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。 */
export const MENU_PREVIEW_SPLIT = "menu-preview-split";
export const MENU_PREVIEW_ONLY = "menu-preview-only";

/** 読み上げの名前。 */
export const PREVIEW_LABEL = "プレビュー";
export const SEPARATOR_LABEL = "エディタとプレビューの境目";

/** エディタの幅の割合（%）の範囲・既定・矢印のキーで動かす幅。 */
export const MIN_EDITOR_PERCENT = 20;
export const MAX_EDITOR_PERCENT = 80;
export const DEFAULT_EDITOR_PERCENT = 50;
export const KEY_STEP_PERCENT = 5;

/** エディタの幅の割合を範囲に収める。 */
export const clampPercent = (percent: number) =>
  Math.min(MAX_EDITOR_PERCENT, Math.max(MIN_EDITOR_PERCENT, percent));

/** メニューの項目を選んだときの次の出し方。チェックの付いた項目（今の出し方）なら「エディタだけ」に戻す。 */
export function nextPreviewMode(current: PreviewMode, chosen: "split" | "only"): PreviewMode {
  return current === chosen ? "editor" : chosen;
}

export interface PreviewOptions {
  /** エディタとプレビューの欄を並べる欄（タブの部品の `editor`）。 */
  host: HTMLElement;
  /** エディタの要素。「プレビューだけ」のときは隠す。 */
  editor: HTMLElement;
  ytext: Y.Text;
  /** 単体テストで時計を差し替える。 */
  setTimer?: (callback: () => void, ms: number) => unknown;
}

export interface Preview {
  /** プレビューの欄（`region`）。 */
  readonly pane: HTMLElement;
  /** エディタとプレビューの境目（`separator`）。 */
  readonly separator: HTMLElement;
  readonly mode: PreviewMode;
  /** エディタの幅の割合（%）。 */
  readonly percent: number;
  setMode(mode: PreviewMode): void;
  setPercent(percent: number): void;
  /** タブを選んだ（枠に入れた）あと。出していれば今の内容で描く。 */
  activate(): void;
  /** タブを枠から外す前。上端にある要素を覚える。 */
  deactivate(): void;
  destroy(): void;
}

/** 上端にあった要素の、文書の今の内容での始まりの位置と、要素の上端から欄の上端までの差。 */
interface Anchor {
  offset: number;
  delta: number;
}

/**
 * Markdown の文書のプレビュー（docs/spec/preview.md）。`host` の中のエディタの右に、境目とプレビューの欄を並べる。
 * 出している間は、文書の内容が変わるたびに間隔をあけて描き直し、描き直す前に上端にあった要素を上端に戻す。
 * 選んでいないタブ・「エディタだけ」のときは描かず、出したときに描く。
 */
export function createPreview({ host, editor, ytext, setTimer }: PreviewOptions): Preview {
  const md = createMarkdownRenderer();
  const separator = document.createElement("div");
  separator.className = "preview-separator";
  separator.setAttribute("role", "separator");
  separator.setAttribute("aria-orientation", "vertical");
  separator.setAttribute("aria-label", SEPARATOR_LABEL);
  separator.setAttribute("aria-valuemin", String(MIN_EDITOR_PERCENT));
  separator.setAttribute("aria-valuemax", String(MAX_EDITOR_PERCENT));
  separator.tabIndex = 0;
  const pane = document.createElement("div");
  pane.className = "preview-pane";
  pane.setAttribute("role", "region");
  pane.setAttribute("aria-label", PREVIEW_LABEL);
  pane.tabIndex = 0;
  const content = document.createElement("div");
  content.className = "preview-content";
  const message = document.createElement("div");
  message.className = "preview-message";
  message.hidden = true;
  pane.append(content, message);
  separator.hidden = true;
  pane.hidden = true;
  host.append(separator, pane);

  let mode: PreviewMode = "editor";
  let percent = DEFAULT_EDITOR_PERCENT;
  let active = false;
  /** 今描いている内容の行の始まり。文言を出しているときは `null`。 */
  let starts: number[] | null = null;
  /**
   * 次に描き直したときに上端に戻す要素。描いてから初めて内容が変わったとき・タブを外す前に描いた中身から覚え、
   * そのあとの変更に合わせて位置をずらす。
   */
  let saved: Anchor | null = null;
  const visible = () => active && mode !== "editor";

  const blocks = () =>
    Array.from(content.querySelectorAll<HTMLElement>(`[${SOURCE_LINE_ATTRIBUTE}]`));
  const lineOf = (el: HTMLElement) => Number(el.getAttribute(SOURCE_LINE_ATTRIBUTE));

  /** 上端にある要素（重なっていれば内側のもの）を、描いた内容の中の位置で覚える。 */
  const captureAnchor = (): Anchor | null => {
    if (!starts || pane.hidden) return null;
    const top = pane.getBoundingClientRect().top;
    let found: HTMLElement | null = null;
    let before: HTMLElement | null = null;
    for (const el of blocks()) {
      const rect = el.getBoundingClientRect();
      if (rect.top > top + 0.5) continue;
      before = el;
      if (rect.bottom > top) found = el;
    }
    const el = found ?? before;
    if (!el) return null;
    return {
      offset: starts[Math.min(lineOf(el), starts.length - 1)],
      delta: top - el.getBoundingClientRect().top,
    };
  };

  /** 覚えた位置の要素（消えていればその直前の要素）を上端に戻す。 */
  const restoreAnchor = (anchor: Anchor) => {
    if (!starts) return;
    const line = lineAt(starts, anchor.offset);
    const elements = blocks();
    const index = elementIndexForLine(elements.map(lineOf), line);
    if (index === -1) {
      pane.scrollTop = 0;
      return;
    }
    const el = elements[index];
    pane.scrollTop +=
      el.getBoundingClientRect().top - pane.getBoundingClientRect().top + anchor.delta;
  };

  const draw = () => {
    scheduler.cancel();
    const anchor = saved;
    saved = null;
    const source = ytext.toString();
    const result = renderPreview(md, source);
    if (result.kind === "html") {
      content.innerHTML = result.html;
      content.hidden = false;
      message.hidden = true;
      message.textContent = "";
      starts = lineStarts(source);
      if (anchor) restoreAnchor(anchor);
    } else {
      content.replaceChildren();
      content.hidden = true;
      message.hidden = false;
      message.textContent = result.message;
      if (result.error) message.dataset.error = "";
      else delete message.dataset.error;
      starts = null;
    }
  };
  const scheduler = createRenderScheduler(draw, setTimer);
  const observer = (event: Y.YTextEvent) => {
    // 描いた中身は変更の前の内容なので、そこで上端の要素を覚えてから、変更に合わせて位置をずらす。
    if (!saved && visible() && !scheduler.pending) saved = captureAnchor();
    if (saved) saved = { ...saved, offset: mapOffset(saved.offset, event.delta) };
    if (visible()) scheduler.change();
  };
  ytext.observe(observer);

  const applyPercent = () => {
    host.style.setProperty("--editor-ratio", String(percent / 100));
    separator.setAttribute("aria-valuenow", String(Math.round(percent)));
  };
  const applyMode = () => {
    if (mode === "editor") delete host.dataset.preview;
    else host.dataset.preview = mode;
    separator.hidden = mode !== "split";
    pane.hidden = mode === "editor";
    // CodeMirror の基本のテーマは `.cm-editor` に `display: flex !important` を付けるので、important で隠す。
    if (mode === "only") editor.style.setProperty("display", "none", "important");
    else editor.style.removeProperty("display");
  };
  applyPercent();

  const setPercent = (next: number) => {
    percent = clampPercent(next);
    applyPercent();
  };

  // 境目のドラッグ・ダブルクリック・矢印のキー。
  let dragging = false;
  separator.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    event.preventDefault();
    dragging = true;
    separator.setPointerCapture?.(event.pointerId);
  });
  separator.addEventListener("pointermove", (event) => {
    if (!dragging) return;
    const rect = host.getBoundingClientRect();
    if (rect.width <= 0) return;
    setPercent(((event.clientX - rect.left) / rect.width) * 100);
  });
  const stopDrag = (event: PointerEvent) => {
    if (!dragging) return;
    dragging = false;
    separator.releasePointerCapture?.(event.pointerId);
  };
  separator.addEventListener("pointerup", stopDrag);
  separator.addEventListener("pointercancel", stopDrag);
  separator.addEventListener("dblclick", () => setPercent(DEFAULT_EDITOR_PERCENT));
  separator.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    setPercent(percent + (event.key === "ArrowRight" ? KEY_STEP_PERCENT : -KEY_STEP_PERCENT));
  });

  // リンクを押してもページを移らない。見出しへのリンクだけ、その見出しを欄の上端までスクロールする。
  const onLink = (event: MouseEvent) => {
    const target = event.target instanceof Element ? event.target.closest("a") : null;
    if (!target || !pane.contains(target)) return;
    event.preventDefault();
    if (event.type !== "click") return;
    const href = target.getAttribute("href") ?? "";
    if (!href.startsWith("#")) return;
    let id: string;
    try {
      id = decodeURIComponent(href.slice(1));
    } catch {
      id = href.slice(1);
    }
    const heading = Array.from(content.querySelectorAll<HTMLElement>("[id]")).find(
      (el) => el.id === id,
    );
    if (!heading) return;
    pane.scrollTop += heading.getBoundingClientRect().top - pane.getBoundingClientRect().top;
  };
  pane.addEventListener("click", onLink);
  pane.addEventListener("auxclick", onLink);
  // コピーするのは見えている文字だけ（HTML の形では書かない）。
  pane.addEventListener("copy", (event) => {
    const selection = pane.ownerDocument.getSelection();
    if (!selection || !event.clipboardData) return;
    event.preventDefault();
    event.clipboardData.setData("text/plain", selection.toString());
  });

  return {
    pane,
    separator,
    get mode() {
      return mode;
    },
    get percent() {
      return percent;
    },
    setMode(next) {
      if (next === mode) return;
      if (!saved && visible()) saved = captureAnchor();
      mode = next;
      applyMode();
      if (!visible()) {
        scheduler.cancel();
        return;
      }
      draw();
    },
    setPercent,
    activate() {
      active = true;
      if (visible()) draw();
    },
    deactivate() {
      if (!saved && visible()) saved = captureAnchor();
      active = false;
      scheduler.cancel();
    },
    destroy() {
      scheduler.cancel();
      ytext.unobserve(observer);
      separator.remove();
      pane.remove();
    },
  };
}
