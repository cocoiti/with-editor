import type { FolderInfo } from "../document/backend";
import { type FolderBackend, isFolderListError } from "./backend";
import { FolderTree, pathsTo, type TreeRow } from "./tree";
import { t } from "../i18n";

/** サイドバーの幅の既定・下限・上限（px。docs/spec/folders.md の「出す・隠す・幅」）。 */
export const SIDEBAR_DEFAULT_WIDTH = 240;
export const SIDEBAR_MIN_WIDTH = 160;
export const SIDEBAR_MAX_WIDTH = 480;

/** 境目にフォーカスがあるときに ←・→ で変える幅（px）。 */
export const SIDEBAR_KEY_STEP = 16;

/** 行の高さ・開いたフォルダのすぐ下の階層の左の余白・1 段深くなるごとの字下げ（px）。 */
export const ROW_HEIGHT = 24;
export const INDENT_BASE = 8;
export const INDENT_STEP = 16;

/** 開閉の三角（閉じた行・開いた行）。 */
export const COLLAPSED_MARK = "▸";
export const EXPANDED_MARK = "▾";

/** 開いたフォルダそのものがなくなったときに一覧の代わりに出す文。 */
export const MISSING_FOLDER_MESSAGE = t("folders.missing");

/** 読めない中のフォルダの子の行の代わりに出す文。開いたフォルダそのものを読めないときにも一覧の代わりに出す。 */
export const CANNOT_OPEN_ROW = t("folders.cannotOpen");

/** 境目の読み上げの名前。 */
export const SEPARATOR_LABEL = t("folders.separator");

/** 見えている範囲の外に余分に描く行の数（スクロールしたときにすぐ見えるように）。 */
const OVERSCAN = 8;

/** 一覧の高さがまだ決まっていないとき（描く前・単体テスト）に描く行の数。 */
const FALLBACK_VISIBLE_ROWS = 40;

/** 幅を 160〜480px に収める。 */
export function clampWidth(width: number): number {
  return Math.min(SIDEBAR_MAX_WIDTH, Math.max(SIDEBAR_MIN_WIDTH, Math.round(width)));
}

export interface FolderSidebarOptions {
  /** 開いたフォルダ。 */
  folder: FolderInfo;
  /** 本体に頼むこと。 */
  backend: FolderBackend;
  /** 初めの幅（px。開き直したウィンドウ。160〜480px に収める）。省けば既定の幅。 */
  initialWidth?: number | null;
  /**
   * 初めに開く行のフォルダの絶対パス（開き直したウィンドウ）。開いたフォルダの中を読み終えたら、浅いものから順に開く。
   * 今はない・読めないフォルダは開かない。
   */
  initialExpanded?: readonly string[];
  /** 幅を変えたとき（ウィンドウの記録に書く）。 */
  onWidthChange?(width: number): void;
}

export interface FolderSidebar {
  readonly element: HTMLElement;
  /** 一覧（`tree`）。 */
  readonly tree: HTMLElement;
  /** 右の境目（`separator`）。 */
  readonly separator: HTMLElement;
  /** 今の幅（px）。 */
  readonly width: number;
  /** 幅を変える（160〜480px に収める）。 */
  setWidth(width: number): void;
  /** 出しているか。 */
  readonly visible: boolean;
  /** 出す・隠す（隠しても幅は保つ）。 */
  setVisible(visible: boolean): void;
  /**
   * 選んでいるタブの文書のパス（シンボリックリンクを解いた先。タブが 0 個なら `null`）を当てる。`reveal` なら（選んで
   * いるタブが変わった・文書を開いた）、その行が閉じた行のフォルダの中にあれば親のフォルダの行をすべて開き、その行が
   * 見える位置まで一覧をスクロールする。
   */
  setCurrent(path: string | null, reveal: boolean): Promise<void>;
  /** 本体から、見えている開いたフォルダ `paths` の中が変わったと知らされた。その階層だけを読み直す。 */
  refresh(paths: readonly string[]): Promise<void>;
  /** 開いたフォルダの中身を初めて読み終えたら解決する。 */
  readonly ready: Promise<void>;
  destroy(): void;
}

