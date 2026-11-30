import type { TabInfo } from "./backend";
import { t } from "../i18n";

/** 未保存の印（タブの `×` の位置に出す。docs/spec/app.md の「タブの列」）。 */
export const DIRTY_MARK = "●";
/** 閉じるボタンの文字。 */
export const CLOSE_MARK = "×";
/** 同じ名前のタブの区別に、名前の後ろに足すフォルダの名前の区切り。 */
export const FOLDER_SEPARATOR = " — ";
/** 名称未設定の文書のタブのツールチップ（パスの代わり。docs/spec/files.md の「新しく作る」）。 */
export const UNTITLED_TOOLTIP = t("document.tab.untitledTooltip");
/** 読み上げの名前に足す、未保存のときの言葉。 */
export const UNSAVED_LABEL = t("document.tab.unsaved");
/** 読み上げの名前に足す、選んでいないタブの印があるときの言葉（docs/spec/agent-edits.md の「選んでいないタブの印」）。 */
export const AGENT_EDITED_LABEL = t("document.tab.agentEdited");
/** アプリの外の編集が最後のときの、選んでいないタブの印のツールチップ。 */
export const EXTERNAL_EDITED_TOOLTIP = t("document.tab.externalEdited");

/** 選んでいないタブの印（タブの名前の左の丸）。 */
export interface AgentEditMark {
  /** 丸の色（そのタブの文書で最後に編集したエージェントの色）。 */
  color: string;
  /** 丸にポインタを置いたときのツールチップ。 */
  tooltip: string;
}

/** 最後に入った編集から、選んでいないタブの印を作る。 */
export function agentEditMark(edit: {
  agentName: string;
  external: boolean;
  color: string;
}): AgentEditMark {
  return {
    color: edit.color,
    tooltip: edit.external
      ? EXTERNAL_EDITED_TOOLTIP
      : t("document.tab.agentEditedBy", { agent: edit.agentName }),
  };
}

/** パスのフォルダの名前を、近いものから順に返す（ファイル名は含めない）。 */
function folders(path: string): string[] {
  const parts = path.split("/").filter((part) => part !== "");
  parts.pop();
  return parts.reverse();
}

/**
 * 同じウィンドウのタブのパスから、それぞれの名前の後ろに足すフォルダの名前を決める（docs/spec/app.md の「タブの列」）。
 * 同じファイル名のタブがほかになければ空。あれば親フォルダの名前を、それも同じなら違いが出るまで上のフォルダの名前を
 * `/` でつないだもの（例 `x/notes`）。名称未設定の文書（パスが `null`）は空で、ほかのタブと比べない。
 */
export function folderSuffixes(paths: readonly (string | null)[]): string[] {
  const name = (path: string) => path.split("/").pop() ?? path;
  return paths.map((path, index) => {
    if (path === null) return "";
    const others = paths.filter(
      (other, i): other is string => other !== null && i !== index && name(other) === name(path),
    );
    if (others.length === 0) return "";
    const own = folders(path);
    const theirs = others.map(folders);
    for (let depth = 1; depth <= own.length; depth += 1) {
      const suffix = own.slice(0, depth).reverse().join("/");
      if (theirs.every((other) => other.slice(0, depth).reverse().join("/") !== suffix)) {
        return suffix;
      }
    }
    return own.slice().reverse().join("/");
  });
}

export interface TabBarOptions {
  /** タブを押した。 */
  onSelect(documentId: string): void;
  /** タブの閉じるボタンを押した・タブを中ボタンで押した。 */
  onClose(documentId: string): void;
}

export interface TabBar {
  /** タブの列（`tablist`）。 */
  readonly element: HTMLElement;
  /** タブを出し直す。 */
  render(tabs: readonly TabInfo[], selected: string): void;
  /** 文書のタブの要素。 */
  tab(documentId: string): HTMLElement | undefined;
  /** 選んでいないタブの印を出す（`null` で消す）。タブがなくなったら印も忘れる。 */
  setMark(documentId: string, mark: AgentEditMark | null): void;
}

/**
 * 文書のウィンドウの上端のタブの列（docs/spec/app.md の「タブの列」）。タブには名前（同じ名前があればフォルダの名前を
 * 薄く足す）と、右端に閉じるボタンを出す。選んでいないタブの印は名前の左に丸で出す。未保存のタブは、ポインタを置いていない間は `×` の代わりに `●` を出す
 * （出し分けは CSS）。マウスの縦のホイールは列の横のスクロールにする。
 */
