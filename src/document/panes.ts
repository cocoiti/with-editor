/**
 * F6・Shift+F6 で移る欄（docs/spec/app.md の「欄を移る（F6）」）。並びは配置に合わせ、出していない・中身がない欄は
 * 入れない。
 */
export interface Pane {
  /** 欄の名前（`editor` はフォーカスがどの欄にもないときに移る先）。 */
  readonly name: string;
  /** 欄の要素。フォーカスのある要素がこの中にあれば、この欄にいる。 */
  readonly container: HTMLElement;
  /** 欄に移ったときにフォーカスを置く。 */
  focus(): void;
}

/** F6 を押した（Shift なしで修飾キーなし）なら前に進む `true`、Shift+F6 なら `false`。ほかは `null`。 */
export function paneShortcut(
  event: Pick<KeyboardEvent, "metaKey" | "ctrlKey" | "altKey" | "shiftKey" | "key">,
): boolean | null {
  if (event.key !== "F6" || event.metaKey || event.ctrlKey || event.altKey) return null;
  return !event.shiftKey;
}

/**
 * フォーカスのある要素 `active` から、次（`forward`）・前の欄を選ぶ。最後の欄の次は最初の欄に、最初の欄の前は最後の欄に
 * 回る。どの欄にもいないときは、エディタの欄に、なければ最初の欄に移る（Shift+F6 も同じ）。欄がなければ `null`。
 */
export function nextPane(
  panes: readonly Pane[],
  active: Element | null,
  forward: boolean,
): Pane | null {
  if (panes.length === 0) return null;
  // 欄が入れ子のとき（エディタの欄の中のプレビューの欄）は、内側の欄にいるとみなす。
  const current = panes.reduce<number>((found, pane, index) => {
    if (!active || !pane.container.contains(active)) return found;
    if (found >= 0 && !panes[found].container.contains(pane.container)) return found;
    return index;
  }, -1);
  if (current < 0) return panes.find((pane) => pane.name === "editor") ?? panes[0];
  const step = forward ? 1 : panes.length - 1;
  return panes[(current + step) % panes.length];
}
