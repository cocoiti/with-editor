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
import { REVERT_BLOCKED_MESSAGE } from "./actions";
import { agentEditsExtension } from "./decorations";
import {
  type AgentEditCommand,
  type AgentEditMenuState,
  agentEditMenuState,
  CONFIRMED_ANNOUNCEMENT,
  cursorEdit,
  navigationTarget,
  REVERTED_ANNOUNCEMENT,
} from "./keyboard";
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
  /**
   * 編集を取り消す（浮かぶ枠の「取り消す」。表で表示しているときの表の浮かぶ枠も使う）。取り消したら読み上げに
   * `取り消しました` を入れて true を返す。
   */
  revert(editId: string): boolean;
  /** `未確認` の編集を確認済みにし、読み上げに `確認済みにしました` を入れる。 */
  confirm(editId: string): void;
  /** 一覧の最初の行にフォーカスを移す。行がなければ何もせず false。 */
  focusList(): boolean;
  /** エディタのカーソルでの、メニューの「エージェントの編集」の項目を押せるか。 */
  menuState(): AgentEditMenuState;
  /** メニューの「エージェントの編集」の項目（docs/spec/agent-edits.md の「メニューとキー」）をエディタのカーソルに効かせる。 */
  run(command: AgentEditCommand): void;
  /** 編集の範囲の始まりの行（1 から。読み上げに使う）。範囲を辿れなければ `null`。 */
  lineOf(edit: AgentEdit): number | null;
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
    announce = () => {},
    focusEditor,
  }: {
    listen: WindowListen;
    backend: AgentEditsBackend;
    /** 読み上げの要素に文を入れる（docs/spec/agent-edits.md の「読み上げ」）。 */
    announce?: (message: string) => void;
    /** 一覧で Esc を押したときに、エディタ（表で表示しているなら表）にフォーカスを戻す。 */
    focusEditor?: () => void;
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
    const reverted = reverter?.revert(editId) ?? false;
    if (reverted) announce(REVERTED_ANNOUNCEMENT);
    return reverted;
  };
  const confirm = (editId: string) => {
    if (store.edits().find((edit) => edit.editId === editId)?.status !== "未確認") return;
    store.confirm(editId);
    announce(CONFIRMED_ANNOUNCEMENT);
  };
  /** エディタで範囲を選び、その範囲までスクロールしてエディタにフォーカスを置く。 */
  const selectInEditor = (range: { from: number; to: number }) => {
    if (!view) return;
    view.dispatch({
      selection: EditorSelection.single(range.from, range.to),
      effects: EditorView.scrollIntoView(range.from, { y: "center" }),
    });
    view.focus();
  };
  const select = (edit: AgentEdit) => {
    const range = store.range(edit);
    if (!range || selectRange?.(range.from, range.to)) return;
    selectInEditor(range);
  };
  /** エディタのカーソル（選択の始まり）。 */
  const cursor = () => view?.state.selection.main.from ?? null;
  const presence = createAgentPresence();
  const panel = createAgentEditsPanel({
    onSelect: select,
    onConfirmAll: () => store.confirmAll(),
    onConfirm: (edit) => confirm(edit.editId),
    onRevert: (edit) => revert(edit.editId),
    onEscape: () => (focusEditor ? focusEditor() : view?.focus()),
  });
  host.statusBar.append(presence.element);
  host.side.append(panel.element);
  store.subscribe(() => {
    presence.render(store.connected());
    panel.render(store.edits());
  });

  return {
    store,
    extension: agentEditsExtension(store, doc, { confirm, revert }),
    revert,
    confirm,
    focusList: () => panel.focusFirst(),
    menuState() {
      const at = cursor();
      return at === null
        ? { next: false, confirm: false, revert: false }
        : agentEditMenuState(store, at);
    },
    run(command) {
      const at = cursor();
      if (at === null) return;
      if (command === "next" || command === "previous") {
        const target = navigationTarget(store, at, command === "next");
        if (target) selectInEditor(target.range);
        return;
      }
      const edit = cursorEdit(store, at);
      if (!edit) return;
      if (command === "confirm") confirm(edit.editId);
      else if (edit.status === "変更済み") announce(REVERT_BLOCKED_MESSAGE);
      else revert(edit.editId);
    },
    lineOf(edit) {
      const range = store.range(edit);
      if (!range || !view) return null;
      const doc = view.state.doc;
      return doc.lineAt(Math.min(range.from, doc.length)).number;
    },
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
