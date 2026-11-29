import type { Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import * as Y from "yjs";
import { errorMessage } from "../app/backend";
import type { WindowListen } from "../editor/edit-menu";
import {
  COMMENT_CHANGED,
  type CommentsBackend,
  type DocumentThread,
  type ThreadPayload,
} from "./backend";
import { commentsExtension } from "./decorations";
import { RANGE_GONE_ERROR, sendErrorText } from "./format";
import { type CommentsPanel, createCommentsPanel } from "./panel";
import { type CommentsStore, createCommentsStore, draftFor } from "./store";

export interface CommentsUiOptions {
  listen: WindowListen;
  backend: CommentsBackend;
  /** 右の欄を「コメント」にして出す（このタブを選んでいるときだけ効く）。 */
  reveal(): void;
  /** エディタを隠しているか（表で表示・プレビューだけを表示。その間は「コメントを追加」を出さない）。 */
  isEditorHidden(): boolean;
  /** 画面で打ったばかりの変更を本体に送り切る（付ける範囲の文字を本体が辿れるように）。 */
  flush(): Promise<unknown>;
}

export interface CommentsUi {
  readonly store: CommentsStore;
  readonly panel: CommentsPanel;
  /** エディタに入れる拡張（範囲の強調と、強調を押したとき）。エージェントの編集の拡張より前に置く。 */
  readonly extension: Extension;
  /** 今の選択に「コメントを追加」できるか（文字を選んでいて、表で表示していない）。 */
  canAdd(): boolean;
  /** 「コメントを追加」: 主な選択の範囲に新しいスレッドの入力欄を出す。できなければ何もしない。 */
  startNew(): void;
  /** 本体からのイベントを受け取り、本体につないで今のスレッドを受け取る。戻り値で受け取るのをやめる。 */
  connect(view: EditorView): Promise<() => void>;
}

/**
 * タブの文書の、コメントの画面（docs/spec/comments.md の「画面」）。右の欄の「コメント」の中身（`host`）に札の
 * 並びと入力欄を入れ、エディタに範囲の強調を出す。操作は本体に頼み、本体から届いたスレッドで出し直す。
 */
export function createCommentsUi(
  host: HTMLElement,
  doc: Y.Doc,
  ytext: Y.Text,
  { listen, backend, reveal, isEditorHidden, flush }: CommentsUiOptions,
): CommentsUi {
  const store = createCommentsStore(doc, ytext);
  let view: EditorView | null = null;

  const scrollTo = (threadId: string) => {
    const thread = store.thread(threadId);
    if (!view || !thread || isEditorHidden()) return;
    const range = store.range(thread);
    // 範囲は選ばず、カーソルも動かさない。範囲がなくなったスレッドはスクロールしない。
    if (range) view.dispatch({ effects: EditorView.scrollIntoView(range.from, { y: "center" }) });
  };

  /** 本体への頼みの結果。失敗したら出す文を返す。 */
  const attempt = async (
    action: () => Promise<ThreadPayload>,
    describe: (reason: string) => string,
  ): Promise<string | null> => {
    try {
      store.upsert(await action());
      return null;
    } catch (error) {
      return describe(errorMessage(error));
    }
  };

  const focusEditor = () => {
    if (!isEditorHidden()) view?.focus();
  };

  const panel = createCommentsPanel({
    onSelect(threadId) {
      store.select(threadId);
      scrollTo(threadId);
    },
    onDeselect: () => store.select(null),
    onResolve: (threadId) => attempt(() => backend.resolve(threadId), sendErrorText),
    onReopen: (threadId) => attempt(() => backend.reopen(threadId), sendErrorText),
    onReply: (threadId, text) => attempt(() => backend.reply(threadId, text), sendErrorText),
    async onSubmitNew(text) {
      const draft = store.draft;
      const range = store.draftRange();
      if (!draft || !range) return RANGE_GONE_ERROR;
      await flush();
      let created: ThreadPayload;
      try {
        created = await backend.add(
          Y.encodeRelativePosition(draft.start),
          Y.encodeRelativePosition(draft.end),
          text,
        );
      } catch (error) {
        // 本体のエラーの文（上限など）をそのまま出す。
        return errorMessage(error);
      }
      store.upsert(created);
      store.setDraft(null);
      panel.closeComposer();
      store.select(created.threadId);
      focusEditor();
      return null;
    },
    onCancelNew() {
      store.setDraft(null);
      panel.closeComposer();
      render();
      focusEditor();
    },
  });
  host.append(panel.element);

  const render = () => panel.render(store.ordered(), store.selected);
  store.subscribe(render);
  render();

  const canAdd = () => !!view && !isEditorHidden() && !view.state.selection.main.empty;

  return {
    store,
    panel,
    extension: commentsExtension(store, doc, {
      onClick(threadId) {
        store.select(threadId);
        reveal();
        panel.scrollToCard(threadId);
      },
    }),
    canAdd,
    startNew() {
      if (!view || !canAdd()) return;
      // 選択が複数あるときは、主な選択（最後に作った選択）の範囲に付ける。
      const { from, to } = view.state.selection.main;
      const draft = draftFor(ytext, from, to);
      store.setDraft(draft);
      panel.openComposer(draft.quotedText);
      panel.composer.showError(null);
      reveal();
      panel.composer.focus();
    },
    async connect(editorView) {
      view = editorView;
      const unlisten = await listen(COMMENT_CHANGED, (payload) =>
        store.upsert((payload as DocumentThread).thread),
      );
      try {
        store.load(await backend.connect());
      } catch (error) {
        // つなげなくても文書は編集できる。届いたイベントだけで出す。
        console.error("コメントを本体から受け取れません", error);
      }
      return () => {
        unlisten();
        view = null;
      };
    },
  };
}
