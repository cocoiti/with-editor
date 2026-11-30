import { t } from "../i18n";
/**
 * 下端の欄の文字コードの要素（docs/spec/app.md の「ウィンドウ」）と、文字コードを指定して開き直す一覧
 * （docs/spec/files.md の「文字コード」の「開き直す」）。
 *
 * 要素は `button` で、押すと要素の上にポップアップのメニュー（WAI-ARIA の menu。項目は `menuitemradio`）を出す。
 * 選んだ文字コードは {@link EncodingStatusOptions.onChoose} で本体に頼み、確かめ・読み直し・知らせは本体が決める。
 * 選ばずに閉じたら（Esc・ほかの場所を押す）何もしない。一覧の順と ✓ の付け方は本体のメニューの
 * 「文字コードを指定して開き直す」（crates/with-editor-core/src/reopen.rs の `choices`）と同じにする。
 */

/** 本体が文書を開き直したことを知らせるイベント（src-tauri/src/reopen.rs）。中身は `{ documentId, displayName }`。 */
export const DOCUMENT_REOPENED = "document-reopened";

/** 開き直したときの知らせを出す長さ（外部の変更の知らせと同じ）。 */
export const REOPENED_NOTICE_MS = 3000;

/** 開き直したときの知らせ。`displayName` は開き直したあとの表示の名前。 */
export const reopenedMessage = (displayName: string) =>
  t("encoding.reopened", { name: displayName });

/** 開き直す一覧の文字コードの名前。この順に並べ、`windows-1252` の前に区切りを置く。 */
export const REOPEN_ENCODINGS = [
  "UTF-8",
  "UTF-16 LE",
  "UTF-16 BE",
  "Shift_JIS",
  "EUC-JP",
  "ISO-2022-JP",
  "windows-1252",
  "GBK",
  "Big5",
  "EUC-KR",
] as const;

/** 前に区切りを置く項目。 */
export const REOPEN_SEPARATOR_BEFORE = "windows-1252";

/** BOM のある文字コード。 */
const BOM_ENCODINGS = new Set(["UTF-8", "UTF-16 LE", "UTF-16 BE"]);

/** 表示の名前（docs/spec/files.md の用語）。BOM 付きなら名前に `（BOM 付き）` を続ける。 */
export function displayName(encoding: string, bom: boolean): string {
  return bom && BOM_ENCODINGS.has(encoding) ? t("encoding.withBom", { name: encoding }) : encoding;
}

/** 要素のツールチップ。 */
export const ENCODING_TOOLTIP = t("encoding.reopenWith");

/** 要素の読み上げの名前。 */
export const encodingLabel = (display: string) => t("encoding.statusLabel", { name: display });

/** ポップアップのメニューの読み上げの名前。 */
const MENU_LABEL = ENCODING_TOOLTIP;

export interface EncodingStatusOptions {
  /** 一覧で文字コード（名前）を選んだとき。 */
  onChoose(encoding: string): void;
}

/** 下端の欄の文字コードの要素。 */
export interface EncodingStatus {
  /** 要素（`button`）。下端の欄の右端に置く。 */
  readonly element: HTMLButtonElement;
  /** ポップアップのメニュー。出していなければ `null`。 */
  readonly menu: HTMLElement | null;
  /** 文書の文字コードを出し直す（タブを切り替えたとき・開き直したとき）。 */
  set(encoding: string, bom: boolean): void;
  /** 押せるか（`ファイルが見つかりません` の帯が出ている文書では押せない）。表示の名前は出したまま。 */
  setEnabled(enabled: boolean): void;
  /** ポップアップを出していれば閉じる。 */
  close(): void;
  destroy(): void;
}

