import type { Extension } from "@codemirror/state";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import type * as Y from "yjs";
import type { WindowListen } from "../editor/edit-menu";
import {
  AGENT_EDIT_ADDED,
  AGENT_SESSION_ENDED,
  AGENT_SESSION_STARTED,
  type AgentEditsBackend,
} from "./backend";
import { agentEditsExtension } from "./decorations";
import { createAgentEditsPanel } from "./panel";
import { createAgentPresence } from "./presence";
import { type AgentEditReverter, createAgentEditReverter } from "./revert";
import {
  type AgentEdit,
  type AgentEditPayload,
  type AgentEditsStore,
  type AgentSessionPayload,
  createAgentEditsStore,
} from "./store";

/**
 * 部品を入れる、タブの文書の右の欄と下端の欄の中身（src/document/layout.ts の `TabParts`）。右の欄の出す・隠す
 * （メニューの「エージェントの編集」）はウィンドウごとなので、文書のウィンドウ（src/document/window.ts）が受け持つ。
 */
export interface AgentEditsHost {
  readonly side: HTMLElement;
  readonly statusBar: HTMLElement;
}

export interface AgentEditsUi {
  readonly store: AgentEditsStore;
  /** エディタに入れる拡張（強調・カーソル・浮かぶ枠）。 */
  readonly extension: Extension;
  /** 編集を取り消す（浮かぶ枠の「取り消す」。表で表示しているときの表の浮かぶ枠も使う）。 */
  revert(editId: string): void;
  /**
   * 本体からのイベントを受け取り、本体につないで今の状態を受け取る。取り消しは `ytext`（エディタがつないでいる
   * 文書の内容）に入れ、`undoManager`（人間の取り消しの履歴）に積む。戻り値で受け取るのをやめる。
   */
  connect(
    view: EditorView,
    history: { ytext: Y.Text; undoManager: Y.UndoManager },
  ): Promise<() => void>;
}

/**
 * タブの文書の、エージェントの編集の見え方（docs/spec/agent-edits.md）。下端の欄に接続中のエージェントを、
 * 右の欄に編集の一覧を入れ、エディタに強調とカーソルを出す。色はこの文書の記録（store）ごとに割り当てる。
 */
export function createAgentEditsUi(
  host: AgentEditsHost,
  doc: Y.Doc,
  {
    listen,
    backend,
    selectRange,
  }: {
    listen: WindowListen;
    backend: AgentEditsBackend;
    /**
     * 一覧の行を押したときに、エディタの代わりに範囲を選ぶ（表で表示しているときの表。docs/spec/table.md）。
     * 選んだら true を返す。false ならエディタで選ぶ。
     */
    selectRange?: (from: number, to: number) => boolean;
  },
): AgentEditsUi {
  const store = createAgentEditsStore(doc);
  let view: EditorView | null = null;
  let reverter: AgentEditReverter | null = null;
  const revert = (editId: string) => {
    reverter?.revert(editId);
  };
  const select = (edit: AgentEdit) => {
    const range = store.range(edit);
    if (!range || selectRange?.(range.from, range.to)) return;
    if (!view) return;
    view.dispatch({
      selection: EditorSelection.single(range.from, range.to),
      effects: EditorView.scrollIntoView(range.from, { y: "center" }),
    });
    view.focus();
  };
  const presence = createAgentPresence();
  const panel = createAgentEditsPanel({
    onSelect: select,
    onConfirmAll: () => store.confirmAll(),
    onConfirm: (edit) => store.confirm(edit.editId),
    onRevert: (edit) => revert(edit.editId),
  });
  host.statusBar.append(presence.element);
  host.side.append(panel.element);
  store.subscribe(() => {
    presence.render(store.connected());
    panel.render(store.edits());
  });

  return {
    store,
    extension: agentEditsExtension(store, doc, { revert }),
    revert,
    async connect(editorView, { ytext, undoManager }) {
      view = editorView;
      reverter = createAgentEditReverter(store, ytext, undoManager);
      const unlisten = await Promise.all([
        listen(AGENT_SESSION_STARTED, (p) => store.sessionStarted(p as AgentSessionPayload)),
        listen(AGENT_SESSION_ENDED, (p) => store.sessionEnded(p as AgentSessionPayload)),
        listen(AGENT_EDIT_ADDED, (p) => store.editAdded(p as AgentEditPayload)),
      ]);
      try {
        store.load(await backend.connect());
      } catch (error) {
        // つなげなくても文書は編集できる。届いたイベントだけで出す。
        console.error("エージェントの編集を本体から受け取れません", error);
        store.load({ sessions: [], edits: [] });
      }
      return () => {
        unlisten.forEach((stop) => stop());
        reverter?.destroy();
        reverter = null;
        view = null;
      };
    },
  };
}