export function createTabBar({ onSelect, onClose }: TabBarOptions): TabBar {
  const element = document.createElement("div");
  element.className = "tab-bar";
  element.setAttribute("role", "tablist");
  const items = new Map<string, HTMLElement>();
  /** タブの読み上げの名前のもと（名前とフォルダの名前・未保存か）。 */
  const labels = new Map<string, { shownName: string; dirty: boolean }>();
  const marks = new Map<string, AgentEditMark>();
  let shownSelected: string | null = null;

  /** タブの読み上げの名前と印を、今の名前・未保存の印・選んでいないタブの印に合わせる。 */
  const refresh = (documentId: string) => {
    const tab = items.get(documentId);
    const label = labels.get(documentId);
    if (!tab || !label) return;
    const mark = marks.get(documentId);
    const dot = tab.querySelector<HTMLElement>(".tab-agent-mark")!;
    dot.hidden = !mark;
    dot.title = mark?.tooltip ?? "";
    dot.style.backgroundColor = mark?.color ?? "";
    tab.toggleAttribute("data-agent-edited", mark !== undefined);
    const words = [label.shownName];
    if (label.dirty) words.push(UNSAVED_LABEL);
    if (mark) words.push(AGENT_EDITED_LABEL);
    tab.setAttribute("aria-label", words.join(" "));
  };

  // マウスの縦のホイールで横にスクロールする（トラックパッドの横のスクロールはそのまま効く）。
  element.addEventListener(
    "wheel",
    (event) => {
      if (event.deltaX !== 0 || event.deltaY === 0) return;
      element.scrollLeft += event.deltaY;
      event.preventDefault();
    },
    { passive: false },
  );

  const create = (documentId: string) => {
    const tab = document.createElement("div");
    tab.className = "tab";
    tab.setAttribute("role", "tab");
    tab.dataset.documentId = documentId;
    const mark = document.createElement("span");
    mark.className = "tab-agent-mark";
    mark.setAttribute("aria-hidden", "true");
    mark.hidden = true;
    const label = document.createElement("span");
    label.className = "tab-label";
    const name = document.createElement("span");
    name.className = "tab-name";
    const folder = document.createElement("span");
    folder.className = "tab-folder";
    label.append(name, folder);
    const close = document.createElement("button");
    close.type = "button";
    close.className = "tab-close";
    close.tabIndex = -1;
    const dirty = document.createElement("span");
    dirty.className = "tab-dirty-mark";
    dirty.textContent = DIRTY_MARK;
    dirty.setAttribute("aria-hidden", "true");
    const x = document.createElement("span");
    x.className = "tab-close-mark";
    x.textContent = CLOSE_MARK;
    x.setAttribute("aria-hidden", "true");
    close.append(dirty, x);
    tab.append(mark, label, close);
    tab.addEventListener("click", (event) => {
      if (close.contains(event.target as Node)) return;
      onSelect(documentId);
    });
    // 中ボタンで押しても、ページのスクロール（オートスクロール）を始めない。
    tab.addEventListener("mousedown", (event) => {
      if (event.button === 1) event.preventDefault();
    });
    tab.addEventListener("auxclick", (event) => {
      if (event.button !== 1) return;
      event.preventDefault();
      onClose(documentId);
    });
    close.addEventListener("click", (event) => {
      event.stopPropagation();
      onClose(documentId);
    });
    return tab;
  };

  return {
    element,
    render(tabs, selected) {
      const suffixes = folderSuffixes(tabs.map((tab) => tab.path));
      const ordered = tabs.map((info, index) => {
        let tab = items.get(info.documentId);
        if (!tab) {
          tab = create(info.documentId);
          items.set(info.documentId, tab);
        }
        const suffix = suffixes[index];
        const shownName = suffix ? `${info.name}${FOLDER_SEPARATOR}${suffix}` : info.name;
        const isSelected = info.documentId === selected;
        tab.querySelector(".tab-name")!.textContent = info.name;
        tab.querySelector(".tab-folder")!.textContent = suffix
          ? `${FOLDER_SEPARATOR}${suffix}`
          : "";
        tab.title = info.path ?? UNTITLED_TOOLTIP;
        tab.setAttribute("aria-selected", String(isSelected));
        labels.set(info.documentId, { shownName, dirty: info.dirty });
        refresh(info.documentId);
        tab.toggleAttribute("data-dirty", info.dirty);
        tab
          .querySelector(".tab-close")!
          .setAttribute("aria-label", t("document.tab.close", { name: shownName }));
        return tab;
      });
      for (const [documentId, tab] of items) {
        if (!tabs.some((info) => info.documentId === documentId)) {
          tab.remove();
          items.delete(documentId);
          labels.delete(documentId);
          marks.delete(documentId);
        }
      }
      element.replaceChildren(...ordered);
      if (selected !== shownSelected) {
        shownSelected = selected;
        // 選んだタブが列の見える位置に出るようにスクロールする。
        items.get(selected)?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
      }
    },
    tab: (documentId) => items.get(documentId),
    setMark(documentId, mark) {
      if (!items.has(documentId)) return;
      if (mark) marks.set(documentId, mark);
      else marks.delete(documentId);
      refresh(documentId);
    },
  };
}