/** 下端の欄の文字コードの要素を作る。 */
export function createEncodingStatus({ onChoose }: EncodingStatusOptions): EncodingStatus {
  const element = document.createElement("button");
  element.type = "button";
  element.className = "encoding-status";
  element.title = ENCODING_TOOLTIP;
  element.setAttribute("aria-haspopup", "menu");
  element.setAttribute("aria-expanded", "false");
  let encoding = "UTF-8";
  let enabled = true;
  let menu: HTMLElement | null = null;

  const render = (bom: boolean) => {
    const display = displayName(encoding, bom);
    element.textContent = display;
    element.setAttribute("aria-label", encodingLabel(display));
  };
  render(false);

  const items = () =>
    menu ? Array.from(menu.querySelectorAll<HTMLElement>('[role="menuitemradio"]')) : [];

  const focusItem = (index: number) => {
    const list = items();
    if (list.length === 0) return;
    const next = list[(index + list.length) % list.length];
    for (const item of list) item.tabIndex = item === next ? 0 : -1;
    next.focus();
  };

  const onOutside = (event: Event) => {
    if (!menu) return;
    const target = event.target as Node | null;
    if (target && (menu.contains(target) || element.contains(target))) return;
    close(false);
  };

  function close(restoreFocus: boolean) {
    if (!menu) return;
    menu.remove();
    menu = null;
    element.setAttribute("aria-expanded", "false");
    document.removeEventListener("pointerdown", onOutside, true);
    if (restoreFocus) element.focus();
  }

  const choose = (name: string) => {
    close(true);
    onChoose(name);
  };

  const open = () => {
    if (menu || !enabled) return;
    const popup = document.createElement("div");
    popup.className = "encoding-menu";
    popup.setAttribute("role", "menu");
    popup.setAttribute("aria-label", MENU_LABEL);
    for (const name of REOPEN_ENCODINGS) {
      if (name === REOPEN_SEPARATOR_BEFORE) {
        const separator = document.createElement("div");
        separator.className = "encoding-menu-separator";
        separator.setAttribute("role", "separator");
        popup.append(separator);
      }
      const checked = name === encoding;
      const item = document.createElement("div");
      item.className = "encoding-menu-item";
      item.setAttribute("role", "menuitemradio");
      item.setAttribute("aria-checked", String(checked));
      item.dataset.encoding = name;
      item.tabIndex = -1;
      const mark = document.createElement("span");
      mark.className = "encoding-menu-check";
      mark.setAttribute("aria-hidden", "true");
      mark.textContent = checked ? "✓" : "";
      const label = document.createElement("span");
      label.textContent = name;
      item.append(mark, label);
      item.addEventListener("click", () => choose(name));
      popup.append(item);
    }
    popup.addEventListener("keydown", (event) => {
      const list = items();
      const index = list.indexOf(document.activeElement as HTMLElement);
      switch (event.key) {
        case "ArrowDown":
          focusItem(index + 1);
          break;
        case "ArrowUp":
          focusItem(index < 0 ? list.length - 1 : index - 1);
          break;
        case "Home":
          focusItem(0);
          break;
        case "End":
          focusItem(list.length - 1);
          break;
        case "Enter":
        case " ": {
          const name = list[index]?.dataset.encoding;
          if (name) choose(name);
          break;
        }
        case "Escape":
        case "Tab":
          close(true);
          break;
        default:
          return;
      }
      event.preventDefault();
      event.stopPropagation();
    });
    // 要素の上に、右端をそろえて出す（要素は下端の欄の右端にある）。下端の欄は中身を切るので、外に置く。
    const rect = element.getBoundingClientRect();
    const view = document.documentElement;
    popup.style.bottom = `${Math.max(0, view.clientHeight - rect.top + 4)}px`;
    popup.style.right = `${Math.max(0, view.clientWidth - rect.right)}px`;
    document.body.append(popup);
    menu = popup;
    element.setAttribute("aria-expanded", "true");
    document.addEventListener("pointerdown", onOutside, true);
    // 今の文字コードの項目に、なければ先頭にフォーカスを置く。
    const list = items();
    const current = list.findIndex((item) => item.dataset.encoding === encoding);
    focusItem(current < 0 ? 0 : current);
  };

  element.addEventListener("click", () => {
    if (menu) close(true);
    else open();
  });
  element.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    open();
  });

  return {
    element,
    get menu() {
      return menu;
    },
    set(next, bom) {
      encoding = next;
      render(bom);
    },
    setEnabled(next) {
      enabled = next;
      element.setAttribute("aria-disabled", String(!next));
      if (!next) close(false);
    },
    close: () => close(false),
    destroy() {
      close(false);
      element.remove();
    },
  };
}
