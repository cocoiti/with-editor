import { type ChatBackend, type ChatPanelState, tauriChatBackend } from "./backend";
import { type Composer, createComposer } from "./composer";
import { createHistoryView, type HistoryView } from "./history";
import { t } from "../i18n";

/** MCP のセッションもイベントの流れの接続もないときに出す帯。 */
export const NO_AGENT_MESSAGE = t("chat.noAgent");
/** 欄の見出しと、欄全体（`complementary`）の読み上げの名前。 */
export const PANEL_LABEL = t("chat.panel");
/** 見出しの行の右端の隠すボタンの読み上げの名前とツールチップ。 */
export const HIDE_LABEL = t("chat.hide");
/** 左端の境目の読み上げの名前。 */
export const SEPARATOR_LABEL = t("chat.separator");

/** 欄の幅の下限・上限・既定値（px。docs/spec/chat.md の「幅」。本体の `CHAT_PANEL_*_WIDTH`）。 */
export const CHAT_PANEL_MIN_WIDTH = 280;
export const CHAT_PANEL_MAX_WIDTH = 640;
export const CHAT_PANEL_DEFAULT_WIDTH = 360;
/** 境目にフォーカスがあるときの ←・→ で変える幅（px）。 */
export const CHAT_PANEL_KEY_STEP = 10;
/** 欄の左に残す幅の下限（px）。これを下回るときは欄を狭めて出す。 */
export const CHAT_PANEL_EDITOR_MIN_WIDTH = 320;

/** 設定ファイルの既定値（隠す・360px）。 */
export const DEFAULT_CHAT_PANEL: ChatPanelState = {
  open: false,
  width: CHAT_PANEL_DEFAULT_WIDTH,
};

/** 覚える幅を下限・上限に収めた整数にする。 */
export function clampChatPanelWidth(width: number): number {
  if (!Number.isFinite(width)) return CHAT_PANEL_DEFAULT_WIDTH;
  return Math.min(CHAT_PANEL_MAX_WIDTH, Math.max(CHAT_PANEL_MIN_WIDTH, Math.round(width)));
}

/**
 * 出す幅: 覚えている幅 `width` と、ウィンドウの幅 `windowWidth` から欄の左に残す 320px を引いた値の小さい方。ただし
 * 280px より狭くはしない（docs/spec/chat.md の「幅」）。
 */
export function shownChatPanelWidth(width: number, windowWidth: number): number {
  return Math.max(CHAT_PANEL_MIN_WIDTH, Math.min(width, windowWidth - CHAT_PANEL_EDITOR_MIN_WIDTH));
}

export interface ChatPanelOptions {
  backend?: ChatBackend;
  /** 開いたときの出す・隠すと幅（開き直したウィンドウは記録、ほかは設定ファイルの値）。 */
  initial: ChatPanelState;
  /**
   * 欄 `element` を、出す幅 `width`（px）で文書のウィンドウの枠に入れる。`width` が `null` なら外す。出している間に
   * 出す幅が変わったときも呼ぶ（知らせをエディタの上に重ねるため）。
   */
  setVisible(element: HTMLElement, width: number | null): void;
  /** 欄を出した・隠した・幅を変え終えた（ドラッグを放した・←・→ を押した）ときに呼ばれる。 */
  onChange(state: ChatPanelState): void;
  /** フォーカスが欄の中にあるときに隠したら、エディタ（表・プレビューの欄・ウィンドウ）にフォーカスを戻す。 */
  restoreFocus(): void;
  /** ウィンドウの今の幅（単体テストで差し替える）。 */
  windowWidth?: () => number;
}

