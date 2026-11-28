import { createEditActions, type EditActionHandlers } from "./actions";
import { formatTime, rowText } from "./format";
import type { AgentEdit } from "./store";

/** 編集が 1 件もないときの文言（docs/spec/agent-edits.md の「編集の一覧」。仮定）。 */
export const NO_EDITS_MESSAGE = "エージェントの編集はまだありません";
export const CONFIRM_ALL_LABEL = "すべて確認済みにする";

export interface AgentEditsPanelOptions extends EditActionHandlers {
  /** 行を押したとき。 */
  onSelect(edit: AgentEdit): void;
  /** 「すべて確認済みにする」を押したとき。 */
  onConfirmAll(): void;
}

/** 右の欄に入れる、エージェントの編集の一覧。 */
export interface AgentEditsPanel {
  readonly element: HTMLElement;
  /** 編集（新しい順）を出し直す。 */
  render(edits: readonly AgentEdit[]): void;
}

export function createAgentEditsPanel({
  onSelect,
  onConfirmAll,
  onConfirm,
  onRevert,
}: AgentEditsPanelOptions): AgentEditsPanel {
  const element = document.createElement("section");
  element.className = "agent-edits-panel";
  element.setAttribute("aria-label", "エージェントの編集");
  const header = document.createElement("div");
  header.className = "agent-edits-header";
  const confirmAll = document.createElement("button");
  confirmAll.type = "button";
  confirmAll.className = "agent-edits-confirm-all";
  confirmAll.textContent = CONFIRM_ALL_LABEL;
  confirmAll.addEventListener("click", onConfirmAll);
  header.append(confirmAll);
  const list = document.createElement("ol");
  list.className = "agent-edits-list";
  const empty = document.createElement("p");
  empty.className = "agent-edits-empty";
  empty.textContent = NO_EDITS_MESSAGE;
  element.append(header, list, empty);

  const row = (edit: AgentEdit) => {
    const item = document.createElement("li");
    item.className = "agent-edits-item";
    const button = document.createElement("button");
    button.type = "button";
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
      part("agent-edits-status", edit.status),
      part("agent-edits-tool", edit.tool),
      part("agent-edits-text", rowText(edit)),
    );
    button.addEventListener("click", () => onSelect(edit));
    item.append(button);
    // 行のボタンは行の外に置き、押しても行のスクロール・選択はしない（仮定）。
    const actions = createEditActions(edit, { onConfirm, onRevert });
    if (actions) item.append(actions);
    return item;
  };

  const render = (edits: readonly AgentEdit[]) => {
    list.replaceChildren(...edits.map(row));
    list.hidden = edits.length === 0;
    empty.hidden = edits.length > 0;
    confirmAll.disabled = !edits.some((edit) => edit.status === "未確認");
  };
  render([]);
  return { element, render };
}
