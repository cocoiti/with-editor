import { type Extension, StateEffect } from "@codemirror/state";
import {
  closeHoverTooltips,
  Decoration,
  type DecorationSet,
  EditorView,
  hoverTooltip,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import type * as Y from "yjs";
import { createEditActions, type EditActionHandlers } from "./actions";
import { HIGHLIGHT_ALPHA, withAlpha } from "./colors";
import { rowLabel, tooltipTitle } from "./format";
import type { AgentEdit, AgentEditsStore } from "./store";

/** 範囲の位置を正本（Yjs）から読み直す。 */
const refresh = StateEffect.define<null>();

/** 強調する区間。区間ごとに、覆っている強調のうち一番新しい編集。 */
export interface HighlightSegment {
  from: number;
  to: number;
  edit: AgentEdit;
}

/**
 * 強調する編集（古い順）とその範囲から、重ならない区間を作る。範囲が重なるところは、新しい編集の強調を上にする
 * （docs/spec/agent-edits.md の「強調」）。位置の順に並べて返す。
 */
export function highlightSegments(
  ranges: readonly { edit: AgentEdit; from: number; to: number }[],
): HighlightSegment[] {
  const points = [...new Set(ranges.flatMap((r) => [r.from, r.to]))].sort((a, b) => a - b);
  const segments: HighlightSegment[] = [];
  for (let i = 0; i + 1 < points.length; i += 1) {
    const [from, to] = [points[i], points[i + 1]];
    let top: AgentEdit | null = null;
    for (const r of ranges) {
      if (r.from <= from && to <= r.to && (!top || r.edit.order > top.order)) top = r.edit;
    }
    if (!top) continue;
    const last = segments.at(-1);
    if (last && last.edit === top && last.to === from) last.to = to;
    else segments.push({ from, to, edit: top });
  }
  return segments;
}

class AgentCursorWidget extends WidgetType {
  constructor(
    readonly name: string,
    readonly color: string,
  ) {
    super();
  }

  eq(other: AgentCursorWidget) {
    return other.name === this.name && other.color === this.color;
  }

  toDOM() {
    const cursor = document.createElement("span");
    cursor.className = "agent-cursor";
    cursor.style.backgroundColor = this.color;
    cursor.setAttribute("aria-hidden", "true");
    const label = document.createElement("span");
    label.className = "agent-cursor-label";
    label.textContent = this.name;
    label.style.backgroundColor = this.color;
    cursor.append(label);
    return cursor;
  }

  ignoreEvent() {
    return true;
  }
}

/** 強調の上に浮かぶ枠の中身。`render` で、状態が変わっていたらボタンと文言を出し直す。 */
export function createTooltipContent(
  edit: AgentEdit,
  handlers: EditActionHandlers,
): { dom: HTMLElement; render(): void } {
  const dom = document.createElement("div");
  dom.className = "agent-edit-tooltip";
  // 読み上げでは、一覧の行と同じ名前のまとまりにする（docs/spec/agent-edits.md の「強調」）。
  dom.setAttribute("role", "group");
  const title = document.createElement("div");
  title.className = "agent-edit-tooltip-title";
  title.textContent = tooltipTitle(edit);
  const actions = document.createElement("div");
  actions.className = "agent-edit-tooltip-actions";
  dom.append(title, actions);
  let shown: AgentEdit["status"] | null = null;
  const render = () => {
    // 押している間に作り直さないよう、状態が変わったときだけ作り直す。
    if (shown === edit.status) return;
    shown = edit.status;
    dom.setAttribute("aria-label", rowLabel(edit));
    const content = createEditActions(edit, handlers);
    actions.replaceChildren(...(content ? [content] : []));
  };
  render();
  return { dom, render };
}

/**
 * エージェントの編集の強調・カーソル・浮かぶ枠（docs/spec/agent-edits.md）を出すエディタの拡張。
 * 位置は `doc`（エディタがつないでいる `Y.Doc`）の相対位置から読む。エディタで文字が変わったときは今の飾りの
 * 位置をずらし、Yjs のトランザクションのあとに正本から読み直す（エディタの変更が Yjs に入るのはその後のため）。
 */
export function agentEditsExtension(
  store: AgentEditsStore,
  doc: Y.Doc,
  { confirm, revert }: { confirm(editId: string): void; revert(editId: string): void },
): Extension {
  const build = (length: number): DecorationSet => {
    const ranges = store.highlighted().flatMap((edit) => {
      const range = store.range(edit);
      if (!range) return [];
      const from = Math.min(range.from, length);
      const to = Math.min(range.to, length);
      return from < to ? [{ edit, from, to }] : [];
    });
    const decorations = highlightSegments(ranges).map(({ from, to, edit }) =>
      Decoration.mark({
        class: "agent-edit-highlight",
        attributes: {
          style: `background-color: ${withAlpha(edit.color, HIGHLIGHT_ALPHA)}`,
          "data-edit-id": edit.editId,
        },
      }).range(from, to),
    );
    for (const cursor of store.cursors()) {
      // 範囲の終わりは前の文字に、消した位置は後ろの文字に付く。
      decorations.push(
        Decoration.widget({
          widget: new AgentCursorWidget(cursor.name, cursor.color),
          side: cursor.point ? 1 : -1,
        }).range(Math.min(cursor.pos, length)),
      );
    }
    return Decoration.set(decorations, true);
  };

  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      private scheduled = false;
      private destroyed = false;
      private readonly unsubscribe: () => void;
      // 編集がなければ読み直すものがない。
      private readonly onTransaction = () => {
        if (store.edits().length > 0) this.schedule();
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

  const tooltip = hoverTooltip((view, pos, side) => {
    let top: { edit: AgentEdit; from: number; to: number } | null = null;
    for (const edit of store.highlighted()) {
      const range = store.range(edit);
      if (!range || range.from >= range.to) continue;
      const inside =
        (range.from < pos && pos < range.to) ||
        (pos === range.from && side > 0) ||
        (pos === range.to && side < 0);
      if (inside && (!top || edit.order > top.edit.order)) top = { edit, ...range };
    }
    if (!top) return null;
    const { edit } = top;
    return {
      pos: top.from,
      end: top.to,
      above: true,
      create: () => {
        const close = () => view.dispatch({ effects: closeHoverTooltips });
        const content = createTooltipContent(edit, {
          onConfirm: () => {
            confirm(edit.editId);
            close();
          },
          onRevert: () => {
            revert(edit.editId);
            close();
          },
        });
        // 開いている間に範囲が変わったら（変更済み・元に戻った）、ボタンと文言を出し直す。
        return { dom: content.dom, update: () => content.render() };
      },
    };
  });

  return [plugin, tooltip];
}
