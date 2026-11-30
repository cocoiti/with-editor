import type * as Y from "yjs";
import { DARK_SCHEME_QUERY } from "../editor/theme";
import type { PreviewBackend } from "./backend";
import { createMermaidRenderer } from "./diagrams/mermaid";
import type { DiagramRenderer, DiagramTheme } from "./diagrams/types";
import { createDiagramPainter } from "./diagrams/view";
import { createImageLoader, type ImageLoaderOptions } from "./images";
import {
  cannotOpenLinkMessage,
  classifyLink,
  LINK_NOTICE_MS,
  linkNotFoundMessage,
  notOpenableMessage,
  unsupportedSchemeMessage,
} from "./links";
import {
  createMarkdownRenderer,
  elementIndexForLine,
  LINE_END_ATTRIBUTE,
  LINE_START_ATTRIBUTE,
  lineAt,
  lineStarts,
  mapOffset,
  renderPreview,
  type DiagramBlock,
} from "./render";
import { createRenderScheduler } from "./schedule";
import {
  atEnd,
  atStart,
  type BlockPosition,
  createEchoGuard,
  createFollower,
  type EditorScroller,
  lineForPosition,
  positionForLine,
} from "./scroll-sync";
import { t } from "../i18n";

/** Markdown の文書のタブの中身の出し方（docs/spec/preview.md の「配置と切り替え」）。 */
export type PreviewMode = "editor" | "split" | "only";

/** メニューの「表示」の「プレビューを横に表示」「プレビューだけを表示」で、本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。 */
export const MENU_PREVIEW_SPLIT = "menu-preview-split";
export const MENU_PREVIEW_ONLY = "menu-preview-only";

/** 読み上げの名前。 */
export const PREVIEW_LABEL = t("preview.label");
export const SEPARATOR_LABEL = t("preview.separator");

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

/** 外観（ダークか）の問い合わせのうち使う部分。 */
export type ColorSchemeQuery = Pick<
  MediaQueryList,
  "matches" | "addEventListener" | "removeEventListener"
>;

let sharedRenderers: readonly DiagramRenderer[] | null = null;
/** 図の描き手。mermaid はウィンドウで 1 つを使い回す（読み込むのは初めて描くときだけ）。 */
const defaultDiagramRenderers = () => (sharedRenderers ??= [createMermaidRenderer()]);

const defaultColorScheme = (): ColorSchemeQuery | null =>
  typeof window.matchMedia === "function" ? window.matchMedia(DARK_SCHEME_QUERY) : null;

