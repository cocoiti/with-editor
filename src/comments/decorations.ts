import { type Extension, StateEffect } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";
import type * as Y from "yjs";
import type { CommentsStore } from "./store";

/** 範囲の位置を正本（Yjs）から読み直す。 */
const refresh = StateEffect.define<null>();

/** 強調の要素のクラス。選んでいるスレッド（と入力中の仮の範囲）には {@link SELECTED_CLASS} も付ける。 */
export const HIGHLIGHT_CLASS = "comment-highlight";
export const SELECTED_CLASS = "comment-highlight-selected";

/** 強調する区間。重なるところは 1 つの区間にまとめ、覆うどれかが選ばれていれば濃くする。 */
export interface CommentSegment {
  from: number;
  to: number;
  selected: boolean;
}

/** 範囲（重なってよい）から、重ならない区間を位置の順に作る。 */
export function commentSegments(
  ranges: readonly { from: number; to: number; selected: boolean }[],
): CommentSegment[] {
  const points = [...new Set(ranges.flatMap((r) => [r.from, r.to]))].sort((a, b) => a - b);
  const segments: CommentSegment[] = [];
  for (let i = 0; i + 1 < points.length; i += 1) {
    const [from, to] = [points[i], points[i + 1]];
    const covering = ranges.filter((r) => r.from <= from && to <= r.to);
    if (covering.length === 0) continue;
    const selected = covering.some((r) => r.selected);
    const last = segments.at(-1);
    if (last && last.to === from && last.selected === selected) last.to = to;
    else segments.push({ from, to, selected });
  }
  return segments;
}

/**
 * コメントの範囲の強調（docs/spec/comments.md の「範囲の強調」）を出すエディタの拡張。`open` で範囲のあるスレッドと、
 * 入力中の仮の範囲に、背景（system yellow の不透明度 0.25、選んでいるものは 0.45）と 2px の下線を付ける（色は CSS）。
 * エージェントの編集の強調より内側に描くよう、エージェントの編集の拡張より前に置く（重なるところはエージェントの
 * 編集の背景の上に下線だけを重ねる。CSS）。強調を押すと `onClick` にそのスレッドを渡す（カーソルはふつうに置く）。
 */
export function commentsExtension(
  store: CommentsStore,
  doc: Y.Doc,
  { onClick }: { onClick(threadId: string): void },
): Extension {
  const build = (length: number): DecorationSet => {
    const ranges = store.highlighted().map(({ thread, range }) => ({
      from: Math.min(range.from, length),
      to: Math.min(range.to, length),
      selected: thread.threadId === store.selected,
    }));
    const draft = store.draftRange();
    if (draft) ranges.push({ from: draft.from, to: Math.min(draft.to, length), selected: true });
    const decorations = commentSegments(ranges.filter((r) => r.from < r.to)).map(
      ({ from, to, selected }) =>
        Decoration.mark({
          class: selected ? `${HIGHLIGHT_CLASS} ${SELECTED_CLASS}` : HIGHLIGHT_CLASS,
        }).range(from, to),
    );
    return Decoration.set(decorations, true);
  };

  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      private scheduled = false;
      private destroyed = false;
      private readonly unsubscribe: () => void;
      private readonly onTransaction = () => {
        if (store.threads().length === 0 && !store.draft) return;
        store.checkRanges();
        this.schedule();
      };

      constructor(private readonly view: EditorView) {
        this.decorations = build(view.state.doc.length);
        this.unsubscribe = store.subscribe(() => this.schedule());
        doc.on("afterTransaction", this.onTransaction);
      }

      /** 今の更新が終わってから読み直す（更新の途中では次の更新を入れられない）。 */
      schedule() {
        if (this.scheduled) return;
        this.scheduled = true;
        queueMicrotask(() => {
          this.scheduled = false;
          if (!this.destroyed) this.view.dispatch({ effects: refresh.of(null) });
        });
      }

      update(update: ViewUpdate) {
        if (update.transactions.some((tr) => tr.effects.some((e) => e.is(refresh)))) {
          this.decorations = build(update.state.doc.length);
        } else if (update.docChanged) {
          this.decorations = this.decorations.map(update.changes);
        }
      }

      destroy() {
        this.destroyed = true;
        this.unsubscribe();
        doc.off("afterTransaction", this.onTransaction);
      }
    },
    { decorations: (v) => v.decorations },
  );

  const click = EditorView.domEventHandlers({
    click(event, view) {
      if (event.button !== 0) return false;
      const target = event.target instanceof Element ? event.target : null;
      const mark = target?.closest(`.${HIGHLIGHT_CLASS}`);
      if (!mark) return false;
      // 強調の区間は範囲の端ごとに分けてあり、区間の中はどこでも覆うスレッドが同じなので、区間の始まりで探す。
      const thread = store.at(view.posAtDOM(mark, 0));
      if (thread) onClick(thread.threadId);
      // カーソルはエディタのふつうの押した動きで置く。
      return false;
    },
  });

  return [plugin, click];
}
