import { t } from "../i18n";
/** 帯の種類。色を変える。 */
export type BannerKind = "info" | "warning" | "error";

/** 右の欄に出す中身（docs/spec/app.md の「ウィンドウ」）。 */
export type SideMode = "agent-edits" | "comments";

/** 右の欄の上端の切り替えの項目（中身, 名前）。この順に並べる。 */
export const SIDE_MODES: readonly (readonly [SideMode, string])[] = [
  ["agent-edits", t("document.side.agentEdits")],
  ["comments", t("document.side.comments")],
];

/** タブが 0 個のフォルダのウィンドウで、エディタの場所の中央に出す文（docs/spec/folders.md の「フォルダのウィンドウ」）。 */
export const EMPTY_FOLDER_MESSAGE = t("folders.emptyWindow");

/** 右の欄の切り替えの読み上げの名前。 */
export const SIDE_SWITCHER_LABEL = t("document.side.switcher");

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
  /** 右の欄の「エージェントの編集」（docs/spec/agent-edits.md の一覧）に入れる中身。 */
  readonly side: HTMLElement;
  /** 右の欄の「コメント」（docs/spec/comments.md の「右の欄のコメント」）に入れる中身。 */
  readonly comments: HTMLElement;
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
  /**
   * 右の欄。上端に切り替え（{@link DocumentLayout.switcher}）、その下に選んだ方の中身（{@link DocumentLayout.sideContent}）
   * を置く。開いたときは隠している。出す・隠すと、どちらを出すかはウィンドウごとで、タブを切り替えても変えない。
   */
  readonly side: HTMLElement;
  /** 右の欄の上端の「エージェントの編集」「コメント」の切り替え（`tablist`）。 */
  readonly switcher: HTMLElement;
  /** 右の欄の中身を入れる欄。選んでいるタブの「エージェントの編集」「コメント」の中身を入れ、選んでいない方は隠す。 */
  readonly sideContent: HTMLElement;
  /** 右の欄に出している中身。開いたときは「エージェントの編集」。 */
  readonly sideMode: SideMode;
  /** 下端の欄。 */
  readonly statusBar: HTMLElement;
  /** 今入れているタブの部品。まだなければ `null`。 */
  readonly current: TabParts | null;
  /** 選んでいるタブの部品を入れる（前のタブの部品は外す）。 */
  showTab(parts: TabParts): void;
  /**
   * タブが 0 個（フォルダのウィンドウだけ）: 前のタブの部品を外し、エディタの場所に {@link EMPTY_FOLDER_MESSAGE} を出す。
   * 帯の欄は高さを取らず、右の欄と下端の欄の中身は出さない。
   */
  showEmpty(): void;
  /**
   * 下端の欄に通知の一覧のボタン（docs/spec/app.md の「通知」の「通知の一覧」。ウィンドウのもの）を置く。
   * タブの部品を入れているときは接続中のエージェントと行と列の要素の間に、タブが 0 個のときは下端の欄の右端に置く。
   */
  setNoticeButton(element: HTMLElement): void;
  /** フォルダのウィンドウ: ウィンドウの左端（上端から下端の欄の上まで）にサイドバー `element` を置く。 */
  setSidebar(element: HTMLElement): void;
  /**
   * ウィンドウの右端（上端から下端の欄の上まで）にチャットの欄 `element` を置く（`visible` が真）・外す
   * （docs/spec/chat.md の「置き場所」）。並びは「…・右の欄・チャットの欄・下端の欄」。
   */
  setChatPanel(element: HTMLElement, visible: boolean): void;
  /** 右の欄を出す・隠す。出すときは、隠す前に出していた方を出す。 */
  setSideVisible(visible: boolean): void;
  /** 右の欄の中身を `mode` に切り替える（出す・隠すは変えない）。 */
  setSideMode(mode: SideMode): void;
  /** 右の欄を `mode` にして出す。 */
  showSide(mode: SideMode): void;
  /**
   * メニューの「エージェントの編集」「コメント」: 隠れていれば `mode` にして出し、ほかの方を出していれば隠さずに
   * `mode` に切り替え、`mode` を出していれば隠す。
   */
  toggleSide(mode: SideMode): void;
  /** 右の欄を出す・隠す・切り替えるたびに `listener` を呼ぶ（ウィンドウの記録に書く）。 */
  onSideChange(listener: () => void): void;
  /**
   * ファイルをドラッグしてウィンドウの上に入れている間（`active`）、エディタの場所（タブの列の下から下端の欄の上まで。
   * サイドバーと右の欄を除き、プレビューの欄を含む）の内側にドロップの枠を出す。偽なら消す（docs/spec/files.md の
   * 「ドロップの印」）。
   */
  setDropTarget(active: boolean): void;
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
  side.setAttribute("role", "tabpanel");
  side.setAttribute("aria-label", SIDE_MODES[0][1]);
  const comments = part("document-side-comments");
  comments.setAttribute("role", "tabpanel");
  comments.setAttribute("aria-label", SIDE_MODES[1][1]);
  const statusBar = part("document-status-content");

  const findBanner = (id: string) =>
    Array.from(banners.children).find(
      (el): el is HTMLElement => el instanceof HTMLElement && el.dataset.banner === id,
    );

  return {
    banners,
    editor,
    side,
    comments,
    statusBar,
    showBanner(id, content, kind = "warning") {
      let banner = findBanner(id);
      if (!banner) {
        banner = document.createElement("div");
        banner.className = "banner";
        banner.dataset.banner = id;
        // 帯は消えずに残る通知なので、出たとき・文が変わったときに読み上げさせる（docs/spec/app.md の「ウィンドウ」）。
        banner.setAttribute("role", "alert");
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
  const switcher = part("document-side-switcher");
  switcher.setAttribute("role", "tablist");
  switcher.setAttribute("aria-label", SIDE_SWITCHER_LABEL);
  const sideContent = part("document-side-body");
  side.append(switcher, sideContent);
  // ドロップの枠。エディタの場所に重ね、押す・ドラッグを邪魔しない（style.css の .document-drop-frame）。
  const dropFrame = part("document-drop-frame");
  dropFrame.setAttribute("aria-hidden", "true");
  element.append(tabBar, statusBar, dropFrame);
  /**
   * 右の欄を出す・隠す。隠している間は文書から外す（切り替えの `tablist` がタブの列と並んで文書に残らないように。
   * 中身の部品は持ったままなので、出し直すと元の状態で戻る）。並びは「…・エディタ・右の欄・下端の欄」。
   */
  /** 出しているチャットの欄（隠していれば `null`）。 */
  let chatPanel: HTMLElement | null = null;
  const setSideHidden = (hidden: boolean) => {
    side.hidden = hidden;
    if (hidden) side.remove();
    else if (side.parentElement !== element)
      (chatPanel?.parentElement === element ? chatPanel : statusBar).before(side);
  };
  setSideHidden(true);
  let current: TabParts | null = null;
  let mode: SideMode = "agent-edits";
  let noticeButton: HTMLElement | null = null;
  /** 通知の一覧のボタンを、今の下端の欄の中身に合わせて置き直す。 */
  const placeNoticeButton = () => {
    if (!noticeButton) return;
    if (current) {
      const cursor = current.statusBar.querySelector(".cursor-status");
      if (cursor && cursor.parentElement === current.statusBar)
        current.statusBar.insertBefore(noticeButton, cursor);
      else current.statusBar.append(noticeButton);
    } else statusBar.replaceChildren(noticeButton);
  };
  const sideListeners: (() => void)[] = [];
  const sideChanged = () => sideListeners.forEach((listener) => listener());
  const empty = part("document-editor document-empty");
  const emptyMessage = document.createElement("p");
  emptyMessage.className = "document-empty-message";
  emptyMessage.textContent = EMPTY_FOLDER_MESSAGE;
  empty.append(emptyMessage);

  const buttons = SIDE_MODES.map(([value, label]) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "document-side-tab";
    button.dataset.mode = value;
    button.setAttribute("role", "tab");
    button.textContent = label;
    button.addEventListener("click", () => setSideMode(value));
    switcher.append(button);
    return button;
  });
  // 切り替えの中は左右の矢印で選び直す（WAI-ARIA の tabs と同じ）。
  switcher.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const index = SIDE_MODES.findIndex(([value]) => value === mode);
    const step = event.key === "ArrowRight" ? 1 : SIDE_MODES.length - 1;
    const next = SIDE_MODES[(index + step) % SIDE_MODES.length][0];
    setSideMode(next);
    buttons.find((b) => b.dataset.mode === next)?.focus();
  });

  /** 切り替えの選んでいる方と、中身の出し分けを `mode` に合わせる。 */
  const applyMode = () => {
    for (const button of buttons) {
      const selected = button.dataset.mode === mode;
      button.setAttribute("aria-selected", String(selected));
      button.tabIndex = selected ? 0 : -1;
    }
    if (current) {
      current.side.hidden = mode !== "agent-edits";
      current.comments.hidden = mode !== "comments";
    }
  };
  function setSideMode(next: SideMode) {
    const changed = mode !== next;
    mode = next;
    applyMode();
    if (changed) sideChanged();
  }
  applyMode();

  return {
    element,
    tabBar,
    side,
    switcher,
    sideContent,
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
      empty.remove();
      delete element.dataset.empty;
      // 並びは「タブの列・帯の欄・エディタ・右の欄・下端の欄」。
      tabBar.after(parts.banners);
      parts.banners.after(parts.editor);
      sideContent.replaceChildren(parts.side, parts.comments);
      statusBar.replaceChildren(parts.statusBar);
      current = parts;
      placeNoticeButton();
      applyMode();
    },
    showEmpty() {
      if (current) {
        current.banners.remove();
        current.editor.remove();
      }
      current = null;
      sideContent.replaceChildren();
      statusBar.replaceChildren();
      placeNoticeButton();
      tabBar.after(empty);
      element.dataset.empty = "true";
    },
    setNoticeButton(button) {
      noticeButton = button;
      placeNoticeButton();
    },
    setSidebar(sidebar) {
      element.dataset.folder = "true";
      element.prepend(sidebar);
    },
    setChatPanel(panel, visible) {
      if (!visible) {
        panel.remove();
        if (chatPanel === panel) chatPanel = null;
        return;
      }
      chatPanel = panel;
      if (panel.parentElement !== element) statusBar.before(panel);
    },
    setSideVisible(visible) {
      setSideHidden(!visible);
      sideChanged();
    },
    get sideMode() {
      return mode;
    },
    setSideMode,
    showSide(next) {
      setSideMode(next);
      setSideHidden(false);
      sideChanged();
    },
    toggleSide(next) {
      if (!side.hidden && mode === next) {
        setSideHidden(true);
        sideChanged();
        return;
      }
      setSideMode(next);
      setSideHidden(false);
      sideChanged();
    },
    onSideChange(listener) {
      sideListeners.push(listener);
    },
    setDropTarget(active) {
      if (active) element.dataset.dropTarget = "true";
      else delete element.dataset.dropTarget;
    },
  };
}
