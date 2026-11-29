/** 帯の種類。色を変える。 */
export type BannerKind = "info" | "warning" | "error";

/**
 * 1 つのタブの文書の部品（docs/spec/app.md の「ウィンドウ」「タブ」）。帯の欄・エディタの欄と、右の欄・下端の欄に
 * 入れる中身をタブごとに持ち、選んでいるタブのものだけを文書のウィンドウの枠（{@link DocumentLayout}）に入れる。
 * 選んでいないタブの部品は枠から外したまま持つので、帯・検索の欄・カーソルなどはタブを切り替えても保たれる。
 */
export interface TabParts {
  /** 帯の欄。帯は {@link TabParts.showBanner} で入れる。帯がないときは高さを取らない。 */
  readonly banners: HTMLElement;
  /** エディタを入れる欄。タブの列・帯の欄・右の欄・下端の欄の残りの広さをすべて使う。 */
  readonly editor: HTMLElement;
  /** 右の欄（docs/spec/agent-edits.md の一覧など）に入れる中身。 */
  readonly side: HTMLElement;
  /** 下端の欄に入れる中身。 */
  readonly statusBar: HTMLElement;
  /**
   * `id` の帯を出す。同じ `id` の帯があれば中身を入れ替える（並びの位置は変えない）。新しい帯は下に積む。
   * 出した帯の要素を返すので、ボタンなどを足せる。
   */
  showBanner(id: string, content: string | Node, kind?: BannerKind): HTMLElement;
  /** `id` の帯を消す。なければ何もしない。 */
  hideBanner(id: string): void;
}

/**
 * 文書のウィンドウの枠（docs/spec/app.md の「ウィンドウ」）。上から「タブの列」（高さ 36px）「帯の欄」「エディタ」の
 * 順に並べ、エディタの右に「右の欄」、最下段に「下端の欄」（高さ 24px）を置く。帯の欄・エディタ・右の欄と下端の欄の
 * 中身は、選んでいるタブの部品（{@link TabParts}）を {@link DocumentLayout.showTab} で入れる。
 */
export interface DocumentLayout {
  readonly element: HTMLElement;
  /** タブの列を入れる欄。 */
  readonly tabBar: HTMLElement;
  /** 右の欄。開いたときは隠している。出す・隠すはウィンドウごとで、タブを切り替えても変えない。 */
  readonly side: HTMLElement;
  /** 下端の欄。 */
  readonly statusBar: HTMLElement;
  /** 今入れているタブの部品。まだなければ `null`。 */
  readonly current: TabParts | null;
  /** 選んでいるタブの部品を入れる（前のタブの部品は外す）。 */
  showTab(parts: TabParts): void;
  /** 右の欄を出す・隠す。 */
  setSideVisible(visible: boolean): void;
}

const part = (className: string) => {
  const el = document.createElement("div");
  el.className = className;
  return el;
};

/** 1 つのタブの文書の部品を作る。 */
export function createTabParts(): TabParts {
  const banners = part("document-banners");
  const editor = part("document-editor");
  const side = part("document-side-content");
  const statusBar = part("document-status-content");

  const findBanner = (id: string) =>
    Array.from(banners.children).find(
      (el): el is HTMLElement => el instanceof HTMLElement && el.dataset.banner === id,
    );

  return {
    banners,
    editor,
    side,
    statusBar,
    showBanner(id, content, kind = "warning") {
      let banner = findBanner(id);
      if (!banner) {
        banner = document.createElement("div");
        banner.className = "banner";
        banner.dataset.banner = id;
        banner.setAttribute("role", "status");
        banners.append(banner);
      }
      banner.dataset.kind = kind;
      banner.replaceChildren(content);
      return banner;
    },
    hideBanner(id) {
      findBanner(id)?.remove();
    },
  };
}

/** 文書のウィンドウの枠を作る。 */
export function createDocumentLayout(): DocumentLayout {
  const element = part("document-window");
  const tabBar = part("document-tab-bar");
  const side = part("document-side");
  const statusBar = part("document-status");
  side.hidden = true;
  element.append(tabBar, side, statusBar);
  let current: TabParts | null = null;

  return {
    element,
    tabBar,
    side,
    statusBar,
    get current() {
      return current;
    },
    showTab(parts) {
      if (current === parts) return;
      if (current) {
        current.banners.remove();
        current.editor.remove();
      }
      // 並びは「タブの列・帯の欄・エディタ・右の欄・下端の欄」。
      tabBar.after(parts.banners);
      parts.banners.after(parts.editor);
      side.replaceChildren(parts.side);
      statusBar.replaceChildren(parts.statusBar);
      current = parts;
    },
    setSideVisible(visible) {
      side.hidden = !visible;
    },
  };
}