export interface PreviewOptions {
  /** エディタとプレビューの欄を並べる欄（タブの部品の `editor`）。 */
  host: HTMLElement;
  /** エディタの要素。「プレビューだけ」のときは隠す。 */
  editor: HTMLElement;
  ytext: Y.Text;
  /** 単体テストで時計を差し替える。 */
  setTimer?: (callback: () => void, ms: number) => unknown;
  /** 図の描き手（単体テストで差し替える）。 */
  diagramRenderers?: readonly DiagramRenderer[];
  /** 外観の問い合わせ（単体テストで差し替える）。 */
  colorScheme?: ColorSchemeQuery | null;
  /** リンクと手元の画像のために本体とやりとりする。なければリンクは見出しへのものだけが働き、手元の画像は読めない。 */
  backend?: PreviewBackend | null;
  /** リンクを押したときの知らせ（ウィンドウの右下）を出す。 */
  notify?: (message: string, ms: number) => void;
  /** 画像の Blob の URL の作り方と大きさの測り方（単体テストで差し替える）。 */
  imageOptions?: Omit<ImageLoaderOptions, "read">;
  /** エディタのスクロール。「エディタとプレビュー」のとき、プレビューの欄のスクロールと連動させる。 */
  editorScroller?: EditorScroller;
  /** 次の描画のフレームで呼ぶ（単体テストで差し替える）。 */
  requestFrame?: (callback: () => void) => unknown;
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
  /**
   * 欄から写した中身 `copy`（印刷の中身）の図を、外観に関わらずライトのテーマ（`default`）で描き直す
   * （docs/spec/editor.md の「プリント」）。すぐに描き直せたら `null`、まだ描いていない図があれば描き終えて解決する
   * Promise を返す。
   */
  paintLightDiagrams(copy: ParentNode): Promise<void> | null;
  /** タブを選んだ（枠に入れた）あと。出していれば今の内容で描く。 */
  activate(): void;
  /**
   * 文書のパスが変わった（名称未設定の文書の最初の保存など）。相対パスの画像の解き方が変わるので、読んだ画像を捨て、
   * 出していれば描き直す（docs/spec/preview.md の「パスの解き方」）。
   */
  reloadImages(): void;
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
 * 出している間は、文書の内容が変わるたびに間隔をあけて描き直す。「エディタとプレビュー」では、エディタと欄の
 * スクロールを両方向に連動させ、描き直したあとはエディタの上端の行に欄を合わせ直す。「プレビューだけ」では、
 * 描き直す前に上端にあった要素を上端に戻し、隠れているエディタには触れない。
 * 選んでいないタブ・「エディタだけ」のときは描かず、出したときに描く。
 */
export function createPreview({
  host,
  editor,
  ytext,
  setTimer,
  diagramRenderers = defaultDiagramRenderers(),
  colorScheme = defaultColorScheme(),
  backend = null,
  notify = () => {},
  imageOptions,
  editorScroller,
  requestFrame,
}: PreviewOptions): Preview {
  const md = createMarkdownRenderer(diagramRenderers.flatMap((r) => r.languages));
  const painter = createDiagramPainter(diagramRenderers);
  const images = createImageLoader({
    ...imageOptions,
    read: (path) =>
      backend ? backend.readImage(path) : Promise.resolve({ ok: false, problem: "unreadable" }),
  });
  const theme = (): DiagramTheme => (colorScheme?.matches ? "dark" : "default");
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
  /** 今描いている中身の図のコードブロック（図の要素と同じ順）。 */
  let diagramBlocks: readonly DiagramBlock[] = [];
  const visible = () => active && mode !== "editor";

  const blocks = () =>
    Array.from(content.querySelectorAll<HTMLElement>(`[${LINE_START_ATTRIBUTE}]`));
  const lineOf = (el: HTMLElement) => Number(el.getAttribute(LINE_START_ATTRIBUTE));

  // エディタとプレビューのスクロールの連動（docs/spec/preview.md の「連動」「合わせ直すとき」）。
  const guard = createEchoGuard(requestFrame);
  /** 連動で動かしたエディタを、CodeMirror の測り直しが落ち着くまで動かした先に留める。 */
  const follower = editorScroller ? createFollower(editorScroller.element, requestFrame) : null;
  /** エディタと欄のスクロールを連動させるか。「プレビューだけ」の間は、隠れているエディタに触れない。 */
  const linked = () =>
    active && mode === "split" && editorScroller !== undefined && starts !== null;
  /** 要素の位置（欄の中身の先頭から）。描き直した・図や画像を描いた・欄の大きさが変わったら測り直す。 */
  let positions: BlockPosition[] | null = null;
  const invalidatePositions = () => {
    positions = null;
  };
  const measurePositions = (): BlockPosition[] => {
    if (positions) return positions;
    const origin = pane.getBoundingClientRect().top - pane.scrollTop;
    positions = blocks().map((el) => {
      const rect = el.getBoundingClientRect();
      const start = lineOf(el);
      const end = Number(el.getAttribute(LINE_END_ATTRIBUTE) ?? start + 1);
      return { start, end, top: rect.top - origin, bottom: rect.bottom - origin };
    });
    return positions;
  };
  const extent = () => ({ lines: starts?.length ?? 0, height: pane.scrollHeight });
  const maxScroll = (el: Element) => Math.max(0, el.scrollHeight - el.clientHeight);
  /** 欄のスクロールの位置を連動で変える（動かした知らせは連動のもとにしない）。 */
  const scrollPaneTo = (top: number) => {
    if (Math.abs(pane.scrollTop - top) < 1) return;
    pane.scrollTop = top;
    guard.mark(pane);
  };
  /** 欄から動かしたエディタが測り直しで落ち着くまでの間か。この間は欄がもとなので、エディタの位置を使わない。 */
  const followingPane = () => linked() && follower?.active === true;
  /**
   * エディタの上端の小数の行番号に欄を合わせる。エディタは動かさない。欄から動かしたエディタが落ち着くまでの間は、
   * エディタの位置は欄に合わせている途中なので、代わりに欄の上端の行にエディタを合わせ直す。
   */
  const alignPaneToEditor = () => {
    if (followingPane()) {
      alignEditorToPane();
      return;
    }
    if (!linked() || !editorScroller) return;
    const el = editorScroller.element;
    if (atStart(el)) scrollPaneTo(0);
    else if (atEnd(el)) scrollPaneTo(maxScroll(pane));
    else scrollPaneTo(positionForLine(measurePositions(), editorScroller.topLine(), extent()));
  };
  /** エディタの上端を小数の行番号 `line`（先頭・末尾なら端）にする。欄は動かさない。 */
  const scrollEditorTo = (line: number | "start" | "end") => {
    if (!editorScroller) return;
    const scroller = editorScroller;
    const el = scroller.element;
    const apply = () => {
      if (line === "start") el.scrollTop = 0;
      else if (line === "end") el.scrollTop = maxScroll(el);
      else scroller.scrollToLine(line);
    };
    apply();
    // CodeMirror が行の高さを測り直してスクロールの位置を直しても、落ち着くまでは動かした先に動かし直し、
    // その知らせで欄を動かし返さない。
    follower?.start(apply);
  };
  /** 欄の上端の小数の行番号にエディタを合わせる。欄は動かさない。 */
  const alignEditorToPane = () => {
    if (!linked()) return;
    if (atStart(pane)) scrollEditorTo("start");
    else if (atEnd(pane)) scrollEditorTo("end");
    else scrollEditorTo(lineForPosition(measurePositions(), pane.scrollTop, extent()));
  };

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

  /**
   * 図を後から差し替えるとき、「エディタとプレビュー」ではエディタの上端の行に欄を合わせ直し、「プレビューだけ」では
   * 差し替える前に上端にあった要素を、差し替えたあとも上端に戻す。欄から動かしたエディタが落ち着くまでの間は、
   * 欄がもとなので、上端にあった要素を上端に戻してから、欄の上端の行にエディタを合わせ直す。
   */
  const keepAnchor = (replace: () => void) => {
    const holdPane = !linked() || followingPane();
    const anchor = visible() && holdPane ? captureAnchor() : null;
    replace();
    invalidatePositions();
    if (!holdPane) alignPaneToEditor();
    else if (anchor) {
      restoreAnchor(anchor);
      if (linked()) alignEditorToPane();
    }
  };

  /** `keepPane` なら、「エディタとプレビュー」でも欄をエディタに合わせず、上端にあった要素を上端に戻す。 */
  const draw = (keepPane = false) => {
    scheduler.cancel();
    const anchor = saved;
    saved = null;
    const source = ytext.toString();
    const result = renderPreview(md, source);
    if (result.kind === "html") {
      const shown = painter.take(content);
      content.innerHTML = result.html;
      diagramBlocks = result.diagrams;
      painter.paint(content, result.diagrams, theme(), shown, keepAnchor);
      images.paint(content, keepAnchor);
      content.hidden = false;
      message.hidden = true;
      message.textContent = "";
      starts = lineStarts(source);
      invalidatePositions();
      // 欄から動かしたエディタが落ち着くまでの間は、欄がもとなので、上端にあった要素を上端に戻してから
      // 欄の上端の行にエディタを合わせ直す。
      if (!keepPane && linked() && !followingPane()) alignPaneToEditor();
      else if (anchor) {
        restoreAnchor(anchor);
        if (!keepPane && linked()) alignEditorToPane();
      } else if (!keepPane) alignPaneToEditor();
    } else {
      diagramBlocks = [];
      content.replaceChildren();
      images.paint(content);
      content.hidden = true;
      message.hidden = false;
      message.textContent = result.message;
      if (result.error) message.dataset.error = "";
      else delete message.dataset.error;
      starts = null;
      invalidatePositions();
    }
  };
  const scheduler = createRenderScheduler(() => draw(), setTimer);
  const observer = (event: Y.YTextEvent) => {
    // 描いた中身は変更の前の内容なので、そこで上端の要素を覚えてから、変更に合わせて位置をずらす。
    if (!saved && visible() && !scheduler.pending) saved = captureAnchor();
    if (saved) saved = { ...saved, offset: mapOffset(saved.offset, event.delta) };
    if (visible()) scheduler.change();
  };
  ytext.observe(observer);
  // 外観が変わったら、開き直さずに図をその外観のテーマで描き直す（描き終わるまで前の図を出しておく）。
  const onColorScheme = () => {
    if (!visible()) return;
    if (!saved) saved = captureAnchor();
    draw();
  };
  colorScheme?.addEventListener("change", onColorScheme);

  // 片方をスクロールすると、もう一方を 1 回だけ動かす。描き直しを待っている間は、欄の中身が文書の今の内容と
  // 違うので連動させず、描き直したあとにエディタの上端の行に合わせ直す。
  const onEditorScroll = () => {
    if (!editorScroller || follower?.onScroll()) return;
    if (!scheduler.pending) alignPaneToEditor();
  };
  const onPaneScroll = () => {
    if (guard.isEcho(pane)) return;
    if (!scheduler.pending) alignEditorToPane();
  };
  editorScroller?.element.addEventListener("scroll", onEditorScroll, { passive: true });
  pane.addEventListener("scroll", onPaneScroll, { passive: true });
  // 図・画像を描き終えて要素の高さが変わった・欄の幅が変わった（境目・ウィンドウの大きさ・右の欄）ら測り直し、
  // エディタの上端の行に欄を合わせ直す。
  const resizeObserver =
    typeof ResizeObserver === "function"
      ? new ResizeObserver(() => {
          invalidatePositions();
          if (!scheduler.pending) alignPaneToEditor();
        })
      : null;
  resizeObserver?.observe(pane);
  resizeObserver?.observe(content);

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

  /** 見出し `id` を欄の上端までスクロールする。当たる見出しがなければ何もしない。 */
  const scrollToHeading = (id: string) => {
    const heading = Array.from(content.querySelectorAll<HTMLElement>("[id]")).find(
      (el) => el.id === id,
    );
    if (!heading) return;
    pane.scrollTop += heading.getBoundingClientRect().top - pane.getBoundingClientRect().top;
    // 「エディタとプレビュー」では、エディタもその見出しの行を上端にする。
    if (linked() && !scheduler.pending) {
      guard.mark(pane);
      scrollEditorTo(lineOf(heading));
    }
  };
  const tell = (text: string) => notify(text, LINK_NOTICE_MS);
  /** ファイルへのパスのリンクを、このウィンドウのタブで開いてもらう（docs/spec/preview.md の「リンク」）。 */
  const openFile = async (path: string) => {
    if (!backend) return;
    const outcome = await backend.openFile(path);
    if (outcome.kind === "notFound") tell(linkNotFoundMessage(path));
    else if (outcome.kind === "notOpenable") tell(notOpenableMessage(outcome.name));
  };
  // リンクを押してもページを移らない（既定の動きをいつも止める）。見出しへのリンクは欄の中をスクロールし、
  // http・https・mailto は既定のアプリで、ファイルへのパスはタブで開く（docs/spec/preview.md の「リンク」）。
  const onLink = (event: MouseEvent) => {
    const target = event.target instanceof Element ? event.target.closest("a") : null;
    if (!target || !pane.contains(target)) return;
    event.preventDefault();
    if (event.type !== "click") return;
    const href = target.getAttribute("href") ?? "";
    const link = classifyLink(href);
    switch (link.kind) {
      case "heading":
        scrollToHeading(link.id);
        return;
      case "external":
        if (!backend) return;
        backend.openUrl(link.url).catch((error: unknown) => {
          console.error("リンクを既定のアプリで開けません", error);
          tell(cannotOpenLinkMessage(href));
        });
        return;
      case "file":
        openFile(link.path).catch((error: unknown) =>
          console.error("リンク先のファイルを開けません", error),
        );
        return;
      case "unsupported":
        tell(unsupportedSchemeMessage(link.scheme));
        return;
    }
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
      const wasVisible = visible();
      if (!saved && wasVisible) saved = captureAnchor();
      const previous = mode;
      mode = next;
      applyMode();
      if (!visible()) {
        scheduler.cancel();
        return;
      }
      if (!wasVisible) {
        painter.retry();
        images.reset();
      }
      // 「プレビューだけ」から「エディタとプレビュー」に移ったら、欄は動かさず、欄の上端の行にエディタを合わせる。
      const fromOnly = wasVisible && previous === "only";
      draw(fromOnly);
      if (fromOnly) alignEditorToPane();
    },
    setPercent,
    paintLightDiagrams(copy) {
      return painter.paintCopy(copy, diagramBlocks, "default");
    },
    activate() {
      active = true;
      if (!visible()) return;
      painter.retry();
      images.reset();
      draw();
    },
    reloadImages() {
      images.reset();
      if (active && visible()) draw();
    },
    deactivate() {
      if (!saved && visible()) saved = captureAnchor();
      active = false;
      scheduler.cancel();
    },
    destroy() {
      scheduler.cancel();
      ytext.unobserve(observer);
      colorScheme?.removeEventListener("change", onColorScheme);
      images.reset();
      editorScroller?.element.removeEventListener("scroll", onEditorScroll);
      follower?.dispose();
      resizeObserver?.disconnect();
      separator.remove();
      pane.remove();
    },
  };
}