let nextId = 0;

/**
 * フォルダのウィンドウのサイドバー（docs/spec/folders.md の「サイドバー」）を作る。上端に開いたフォルダの名前を出し、
 * その下に中身を木の形で出す（見える行だけを描く）。フォルダの行を開くたびに中身を読み、見えている開いたフォルダを
 * 本体に知らせて監視してもらう。キーボードの操作は WAI-ARIA の Tree View のパターンで、フォーカスは一覧の要素に
 * 置いたまま `aria-activedescendant` で行を指す。
 */
export function createFolderSidebar({
  folder,
  backend,
  initialWidth,
  initialExpanded = [],
  onWidthChange,
}: FolderSidebarOptions): FolderSidebar {
  const uid = `folder-tree-${(nextId += 1)}`;
  const model = new FolderTree(folder.path);
  const element = document.createElement("aside");
  element.className = "folder-sidebar";
  const body = document.createElement("div");
  body.className = "folder-sidebar-body";
  const title = document.createElement("div");
  title.className = "folder-sidebar-title";
  title.textContent = folder.name;
  title.title = folder.path;
  const tree = document.createElement("div");
  tree.className = "folder-tree";
  tree.setAttribute("role", "tree");
  tree.setAttribute("aria-label", folder.name);
  tree.tabIndex = 0;
  const spacer = document.createElement("div");
  spacer.className = "folder-tree-spacer";
  tree.append(spacer);
  const message = document.createElement("div");
  message.className = "folder-sidebar-message";
  message.hidden = true;
  body.append(title, tree, message);
  const separator = document.createElement("div");
  separator.className = "folder-sidebar-separator";
  separator.setAttribute("role", "separator");
  separator.setAttribute("aria-orientation", "vertical");
  separator.setAttribute("aria-label", SEPARATOR_LABEL);
  separator.setAttribute("aria-valuemin", String(SIDEBAR_MIN_WIDTH));
  separator.setAttribute("aria-valuemax", String(SIDEBAR_MAX_WIDTH));
  separator.tabIndex = 0;
  element.append(body, separator);

  let width = SIDEBAR_DEFAULT_WIDTH;
  let destroyed = false;
  /** 一覧の代わりに出している文（なければ `null`）。 */
  let replaced: "missing" | "error" | null = null;
  /** フォーカスの行のパス。 */
  let focusPath: string | null = null;
  /** 今の文書の行のパス。 */
  let currentPath: string | null = null;
  /** フォルダごとに、最後に頼んだ読み込みの番号（古い返事を捨てる）。 */
  const loads = new Map<string, number>();
  let loadCount = 0;

  const applyWidth = (next: number) => {
    width = clampWidth(next);
    element.style.width = `${width}px`;
    separator.setAttribute("aria-valuenow", String(width));
  };
  const setWidth = (next: number) => {
    const before = width;
    applyWidth(next);
    if (width !== before) onWidthChange?.(width);
  };
  applyWidth(initialWidth ?? SIDEBAR_DEFAULT_WIDTH);

  const navigable = (rows: readonly TreeRow[]) => rows.filter((row) => row.kind !== "error");
  const indexOf = (rows: readonly TreeRow[], path: string | null) =>
    path === null ? -1 : rows.findIndex((row) => row.kind !== "error" && row.path === path);

  const rowId = (index: number) => `${uid}-row-${index}`;

  const createRow = (row: TreeRow, index: number): HTMLElement => {
    const el = document.createElement("div");
    el.style.top = `${index * ROW_HEIGHT}px`;
    el.style.paddingLeft = `${INDENT_BASE + (row.level - 1) * INDENT_STEP}px`;
    if (row.kind === "error") {
      // 三角の幅だけ空けて、ファイルの行の名前と揃える。
      el.style.paddingLeft = `${INDENT_BASE + (row.level - 1) * INDENT_STEP + INDENT_STEP}px`;
      el.className = "folder-row folder-row-error";
      el.textContent = CANNOT_OPEN_ROW;
      return el;
    }
    el.className = "folder-row";
    el.id = rowId(index);
    el.dataset.path = row.path;
    el.dataset.kind = row.kind;
    el.setAttribute("role", "treeitem");
    el.setAttribute("aria-level", String(row.level));
    el.setAttribute("aria-selected", String(row.path === currentPath));
    if (row.kind === "folder") el.setAttribute("aria-expanded", String(row.expanded));
    el.toggleAttribute("data-current", row.path === currentPath);
    el.toggleAttribute("data-focused", row.path === focusPath);
    el.title = row.path;
    const twisty = document.createElement("span");
    twisty.className = "folder-row-twisty";
    twisty.setAttribute("aria-hidden", "true");
    if (row.kind === "folder") twisty.textContent = row.expanded ? EXPANDED_MARK : COLLAPSED_MARK;
    const name = document.createElement("span");
    name.className = "folder-row-name";
    name.textContent = row.name;
    el.append(twisty, name);
    // 押した行は、一覧にフォーカスが移る前にフォーカスの行にしておく。
    el.addEventListener("mousedown", () => {
      focusPath = row.path;
    });
    el.addEventListener("click", () => {
      focusPath = row.path;
      tree.focus({ preventScroll: true });
      activate(row);
    });
    return el;
  };

  /** 見えている範囲の行だけを描く。 */
  const render = () => {
    if (destroyed) return;
    tree.hidden = replaced !== null;
    message.hidden = replaced === null;
    message.textContent = replaced === "missing" ? MISSING_FOLDER_MESSAGE : CANNOT_OPEN_ROW;
    const rows = model.rows();
    spacer.style.height = `${rows.length * ROW_HEIGHT}px`;
    const height = tree.clientHeight || FALLBACK_VISIBLE_ROWS * ROW_HEIGHT;
    const first = Math.max(0, Math.floor(tree.scrollTop / ROW_HEIGHT) - OVERSCAN);
    const last = Math.min(
      rows.length,
      Math.ceil((tree.scrollTop + height) / ROW_HEIGHT) + OVERSCAN,
    );
    const elements: HTMLElement[] = [];
    for (let index = first; index < last; index += 1) elements.push(createRow(rows[index], index));
    spacer.replaceChildren(...elements);
    const focused = indexOf(rows, focusPath);
    if (focused >= first && focused < last)
      tree.setAttribute("aria-activedescendant", rowId(focused));
    else tree.removeAttribute("aria-activedescendant");
  };
  tree.addEventListener("scroll", render);

  /** 描いている行のフォーカスの印だけを合わせる（行を作り直さない）。 */
  const paint = () => {
    let active: string | null = null;
    for (const el of spacer.querySelectorAll<HTMLElement>('[role="treeitem"]')) {
      const focused = el.dataset.path === focusPath;
      el.toggleAttribute("data-focused", focused);
      if (focused) active = el.id;
    }
    if (active) tree.setAttribute("aria-activedescendant", active);
    else tree.removeAttribute("aria-activedescendant");
  };

  /** 行 `index` が見える位置まで一覧をスクロールする。 */
  const scrollToIndex = (index: number) => {
    if (index < 0) return;
    const top = index * ROW_HEIGHT;
    const height = tree.clientHeight;
    if (top < tree.scrollTop) tree.scrollTop = top;
    else if (height > 0 && top + ROW_HEIGHT > tree.scrollTop + height)
      tree.scrollTop = top + ROW_HEIGHT - height;
  };

  /** 最後に本体に知らせた見えている開いたフォルダ（`\n` でつないだもの）。 */
  let reported: string | null = null;
  const reportWatch = () => {
    if (destroyed) return;
    const dirs = model.visibleExpanded();
    reported = dirs.join("\n");
    backend
      .watch(dirs)
      .catch((error: unknown) => console.error("フォルダの監視を本体に頼めません", error));
  };

  /**
   * 消えたフォーカスの行の代わりに、同じ階層の次の行・前の行・親の行の順に、残っている行へ移す。
   */
  const keepFocus = (before: readonly TreeRow[]) => {
    if (focusPath === null) return;
    const rows = model.rows();
    if (indexOf(rows, focusPath) >= 0) return;
    const at = indexOf(before, focusPath);
    if (at < 0) {
      focusPath = null;
      return;
    }
    const lost = before[at];
    const exists = (path: string) => indexOf(rows, path) >= 0;
    const siblings = before.filter(
      (row) => row.kind !== "error" && row.parent === lost.parent && row.level === lost.level,
    );
    const position = siblings.indexOf(lost);
    const next = siblings.slice(position + 1).find((row) => exists(row.path));
    const previous = siblings
      .slice(0, position)
      .reverse()
      .find((row) => exists(row.path));
    focusPath =
      next?.path ??
      previous?.path ??
      (lost.parent !== model.root && exists(lost.parent) ? lost.parent : null);
  };

  /** フォルダ `path` の中身を読み直す。 */
  const load = async (path: string) => {
    loadCount += 1;
    const ticket = loadCount;
    loads.set(path, ticket);
    const before = model.rows();
    try {
      const entries = await backend.list(path);
      if (destroyed || loads.get(path) !== ticket) return;
      model.setEntries(path, entries);
      if (path === model.root) replaced = null;
    } catch (error) {
      if (destroyed || loads.get(path) !== ticket) return;
      if (path === model.root) {
        replaced = isFolderListError(error) && error.notFound ? "missing" : "error";
      } else {
        model.setError(path);
      }
    }
    keepFocus(before);
  };

  const setExpanded = async (path: string, expanded: boolean) => {
    model.setExpanded(path, expanded);
    render();
    reportWatch();
    // 開くたびに中身を読む（閉じている間は監視しないため）。
    if (expanded) {
      await load(path);
      render();
    }
  };

  const activate = (row: TreeRow) => {
    if (row.kind === "error") return;
    if (row.kind === "folder") {
      void setExpanded(row.path, !row.expanded);
      return;
    }
    paint();
    backend
      .openFile(row.path)
      .catch((error: unknown) => console.error(`${row.path} を開けません`, error));
  };

  const moveFocus = (path: string) => {
    focusPath = path;
    scrollToIndex(indexOf(model.rows(), path));
    render();
  };

  tree.addEventListener("focus", () => {
    const rows = model.rows();
    if (indexOf(rows, focusPath) < 0) {
      const candidates = navigable(rows);
      focusPath =
        (indexOf(rows, currentPath) >= 0 ? currentPath : null) ?? candidates[0]?.path ?? null;
      scrollToIndex(indexOf(rows, focusPath));
    }
    paint();
  });

  tree.addEventListener("keydown", (event) => {
    const rows = navigable(model.rows());
    if (rows.length === 0) return;
    const at = rows.findIndex((row) => row.path === focusPath);
    const row = at >= 0 ? rows[at] : null;
    let handled = true;
    if (event.key === "ArrowDown" && event.metaKey) {
      if (row) activate(row);
    } else if (event.key === "ArrowDown") {
      moveFocus(rows[at < 0 ? 0 : Math.min(rows.length - 1, at + 1)].path);
    } else if (event.key === "ArrowUp") {
      moveFocus(rows[at < 0 ? 0 : Math.max(0, at - 1)].path);
    } else if (event.key === "Home") {
      moveFocus(rows[0].path);
    } else if (event.key === "End") {
      moveFocus(rows[rows.length - 1].path);
    } else if (event.key === "ArrowRight") {
      if (row?.kind === "folder" && !row.expanded) void setExpanded(row.path, true);
      else if (row?.kind === "folder") {
        const child = rows[at + 1];
        if (child && child.parent === row.path) moveFocus(child.path);
      }
    } else if (event.key === "ArrowLeft") {
      if (row?.kind === "folder" && row.expanded) void setExpanded(row.path, false);
      else if (row && row.parent !== model.root) moveFocus(row.parent);
    } else if (event.key === "Enter") {
      if (row) activate(row);
    } else {
      handled = false;
    }
    if (handled) {
      event.preventDefault();
      event.stopPropagation();
    }
  });

  // 境目のドラッグと ←・→。
  let dragging = false;
  separator.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    event.preventDefault();
    dragging = true;
    separator.setPointerCapture?.(event.pointerId);
  });
  separator.addEventListener("pointermove", (event) => {
    if (!dragging) return;
    setWidth(event.clientX - element.getBoundingClientRect().left);
  });
  const stopDrag = (event: PointerEvent) => {
    if (!dragging) return;
    dragging = false;
    separator.releasePointerCapture?.(event.pointerId);
  };
  separator.addEventListener("pointerup", stopDrag);
  separator.addEventListener("pointercancel", stopDrag);
  separator.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    setWidth(width + (event.key === "ArrowRight" ? SIDEBAR_KEY_STEP : -SIDEBAR_KEY_STEP));
  });

  let shownCurrent: string | null = null;
  const setCurrent = async (path: string | null, reveal: boolean) => {
    const paths = path === null ? null : pathsTo(model.root, path);
    currentPath = paths ? paths[paths.length - 1] : null;
    const changed = currentPath !== shownCurrent;
    shownCurrent = currentPath;
    if (!paths || !reveal) {
      render();
      return;
    }
    let opened = false;
    for (const ancestor of paths.slice(0, -1)) {
      if (model.isExpanded(ancestor)) continue;
      model.setExpanded(ancestor, true);
      opened = true;
      await load(ancestor);
      if (destroyed) return;
    }
    if (opened) reportWatch();
    if (opened || changed) scrollToIndex(indexOf(model.rows(), currentPath));
    render();
  };

  const refresh = async (paths: readonly string[]) => {
    const visible = new Set([model.root, ...model.visibleExpanded()]);
    const targets = paths.filter((path) => visible.has(path));
    if (targets.includes(model.root) && replaced === "missing") {
      // 同じパスにフォルダが戻ってきた。中のフォルダはすべて閉じた行から始める。
      model.reset();
      await load(model.root);
      reportWatch();
      if (currentPath && replaced === null) await setCurrent(currentPath, true);
      render();
      return;
    }
    const loaded = new Set(visible);
    await Promise.all(targets.map((path) => load(path)));
    // 読み直して見えるようになった開いたフォルダ（消えて戻ってきた開いた行など）は、前に読んだ中身が古いので読み直す。
    for (;;) {
      const appeared = model.visibleExpanded().filter((path) => !loaded.has(path));
      if (appeared.length === 0 || destroyed) break;
      for (const path of appeared) loaded.add(path);
      await Promise.all(appeared.map((path) => load(path)));
    }
    // 見えている開いたフォルダが変わったら（消えた・戻ってきた）、本体に知らせ直して監視をやめる・始める。
    if (model.visibleExpanded().join("\n") !== reported) reportWatch();
    render();
  };

  /** 開き直したウィンドウの開いた行を、浅いものから順に開く。今はない・読めないフォルダは閉じたままにする。 */
  const expandInitial = async () => {
    const targets = initialExpanded
      .map((path) => pathsTo(model.root, path))
      .filter((paths): paths is string[] => paths !== null && paths.length > 0)
      .sort((a, b) => a.length - b.length);
    for (const paths of targets) {
      const path = paths[paths.length - 1];
      // 親の行が開いていない（親がなかった）なら、その中は見えないので開かない。
      if (!paths.slice(0, -1).every((ancestor) => model.isExpanded(ancestor))) continue;
      if (model.isExpanded(path)) continue;
      try {
        const entries = await backend.list(path);
        if (destroyed) return;
        model.setExpanded(path, true);
        model.setEntries(path, entries);
      } catch {
        // 今はない・読めないフォルダの行は開かない。
      }
    }
  };

  const ready = load(model.root)
    .then(() => (replaced === null ? expandInitial() : undefined))
    .then(() => {
      render();
      reportWatch();
    });

  return {
    element,
    tree,
    separator,
    get width() {
      return width;
    },
    setWidth,
    get visible() {
      return !element.hidden;
    },
    setVisible(visible) {
      element.hidden = !visible;
      if (visible) render();
    },
    setCurrent,
    refresh,
    ready,
    destroy() {
      destroyed = true;
      element.remove();
    },
  };
}
