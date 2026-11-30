import { invoke } from "@tauri-apps/api/core";
import {
  type Change,
  deleteColumn,
  deleteRow,
  insertColumn,
  insertRow,
  type Table,
  TableError,
} from "./table";
import { t } from "../i18n";

/**
 * 表の行の番号・列の見出しのメニュー（docs/spec/table.md の「行・列の挿入と削除」）。メニューは macOS の標準の
 * コンテキストメニューで、本体（src-tauri/src/commands/table.rs）が出す。選ばれた項目は、本体が前にある文書の
 * ウィンドウにイベント {@link TABLE_CONTEXT_MENU} で送る（docs/adr/2026-11-29-table-context-menu-native.md）。
 */

/** メニューを出す本体のコマンド。 */
export const TABLE_CONTEXT_MENU_COMMAND = "table_context_menu";
/** 選ばれた項目を本体が送るイベント。中身は `{ id }`（{@link ContextMenuItem.id}）。 */
export const TABLE_CONTEXT_MENU = "table-context-menu";

/** メニューの 1 つの項目。 */
export interface ContextMenuItem {
  id: string;
  label: string;
  enabled: boolean;
  /** 項目の前に区切りを置くか。 */
  separatorBefore: boolean;
}

/** メニューを出す。選ばれた項目はイベントで届く（閉じただけなら何も届かない）。 */
export type ShowContextMenu = (items: readonly ContextMenuItem[]) => Promise<void>;

export const tauriContextMenu: ShowContextMenu = async (items) => {
  await invoke(TABLE_CONTEXT_MENU_COMMAND, { items });
};

/** メニューの操作。 */
export type ContextMenuAction =
  | "insert-row-above"
  | "insert-row-below"
  | "delete-row"
  | "insert-column-left"
  | "insert-column-right"
  | "delete-column";

export const CONTEXT_MENU_LABELS: Record<ContextMenuAction, string> = {
  "insert-row-above": t("table.menu.insertRowAbove"),
  "insert-row-below": t("table.menu.insertRowBelow"),
  "delete-row": t("table.menu.deleteRow"),
  "insert-column-left": t("table.menu.insertColumnLeft"),
  "insert-column-right": t("table.menu.insertColumnRight"),
  "delete-column": t("table.menu.deleteColumn"),
};

/** メニューを出した行の番号・列の見出し（0 から）。足すための行・列は `rowCount`・`columnCount`。 */
export type ContextMenuTarget = { kind: "row"; index: number } | { kind: "column"; index: number };

/** 項目（操作, 押せるか）。足すための行・列には削除を出さない。空の文書（0 行の表）ではどれも押せない。 */
export function contextMenuEntries(
  table: Table,
  target: ContextMenuTarget,
): { action: ContextMenuAction; enabled: boolean }[] {
  const empty = table.rows.length === 0;
  type Entry = { action: ContextMenuAction; enabled: boolean };
  if (target.kind === "row") {
    const entries: Entry[] = [
      { action: "insert-row-above", enabled: !empty },
      { action: "insert-row-below", enabled: !empty },
    ];
    if (target.index < table.rows.length) entries.push({ action: "delete-row", enabled: true });
    return entries;
  }
  const entries: Entry[] = [
    { action: "insert-column-left", enabled: !empty },
    { action: "insert-column-right", enabled: !empty },
  ];
  if (target.index < table.columnCount)
    entries.push({ action: "delete-column", enabled: table.columnCount > 1 });
  return entries;
}

/** 項目の操作の結果: 正本に入れる変更と、そのあとに選ぶ行・列の番号（0 から）。 */
export interface ContextMenuResult {
  changes: Change[];
  /** 行の操作なら選ぶ行、列の操作なら選ぶ列。削除のあとの番号は {@link afterDelete} で決める。 */
  index: number;
  deleted: boolean;
}

/**
 * 操作の変更（docs/spec/table.md の「表をテキストに書く規則」。入れる行・列の値は空）。足すための行の挿入は
 * どちらも表の末尾に、足すための列の挿入はどちらも最後の列の右に入れる。できない操作は `null`。
 */
export function contextMenuChanges(
  table: Table,
  target: ContextMenuTarget,
  action: ContextMenuAction,
): ContextMenuResult | null {
  const allowed = contextMenuEntries(table, target).find((e) => e.action === action);
  if (!allowed?.enabled) return null;
  const rows = table.rows.length;
  const columns = table.columnCount;
  const { index } = target;
  try {
    switch (action) {
      case "insert-row-above":
      case "insert-row-below": {
        const at = index >= rows ? rows : action === "insert-row-above" ? index : index + 1;
        return { changes: insertRow(table, at + 1, []), index: at, deleted: false };
      }
      case "insert-column-left":
      case "insert-column-right": {
        const at = index >= columns ? columns : action === "insert-column-left" ? index : index + 1;
        return { changes: insertColumn(table, at + 1, []), index: at, deleted: false };
      }
      case "delete-row":
        return { changes: deleteRow(table, index + 1), index, deleted: true };
      case "delete-column":
        return { changes: deleteColumn(table, index + 1), index, deleted: true };
    }
  } catch (error) {
    if (error instanceof TableError) return null;
    throw error;
  }
}

/** 消したあとに選ぶ番号: 同じ番号、なくなったら 1 つ前（`count` は消したあとの数。0 なら 0）。 */
export function afterDelete(index: number, count: number): number {
  return Math.max(0, Math.min(index, count - 1));
}
