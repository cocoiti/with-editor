/** 帯の種類。色を変える。 */
export type BannerKind = "info" | "warning" | "error";

/**
 * 文書のウィンドウの枠（docs/spec/app.md の「ウィンドウ」）。上から「帯の欄」「エディタ」の順に並べ、
 * エディタの右に「右の欄」、最下段に「下端の欄」（高さ 24px）を置く。ほかの領域の部品は、ここに入れる。
 */
export interface DocumentLayout {
  readonly element: HTMLElement;
  /** 帯の欄。帯は {@link DocumentLayout.showBanner} で入れる。帯がないときは高さを取らない。 */
  readonly banners: HTMLElement;
  /** エディタを入れる欄。帯の欄・右の欄・下端の欄の残りの広さをすべて使う。 */
  readonly editor: HTMLElement;
  /** 右の欄（docs/spec/agent-edits.md の一覧など）。開いたときは隠している。 */
  readonly side: HTMLElement;
  /** 下端の欄。 */
  readonly statusBar: HTMLElement;
  /**
   * `id` の帯を出す。同じ `id` の帯があれば中身を入れ替える（並びの位置は変えない）。新しい帯は下に積む。
   * 出した帯の要素を返すので、ボタンなどを足せる。
   */
  showBanner(id: string, content: string | Node, kind?: BannerKind): HTMLElement;
  /** `id` の帯を消す。なければ何もしない。 */
  hideBanner(id: string): void;
  /** 右の欄を出す・隠す。 */
  setSideVisible(visible: boolean): void;
}

/** 文書のウィンドウの枠を作る。 */
export function createDocumentLayout(): DocumentLayout {
  const part = (className: string) => {
    const el = document.createElement("div");
    el.className = className;
    return el;
  };
  const element = part("document-window");
  const banners = part("document-banners");
  const editor = part("document-editor");
  const side = part("document-side");
  const statusBar = part("document-status");
  side.hidden = true;
  element.append(banners, editor, side, statusBar);

  const findBanner = (id: string) =>
    Array.from(banners.children).find(
      (el): el is HTMLElement => el instanceof HTMLElement && el.dataset.banner === id,
    );

  return {
    element,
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
    setSideVisible(visible) {
      side.hidden = !visible;
    },
  };
}
