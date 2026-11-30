import { type AgentEdit, type AgentEditsStore, type EditRange, isRevertible } from "./store";
import { t } from "../i18n";

/**
 * メニューの「編集」の「エージェントの編集」の項目（docs/spec/agent-edits.md の「メニューとキー」）。
 * `next`・`previous` は次・前のエージェントの編集に移り、`confirm`・`revert` はカーソルの編集に効く。
 */
export type AgentEditCommand = "next" | "previous" | "confirm" | "revert";

/** 本体のメニューから、前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs の `AGENT_EDIT_ITEMS`）。 */
export const MENU_AGENT_EDIT_NEXT = "menu-agent-edit-next";
export const MENU_AGENT_EDIT_PREVIOUS = "menu-agent-edit-previous";
export const MENU_AGENT_EDIT_CONFIRM = "menu-agent-edit-confirm";
export const MENU_AGENT_EDIT_REVERT = "menu-agent-edit-revert";

/** メニューのイベントと項目の組。 */
export const AGENT_EDIT_MENU_EVENTS: readonly (readonly [string, AgentEditCommand])[] = [
  [MENU_AGENT_EDIT_NEXT, "next"],
  [MENU_AGENT_EDIT_PREVIOUS, "previous"],
  [MENU_AGENT_EDIT_CONFIRM, "confirm"],
  [MENU_AGENT_EDIT_REVERT, "revert"],
];

/** メニューの項目を押せるか（本体に知らせ、メニューを合わせてもらう）。`next` は「次」「前」の両方。 */
export interface AgentEditMenuState {
  next: boolean;
  confirm: boolean;
  revert: boolean;
}

/** どの項目も押せない。 */
export const NO_AGENT_EDIT_MENU: AgentEditMenuState = {
  next: false,
  confirm: false,
  revert: false,
};

/** 読み上げの要素に入れる文（docs/spec/agent-edits.md の「読み上げ」）。 */
export const CONFIRMED_ANNOUNCEMENT = t("agentEdits.confirmed");
export const REVERTED_ANNOUNCEMENT = t("agentEdits.reverted");

/**
 * キーの押し方を項目にする（Cmd+Option+]・Cmd+Option+[・Cmd+Option+Return・Cmd+Option+Delete）。当たらなければ `null`。
 * Option を押すと `key` は別の文字になるので、括弧は `code` で見る。
 */
export function agentEditShortcut(
  event: Pick<KeyboardEvent, "metaKey" | "ctrlKey" | "altKey" | "shiftKey" | "key" | "code">,
): AgentEditCommand | null {
  if (!event.metaKey || !event.altKey || event.ctrlKey || event.shiftKey) return null;
  if (event.code === "BracketRight") return "next";
  if (event.code === "BracketLeft") return "previous";
  if (event.key === "Enter") return "confirm";
  if (event.key === "Backspace") return "revert";
  return null;
}

/** 範囲を辿れる編集とその範囲。 */
function withRanges(store: AgentEditsStore, edits: readonly AgentEdit[]) {
  return edits.flatMap((edit) => {
    const range = store.range(edit);
    return range ? [{ edit, ...range }] : [];
  });
}

/**
 * 「次のエージェントの編集」（`forward`）・「前のエージェントの編集」で移る先。対象は `未確認` か `変更済み` の編集で、
 * 「次」はカーソル `cursor`（選択の始まり）より後ろで始まるもののうちいちばん前、「前」はカーソルより前で始まるもののうち
 * いちばん後ろ。その向きになければ反対の端に回る。始まりが同じものは記録の古い順。対象がなければ `null`。
 */
export function navigationTarget(
  store: AgentEditsStore,
  cursor: number,
  forward: boolean,
): { edit: AgentEdit; range: EditRange } | null {
  const targets = withRanges(
    store,
    store.edits().filter((edit) => edit.status === "未確認" || edit.status === "変更済み"),
  ).sort((a, b) => a.from - b.from || a.edit.order - b.edit.order);
  if (targets.length === 0) return null;
  const found = forward
    ? (targets.find((t) => t.from > cursor) ?? targets[0])
    : ([...targets].reverse().find((t) => t.from < cursor) ?? targets[targets.length - 1]);
  return { edit: found.edit, range: { from: found.from, to: found.to } };
}

/**
 * カーソルの編集（「確認済みにする」「取り消す」の対象）。カーソル `cursor` が範囲の中（始まりと終わりを含む）にある、
 * `取り消し済み` でない編集のうち、いちばん新しいもの。消しただけの編集は、カーソルがその位置にあるとき。なければ `null`。
 */
export function cursorEdit(store: AgentEditsStore, cursor: number): AgentEdit | null {
  let top: AgentEdit | null = null;
  for (const { edit, from, to } of withRanges(
    store,
    store.edits().filter((edit) => edit.status !== "取り消し済み"),
  )) {
    const inside = edit.insertedText === "" ? cursor === from : from <= cursor && cursor <= to;
    if (inside && (!top || edit.order > top.order)) top = edit;
  }
  return top;
}

/** カーソル `cursor` のときに、メニューの項目を押せるか。 */
export function agentEditMenuState(store: AgentEditsStore, cursor: number): AgentEditMenuState {
  const edit = cursorEdit(store, cursor);
  return {
    next: navigationTarget(store, cursor, true) !== null,
    confirm: edit?.status === "未確認",
    revert: edit !== null && isRevertible(edit.status),
  };
}

/** 1 件の編集が入ったときの読み上げ。 */
export const editAnnouncement = (name: string, line: number) =>
  t("agentEdits.editAnnouncement", { name, line });

/** 2 件以上の編集が入ったときの読み上げ。 */
export const editsAnnouncement = (count: number) => t("agentEdits.editsAnnouncement", { count });