export interface ChatPanel {
  /** 欄全体（`complementary`）。隠している間は枠から外す。 */
  readonly element: HTMLElement;
  /** 左端の境目（`separator`）。 */
  readonly separator: HTMLElement;
  /** 見出しの行の隠すボタン。 */
  readonly hideButton: HTMLButtonElement;
  readonly banner: HTMLElement;
  readonly history: HistoryView;
  readonly composer: Composer;
  /** 出しているか。 */
  readonly open: boolean;
  /** 覚えている幅（px）。 */
  readonly width: number;
  /** 今の出す・隠すと覚えている幅（ウィンドウの記録に書く）。 */
  readonly state: ChatPanelState;
  /** 最初に出したときに履歴・接続の数を読み終えたら解決する。まだ出していなければ、出して読み終えるまで待つ。 */
  readonly loaded: Promise<void>;
  /** 出す。`focus` が真なら送る欄にフォーカスを置く。 */
  show(options?: { focus?: boolean }): void;
  /** 隠す。フォーカスが欄の中にあったら、エディタにフォーカスを戻す。 */
  hide(): void;
  /** メニューの「チャット」（Ctrl+Cmd+I）: 隠れていれば出して送る欄にフォーカスを置き、出ていれば隠す。 */
  toggle(): void;
  /** フォーカスが送る欄にあるか（メニューの「取り消す」「やり直す」を送る欄に効かせる）。 */
  composerFocused(): boolean;
  destroy(): void;
}

/**
 * 文書のウィンドウの右端のチャットの欄（docs/spec/chat.md の「チャットの欄」）。上端の見出しの行（`チャット` と隠す
 * ボタン）の下に、帯・履歴・送る欄を並べ、左端に幅を変える境目を置く。履歴と帯は、最初に出したときに本体から
 * 読み始め（知らせを受け取り始めてから読む）、そのあとは隠している間も知らせで出し直す。送る欄の打ちかけの文字は
 * 欄が持ち、隠して出し直しても残す（ディスクにも本体にも書かない）。
 */
