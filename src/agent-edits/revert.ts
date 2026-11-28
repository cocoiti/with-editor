import type * as Y from "yjs";
import { type AgentEditsStore, isRevertible } from "./store";

/** 取り消しの履歴の項目に、取り消した編集の `editId` を付ける鍵。 */
const REVERTED_EDIT = "agentEditReverted";

type StackItem = Y.UndoManager["undoStack"][number];

/** エージェントの編集の取り消し（docs/spec/agent-edits.md の「取り消し」）。 */
export interface AgentEditReverter {
  /** `editId` の編集を取り消す。取り消せない（`変更済み`・`取り消し済み`・範囲を辿れない）ときは false。 */
  revert(editId: string): boolean;
  /** 人間の取り消しの履歴を見るのをやめる。 */
  destroy(): void;
}

/**
 * エージェントの編集を 1 件ずつ取り消す。取り消しは人間の編集として、範囲を消して始まりに消したテキストを入れる
 * 1 つのトランザクションにし、人間の取り消しの履歴（`undoManager`）の 1 項目にする（前後に打った文字とはまとめない）。
 * 人間が Cmd+Z で戻したら取り消す前の状態に、Cmd+Shift+Z でやり直したら `取り消し済み` にする。
 * 戻したときの範囲は、相対位置が Yjs の戻した文字を追うので付け直さない。
 * 本体へはほかの人間の編集と同じく同期で届き、エージェントの編集の記録には入らない。
 */
export function createAgentEditReverter(
  store: AgentEditsStore,
  ytext: Y.Text,
  undoManager: Y.UndoManager,
): AgentEditReverter {
  /** 取り消しのトランザクションの出どころ。人間の取り消しの履歴が追う。 */
  const origin = { name: "agent-edit-revert" };
  undoManager.addTrackedOrigin(origin);
  let reverting: string | null = null;

  const onAdded = (event: { stackItem: StackItem; origin: unknown }) => {
    if (event.origin === origin && reverting !== null)
      event.stackItem.meta.set(REVERTED_EDIT, reverting);
  };
  const onPopped = (event: { stackItem: StackItem; type: "undo" | "redo" }) => {
    const editId = event.stackItem.meta.get(REVERTED_EDIT) as string | undefined;
    if (editId === undefined) return;
    // 戻した（やり直した）変更は、反対の履歴に新しい項目で入っている。次のやり直し（取り消し）のために付け直す。
    const opposite = event.type === "undo" ? undoManager.redoStack : undoManager.undoStack;
    opposite.at(-1)?.meta.set(REVERTED_EDIT, editId);
    store.setReverted(editId, event.type === "redo");
  };
  undoManager.on("stack-item-added", onAdded);
  undoManager.on("stack-item-popped", onPopped);

  return {
    revert(editId) {
      const edit = store.edits().find((e) => e.editId === editId);
      if (!edit || !isRevertible(edit.status)) return false;
      const range = store.range(edit);
      const doc = ytext.doc;
      if (!range || !doc) return false;
      // 先に取り消し済みにし、範囲が変わっても変更済みと比べないようにする。
      store.setReverted(editId, true);
      undoManager.stopCapturing();
      reverting = editId;
      try {
        doc.transact(() => {
          if (range.to > range.from) ytext.delete(range.from, range.to - range.from);
          if (edit.deletedText !== "") ytext.insert(range.from, edit.deletedText);
        }, origin);
      } finally {
        reverting = null;
      }
      undoManager.stopCapturing();
      return true;
    },
    destroy() {
      undoManager.off("stack-item-added", onAdded);
      undoManager.off("stack-item-popped", onPopped);
      undoManager.removeTrackedOrigin(origin);
    },
  };
}
