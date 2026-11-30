import { formatTime } from "../agent-edits/format";
import { t } from "../i18n";

/**
 * 知らせの一覧（docs/spec/app.md の「ウィンドウ」の「知らせ」の「知らせの一覧」）。文書のウィンドウごとに、そのウィンドウで
 * 出した知らせを新しい方から {@link NOTICE_LOG_LIMIT} 件まで覚え、下端の欄のボタンで浮かぶ枠に出す。一覧はアプリのメモリ
 * だけに持ち、ウィンドウを閉じたら捨てる。
 */

/** 覚える知らせの数。 */
export const NOTICE_LOG_LIMIT = 20;

/** ボタンの文字。 */
export const NOTICE_LOG_LABEL = t("document.noticeLog.label");

/** ボタンのツールチップ。 */
export const NOTICE_LOG_TOOLTIP = t("document.noticeLog.tooltip");

/** 枠の読み上げの名前。 */
export const NOTICE_LOG_DIALOG_LABEL = t("document.noticeLog.dialog");

/** 1 件もないときに枠に出す文。 */
export const NOTICE_LOG_EMPTY = t("document.noticeLog.empty");

/** 枠の幅（px）と、ウィンドウの右端からはみ出すときに空ける間（px）。 */
const PANEL_WIDTH = 320;
const PANEL_MARGIN = 8;

/** まだ見ていない知らせが `unseen` 件のときのボタンの文字。 */
export function noticeLogLabel(unseen: number): string {
  if (unseen <= 0) return NOTICE_LOG_LABEL;
  return t("document.noticeLog.labelCount", { count: unseen >= 100 ? "99+" : unseen });
}

/** 一覧の行の文。`fileName` はタブが 2 つ以上あったときの、その知らせの文書のタブの名前。 */
export function noticeLogRow(at: Date, message: string, fileName: string | null): string {
  return fileName === null
    ? `${formatTime(at)} ${message}`
    : `${formatTime(at)} ${fileName}: ${message}`;
}

export interface NoticeLog {
  /** 下端の欄に置くボタン。 */
  readonly button: HTMLButtonElement;
  /** 出している枠。出していなければ `null`。 */
  readonly panel: HTMLElement | null;
  /** 出した知らせを覚える。`fileName` は {@link noticeLogRow} と同じ。 */
  add(message: string, fileName: string | null): void;
  /** 枠を出していれば閉じる（フォーカスは動かさない）。 */
  close(): void;
  /**
   * `run` の間にフォーカスが枠の外に移っても閉じず、枠にフォーカスがあったなら枠に戻す（タブを切り替えても枠は閉じない
   * ため）。
   */
  hold(run: () => void): void;
  destroy(): void;
}

export interface NoticeLogOptions {
  /** 今の時刻（単体テストで差し替える）。 */
  now?: () => Date;
}

/** 文書のウィンドウの知らせの一覧を作る。 */
export function createNoticeLog({ now = () => new Date() }: NoticeLogOptions = {}): NoticeLog {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "notice-log-button";
  button.title = NOTICE_LOG_TOOLTIP;
  button.setAttribute("aria-haspopup", "dialog");
  button.setAttribute("aria-expanded", "false");
  /** 新しい順の行の文。 */
  const rows: string[] = [];
  let unseen = 0;
  let panel: HTMLElement | null = null;
  let list: HTMLElement | null = null;
  /** {@link NoticeLog.hold} の中か。 */
  let holding = false;

  const render = () => {
    button.textContent = noticeLogLabel(unseen);
  };
  render();

  const rowElement = (text: string) => {
    const item = document.createElement("li");
    item.className = "notice-log-item";
    item.setAttribute("role", "listitem");
    item.textContent = text;
    return item;
  };

  /** 枠の中身を今の一覧に合わせる。 */
  const fill = (popup: HTMLElement) => {
    if (rows.length === 0) {
      const empty = document.createElement("p");
      empty.className = "notice-log-empty";
      empty.textContent = NOTICE_LOG_EMPTY;
      popup.replaceChildren(empty);
      list = null;
      return;
    }
    const ul = document.createElement("ul");
    ul.className = "notice-log-list";
    ul.setAttribute("role", "list");
    ul.append(...rows.map(rowElement));
    popup.replaceChildren(ul);
    list = ul;
  };

  const onOutside = (event: Event) => {
    if (!panel) return;
    const target = event.target as Node | null;
    if (target && (panel.contains(target) || button.contains(target))) return;
    close(false);
  };

  function close(restoreFocus: boolean) {
    if (!panel) return;
    panel.remove();
    panel = null;
    list = null;
    button.setAttribute("aria-expanded", "false");
    document.removeEventListener("pointerdown", onOutside, true);
    if (restoreFocus) button.focus();
  }

  const open = () => {
    if (panel) return;
    const popup = document.createElement("div");
    popup.className = "notice-log-panel";
    popup.setAttribute("role", "dialog");
    popup.setAttribute("aria-label", NOTICE_LOG_DIALOG_LABEL);
    popup.tabIndex = -1;
    fill(popup);
    popup.addEventListener("keydown", (event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      close(true);
    });
    popup.addEventListener("focusout", (event) => {
      // ほかの要素にフォーカスが移ったら閉じる。押してフォーカスが外れただけのときは、押したほうの決まりに任せる。
      const next = event.relatedTarget as Node | null;
      if (holding || !next || popup.contains(next) || button.contains(next)) return;
      close(false);
    });
    // ボタンの上に出す。下端の欄は中身を切るので、外に置く。右端がはみ出すときはウィンドウの右端から 8px 内側にそろえる。
    const rect = button.getBoundingClientRect();
    const view = document.documentElement;
    const left = Math.min(rect.left, view.clientWidth - PANEL_MARGIN - PANEL_WIDTH);
    popup.style.left = `${Math.max(0, left)}px`;
    popup.style.bottom = `${Math.max(0, view.clientHeight - rect.top + 4)}px`;
    document.body.append(popup);
    panel = popup;
    unseen = 0;
    render();
    button.setAttribute("aria-expanded", "true");
    document.addEventListener("pointerdown", onOutside, true);
    popup.focus();
  };

  button.addEventListener("click", () => {
    if (panel) close(true);
    else open();
  });

  return {
    button,
    get panel() {
      return panel;
    },
    add(message, fileName) {
      const text = noticeLogRow(now(), message, fileName);
      rows.unshift(text);
      if (rows.length > NOTICE_LOG_LIMIT) rows.length = NOTICE_LOG_LIMIT;
      if (panel) {
        // 枠を開いている間に出た知らせは数えず、いちばん上に行を足す。
        if (list) {
          list.prepend(rowElement(text));
          while (list.children.length > NOTICE_LOG_LIMIT) list.lastElementChild?.remove();
        } else fill(panel);
        return;
      }
      unseen += 1;
      render();
    },
    close: () => close(false),
    hold(run) {
      const focused = panel !== null && panel.contains(document.activeElement);
      holding = true;
      try {
        run();
      } finally {
        holding = false;
      }
      if (focused) panel?.focus();
    },
    destroy() {
      close(false);
      button.remove();
    },
  };
}