export function createChatPanel({
  backend = tauriChatBackend,
  initial,
  setVisible,
  onChange,
  restoreFocus,
  windowWidth = () => window.innerWidth,
}: ChatPanelOptions): ChatPanel {
  const element = document.createElement("aside");
  element.className = "chat-panel";
  element.setAttribute("role", "complementary");
  element.setAttribute("aria-label", PANEL_LABEL);

  const separator = document.createElement("div");
  separator.className = "chat-panel-separator";
  separator.setAttribute("role", "separator");
  separator.setAttribute("aria-orientation", "vertical");
  separator.setAttribute("aria-label", SEPARATOR_LABEL);
  separator.setAttribute("aria-valuemin", String(CHAT_PANEL_MIN_WIDTH));
  separator.setAttribute("aria-valuemax", String(CHAT_PANEL_MAX_WIDTH));
  separator.tabIndex = 0;

  const body = document.createElement("div");
  body.className = "chat-panel-body";
  const header = document.createElement("div");
  header.className = "chat-panel-header";
  const title = document.createElement("span");
  title.className = "chat-panel-title";
  title.textContent = PANEL_LABEL;
  const hideButton = document.createElement("button");
  hideButton.type = "button";
  hideButton.className = "chat-panel-hide";
  hideButton.textContent = "×";
  hideButton.setAttribute("aria-label", HIDE_LABEL);
  hideButton.title = HIDE_LABEL;
  header.append(title, hideButton);

  const banner = document.createElement("p");
  banner.className = "chat-banner";
  banner.setAttribute("role", "status");
  banner.textContent = NO_AGENT_MESSAGE;
  banner.hidden = true;

  const history = createHistoryView();
  const composer = createComposer({
    send: (text) => backend.send(text),
    onSent: (message) => history.add(message, { own: true }),
  });
  body.append(header, banner, history.element, composer.element);
  element.append(separator, body);

  let open = false;
  let width = clampChatPanelWidth(initial.width);
  let destroyed = false;
  const stops: (() => void)[] = [];

  /** 出す幅を、覚えている幅とウィンドウの幅に合わせる。 */
  const applyWidth = () => {
    const shown = shownChatPanelWidth(width, windowWidth());
    element.style.width = `${shown}px`;
    separator.setAttribute("aria-valuenow", String(shown));
    if (open) setVisible(element, shown);
  };
  applyWidth();
  const onResize = () => applyWidth();
  window.addEventListener("resize", onResize);

  const state = (): ChatPanelState => ({ open, width });
  const changed = () => {
    if (!destroyed) onChange(state());
  };

  // 数を取り直すたびに番号を振り、古い応答で新しい状態を上書きしない。
  let presenceRequest = 0;
  const refreshPresence = async () => {
    const request = ++presenceRequest;
    const { sessions, connections } = await backend.presence();
    if (request === presenceRequest) banner.hidden = sessions + connections > 0;
  };

  /** 本体の知らせを受け取り始めてから、履歴と接続の数を読む（読み始めてから届いた知らせを落とさない）。 */
  let loading: Promise<void> | null = null;
  let resolveLoaded!: () => void;
  const loaded = new Promise<void>((resolve) => (resolveLoaded = resolve));
  const load = () => {
    loading ??= (async () => {
      const subscriptions = await Promise.all([
        backend.onMessageAdded((message) =>
          history.add(message, { own: message.author.kind === "human" }),
        ),
        backend.onMessageReceived(({ messageId, receivedAt }) =>
          history.received(messageId, receivedAt),
        ),
        backend.onPresenceChanged(() => void refreshPresence().catch(() => {})),
      ]);
      if (destroyed) subscriptions.forEach((stop) => stop());
      else stops.push(...subscriptions);
      const [messages] = await Promise.all([backend.messages(), refreshPresence()]);
      // 送る欄の文字には触れない（読んでいる間に人が打ち始めていても、その文字を上書きしない）。
      for (const message of messages) history.add(message);
      history.scrollToBottom();
    })()
      .catch((error: unknown) => console.error("チャットの履歴を本体から読めません", error))
      .finally(resolveLoaded);
    return loading;
  };

  const show = ({ focus = true } = {}) => {
    if (destroyed) return;
    if (!open) {
      open = true;
      applyWidth();
      // 出したときは一番下までスクロールする（読み終えたときも）。
      history.scrollToBottom();
      void load();
      changed();
    }
    if (focus) composer.focus();
  };

  const hide = () => {
    if (destroyed || !open) return;
    const hadFocus = element.contains(document.activeElement);
    open = false;
    setVisible(element, null);
    if (hadFocus) restoreFocus();
    changed();
  };

  hideButton.addEventListener("click", () => hide());

  /** 覚える幅を `next` にする。変わったら `true`。 */
  const setWidth = (next: number) => {
    const before = width;
    width = clampChatPanelWidth(next);
    applyWidth();
    return width !== before;
  };

  // 境目のドラッグ（左に動かすと広がる）と ←（広げる）・→（狭める）。
  let drag: { x: number; width: number; moved: boolean } | null = null;
  separator.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    event.preventDefault();
    drag = { x: event.clientX, width: shownChatPanelWidth(width, windowWidth()), moved: false };
    separator.setPointerCapture?.(event.pointerId);
  });
  separator.addEventListener("pointermove", (event) => {
    if (!drag) return;
    if (setWidth(drag.width + drag.x - event.clientX)) drag.moved = true;
  });
  const stopDrag = (event: PointerEvent) => {
    if (!drag) return;
    const moved = drag.moved;
    drag = null;
    separator.releasePointerCapture?.(event.pointerId);
    if (moved) changed();
  };
  separator.addEventListener("pointerup", stopDrag);
  separator.addEventListener("pointercancel", stopDrag);
  separator.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const step = event.key === "ArrowLeft" ? CHAT_PANEL_KEY_STEP : -CHAT_PANEL_KEY_STEP;
    if (setWidth(width + step)) changed();
  });

  if (initial.open) {
    open = true;
    applyWidth();
    void load();
  }

  return {
    element,
    separator,
    hideButton,
    banner,
    history,
    composer,
    get open() {
      return open;
    },
    get width() {
      return width;
    },
    get state() {
      return state();
    },
    loaded,
    show,
    hide,
    toggle() {
      if (open) hide();
      else show();
    },
    composerFocused: () => document.activeElement === composer.field,
    destroy() {
      destroyed = true;
      window.removeEventListener("resize", onResize);
      stops.splice(0).forEach((stop) => stop());
    },
  };
}
