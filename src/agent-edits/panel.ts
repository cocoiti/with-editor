import { createEditActions, type EditActionHandlers } from "./actions";
import { formatTime, rowLabel, rowText, statusLabel } from "./format";
import type { AgentEdit } from "./store";
import { t } from "../i18n";

/** 編集が 1 件もないときの文言（docs/spec/agent-edits.md の「編集の一覧」）。 */
export const NO_EDITS_MESSAGE = t("agentEdits.empty");
export const CONFIRM_ALL_LABEL = t("agentEdits.confirmAll");
/** 一覧（`list`）の読み上げの名前。 */
export const LIST_LABEL = t("agentEdits.list");

export interface AgentEditsPanelOptions extends EditActionHandlers {
  /** 行を押したとき。 */
  onSelect(edit: AgentEdit): void;
  /** 「すべて確認済みにする」を押したとき。 */
  onConfirmAll(): void;
  /** 行（と行の中のボタン）にフォーカスがあるときに Esc を押した（エディタにフォーカスを戻す）。 */
  onEscape?(): void;
}

/** 右の欄に入れる、エージェントの編集の一覧。 */
export interface AgentEditsPanel {
  readonly element: HTMLElement;
  /** 編集（新しい順）を出し直す。 */
  render(edits: readonly AgentEdit[]): void;
  /** 最初の行（いちばん新しい編集）にフォーカスを移す。行が 1 件もなければ何もせず false。 */
  focusFirst(): boolean;
}

export function createAgentEditsPanel({
  onSelect,
  onConfirmAll,
  onConfirm,
  onRevert,
  onEscape,
}: AgentEditsPanelOptions): AgentEditsPanel {
  const element = document.createElement("section");
  element.className = "agent-edits-panel";
  element.setAttribute("aria-label", t("agentEdits.list"));
  const header = document.createElement("div");
  header.className = "agent-edits-header";
  const confirmAll = document.createElement("button");
  confirmAll.type = "button";
  confirmAll.className = "agent-edits-confirm-all";
  confirmAll.textContent = CONFIRM_ALL_LABEL;
  confirmAll.addEventListener("click", onConfirmAll);
  header.append(confirmAll);
  // WAI-ARIA の List。フォーカスは 1 つの行だけに置く（roving tabindex）。
  const list = document.createElement("ol");
  list.className = "agent-edits-list";
  list.setAttribute("role", "list");
  list.setAttribute("aria-label", LIST_LABEL);
  const empty = document.createElement("p");
  empty.className = "agent-edits-empty";
  empty.textContent = NO_EDITS_MESSAGE;
  element.append(header, list, empty);

  /** Tab で一覧に入るときの行（前にフォーカスのあった行）。 */
  let active: string | null = null;
  const items = () => Array.from(list.querySelectorAll<HTMLElement>(":scope > .agent-edits-item"));
  /** `item` を Tab で入る行にする。 */
  const activate = (item: HTMLElement) => {
    active = item.dataset.editId ?? null;
    for (const other of items()) {
      const index = other === item ? 0 : -1;
      other.tabIndex = index;
      // 行の中のボタン（確認済みにする・取り消す）も、Tab で入る行のものだけを Tab で止める。
      for (const button of other.querySelectorAll<HTMLElement>(".agent-edit-buttons button")) {
        button.tabIndex = index;
      }
    }
  };
  const focusItem = (item: HTMLElement | undefined) => {
    if (!item) return;
    activate(item);
    item.focus();
  };

  const row = (edit: AgentEdit) => {
    const item = document.createElement("li");
    item.className = "agent-edits-item";
    item.setAttribute("role", "listitem");
    item.setAttribute("aria-label", rowLabel(edit));
    item.dataset.editId = edit.editId;
    item.tabIndex = -1;
    // 行を押したときのボタン。キーボードでは行（`li`）の Return で同じことをするので、Tab では止まらない。
    const button = document.createElement("button");
    button.type = "button";
    button.tabIndex = -1;
    button.className = "agent-edits-row";
    button.dataset.editId = edit.editId;
    button.dataset.status = edit.status;
    const part = (className: string, text: string) => {
      const span = document.createElement("span");
      span.className = className;
      span.textContent = text;
      return span;
    };
    const mark = part("agent-edits-mark", "●");
    mark.style.color = edit.color;
    button.append(
      mark,
      part("agent-edits-name", edit.agentName),
      part("agent-edits-time", formatTime(edit.at)),
      part("agent-edits-status", statusLabel(edit.status)),
      part("agent-edits-tool", edit.tool),
      part("agent-edits-text", rowText(edit)),
    );
    button.addEventListener("click", () => onSelect(edit));
    item.append(button);
    // 行のボタンは行の外に置き、押しても行のスクロール・選択はしない。
    const actions = createEditActions(edit, { onConfirm, onRevert });
    if (actions) item.append(actions);
    item.addEventListener("focusin", () => activate(item));
    item.addEventListener("keydown", (event) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onEscape?.();
        return;
      }
      // ↑・↓・Return は行そのものにフォーカスがあるときだけ（行の中のボタンでは押す）。
      if (event.target !== item) return;
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const all = items();
        const at = all.indexOf(item) + (event.key === "ArrowDown" ? 1 : -1);
        // 端では止まる。
        focusItem(all[Math.max(0, Math.min(all.length - 1, at))]);
      } else if (event.key === "Enter") {
        event.preventDefault();
        onSelect(edit);
        // 範囲を選んでも、フォーカスは行に残す。
        item.focus();
      }
    });
    return item;
  };

  /** 一覧の中のフォーカス（行と、行の中のボタンの名前）。出し直したあとに戻す。 */
  const focused = (): { editId: string; label: string | null } | null => {
    const at = document.activeElement;
    if (!(at instanceof HTMLElement) || !list.contains(at)) return null;
    const item = at.closest<HTMLElement>(".agent-edits-item");
    const editId = item?.dataset.editId;
    if (!editId) return null;
    return { editId, label: at === item ? null : at.textContent };
  };

  const render = (edits: readonly AgentEdit[]) => {
    const keep = focused();
    list.replaceChildren(...edits.map(row));
    const all = items();
    const current = all.find((item) => item.dataset.editId === active) ?? all[0];
    if (current) activate(current);
    if (keep) {
      // 押したボタンが出なくなった（押せなくなった）ときは、その行に移す。
      const item = all.find((i) => i.dataset.editId === keep.editId);
      const button = Array.from(
        item?.querySelectorAll<HTMLButtonElement>(".agent-edit-buttons button") ?? [],
      ).find((b) => b.textContent === keep.label && !b.disabled);
      if (button) button.focus();
      else focusItem(item ?? current);
    }
    list.hidden = edits.length === 0;
    empty.hidden = edits.length > 0;
    confirmAll.disabled = !edits.some((edit) => edit.status === "未確認");
  };
  render([]);
  return {
    element,
    render,
    focusFirst() {
      const first = items()[0];
      if (!first) return false;
      focusItem(first);
      return true;
    },
  };
}
