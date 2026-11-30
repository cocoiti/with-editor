import { type AgentEdit, isRevertible } from "./store";
import { t } from "../i18n";

export const CONFIRM_LABEL = t("agentEdits.confirm");
export const REVERT_LABEL = t("agentEdits.revert");
/** `変更済み` の編集の「取り消す」の下に出す文言（docs/spec/agent-edits.md の「取り消し」）。 */
export const REVERT_BLOCKED_MESSAGE = t("agentEdits.revertBlocked");

/** 編集ごとのボタンを押したとき。 */
export interface EditActionHandlers {
  onConfirm(edit: AgentEdit): void;
  onRevert(edit: AgentEdit): void;
}

/**
 * 浮かぶ枠と編集の一覧の行に出す、ボタン「確認済みにする」「取り消す」と、取り消せない理由の文言。
 * 「確認済みにする」は `未確認` のときだけ、「取り消す」は `未確認` か `確認済み` のときだけ押せる。
 * `取り消し済み` の編集にはどちらも出さない（`null`）。
 */
export function createEditActions(
  edit: AgentEdit,
  { onConfirm, onRevert }: EditActionHandlers,
): HTMLElement | null {
  if (edit.status === "取り消し済み") return null;
  const element = document.createElement("div");
  element.className = "agent-edit-actions";
  const button = (label: string, enabled: boolean, onClick: () => void) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = label;
    b.disabled = !enabled;
    b.addEventListener("click", (event) => {
      event.stopPropagation();
      onClick();
    });
    return b;
  };
  const buttons = document.createElement("div");
  buttons.className = "agent-edit-buttons";
  buttons.append(
    button(CONFIRM_LABEL, edit.status === "未確認", () => onConfirm(edit)),
    button(REVERT_LABEL, isRevertible(edit.status), () => onRevert(edit)),
  );
  element.append(buttons);
  if (edit.status === "変更済み") {
    const note = document.createElement("p");
    note.className = "agent-edit-note";
    note.textContent = REVERT_BLOCKED_MESSAGE;
    element.append(note);
  }
  return element;
}
