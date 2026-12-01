import {
  SearchQuery,
  closeSearchPanel,
  findNext,
  findPrevious,
  getSearchQuery,
  gotoLine,
  openSearchPanel,
  search,
  searchPanelOpen,
  selectMatches,
  selectNextOccurrence,
  selectSelectionMatches,
  setSearchQuery,
} from "@codemirror/search";
import {
  EditorSelection,
  EditorState,
  type Extension,
  StateEffect,
  StateField,
} from "@codemirror/state";
import {
  EditorView,
  type Command,
  type KeyBinding,
  type Panel,
  type ViewUpdate,
  keymap,
  runScopeHandlers,
} from "@codemirror/view";
import { t } from "../i18n";
import { isNotifyAgentKey } from "../chat/notify";

/**
 * CodeMirror の文言（`EditorState.phrases`）の日本語。検索・置換の欄の文言は docs/spec/editor.md の「検索」。
 * 読み上げの文言と「行へ移動」も合わせて訳す。
 */
export const editorPhrases: Record<string, string> = {
  Find: t("editor.search.find"),
  Replace: t("editor.search.replaceField"),
  next: t("editor.search.next"),
  previous: t("editor.search.previous"),
  all: t("editor.search.selectAll"),
  replace: t("editor.search.replace"),
  "replace all": t("editor.search.replaceAll"),
  "match case": t("editor.search.matchCase"),
  regexp: t("editor.search.regexp"),
  "by word": t("editor.search.byWord"),
  close: t("editor.search.close"),
  "current match": t("editor.search.currentMatch"),
  "on line": t("editor.search.onLine"),
  "replaced match on line $": t("editor.search.replacedOnLine"),
  "replaced $ matches": t("editor.search.replacedCount"),
  "Go to line": t("editor.search.goToLine"),
  go: t("editor.search.go"),
};

/** 一致の数を数える上限（docs/spec/editor.md の「一致の数」）。これを超えたら `9999+` と出す。 */
export const MATCH_COUNT_LIMIT = 9999;

/** 一致がないときの一致の数の文言。 */
export const NO_MATCH_LABEL = t("editor.search.noMatch");

/** 一致の数。数えた結果が上限を超えたら `capped`（`total` は上限）。 */
export interface MatchCount {
  total: number;
  capped: boolean;
  /** 今選んでいる範囲が一致なら、その一致の番号（文書の先頭から 1 から）。上限より後ろの一致・一致でなければ `null`。 */
  current: number | null;
}

/** 検索の入力が空でなく、正規表現も正しいか（検索できるか）。 */
function searchable(query: SearchQuery): boolean {
  return query.search !== "" && query.valid;
}

/**
 * `state` の文書の中の `query` の一致を、上限（{@link MATCH_COUNT_LIMIT}）を 1 つ超えるまで数える。
 * 検索の入力が空・正規表現が正しくないときは `null`。
 */
export function countMatches(state: EditorState, query: SearchQuery): MatchCount | null {
  if (!searchable(query)) return null;
  const { from, to } = state.selection.main;
  const cursor = query.getCursor(state);
  let total = 0;
  let current: number | null = null;
  for (let next = cursor.next(); !next.done; next = cursor.next()) {
    total += 1;
    if (total > MATCH_COUNT_LIMIT) return { total: MATCH_COUNT_LIMIT, capped: true, current };
    if (next.value.from === from && next.value.to === to) current = total;
  }
  return { total, capped: false, current };
}

/** 一致の数の欄に出す文言（`3/12`・`?/12`・`1/9999+`・`一致なし`。数えないときは空）。 */
export function matchCountLabel(count: MatchCount | null): string {
  if (!count) return "";
  if (count.total === 0) return NO_MATCH_LABEL;
  const total = count.capped ? `${MATCH_COUNT_LIMIT}+` : String(count.total);
  return `${count.current ?? "?"}/${total}`;
}

/**
 * 正規表現の一致 `match` に入れる置換の文字。`$1`〜`$9` を括弧の部分（一致に加わらなかった括弧は空）、`$&` を
 * 一致した文字全体、`$$` を `$` にする。括弧の数を超える `$n` はそのまま残す。
 */
export function expandReplacement(replace: string, match: RegExpExecArray): string {
  return replace.replace(/\$([$&1-9])/g, (whole, ref: string) => {
    if (ref === "$") return "$";
    if (ref === "&") return match[0];
    const n = Number(ref);
    return n < match.length ? (match[n] ?? "") : whole;
  });
}

interface Match {
  from: number;
  to: number;
  match?: RegExpExecArray;
}

/** `from` から後ろの最初の一致。 */
function firstMatch(state: EditorState, query: SearchQuery, from = 0): Match | null {
  const next = query.getCursor(state, from).next();
  return next.done ? null : (next.value as Match);
}

/** 一致 `match` に入れる文字（正規表現でなければ置換の入力をそのまま）。 */
function replacementFor(query: SearchQuery, match: Match): string {
  return query.regexp && match.match
    ? expandReplacement(query.replace, match.match)
    : query.replace;
}

/** 置換の前後で呼ぶ。置換を、続けて打った文字と 1 回の取り消しにまとめないようにする。 */
export type StopCapturing = () => void;

/**
 * 「置換」（docs/spec/editor.md の「置換」）。今選んでいる範囲が一致ならそれを、でなければ選択範囲の後ろの最初の
 * 一致（なければ文書の先頭から最初の一致）を置換の入力に置き換え、その後ろの次の一致を選ぶ。
 */
export function replaceNextMatch(
  view: EditorView,
  stopCapturing: StopCapturing = () => {},
): boolean {
  const { state } = view;
  const query = getSearchQuery(state);
  if (!searchable(query) || state.readOnly) return false;
  const { from, to } = state.selection.main;
  const atSelection = firstMatch(state, query, from);
  const target =
    atSelection && atSelection.from === from && atSelection.to === to
      ? atSelection
      : (firstMatch(state, query, to) ?? firstMatch(state, query));
  if (!target) return false;
  const insert = replacementFor(query, target);
  const changes = state.changes({ from: target.from, to: target.to, insert });
  const after = state.update({ changes }).state;
  const end = target.from + insert.length;
  const next = firstMatch(after, query, end) ?? firstMatch(after, query);
  const selection = next ? EditorSelection.single(next.from, next.to) : EditorSelection.cursor(end);
  stopCapturing();
  view.dispatch({
    changes,
    selection,
    scrollIntoView: true,
    effects: EditorView.announce.of(
      state.phrase("replaced match on line $", state.doc.lineAt(target.from).number),
    ),
    userEvent: "input.replace",
  });
  stopCapturing();
  return true;
}

/**
 * 「すべて置換」。文書の中のすべての一致を置換の入力に置き換え（1 回の取り消しで戻る）、置き換えたあとの最後の箇所の
 * 後ろにカーソルを置く。
 */
export function replaceAllMatches(
  view: EditorView,
  stopCapturing: StopCapturing = () => {},
): boolean {
  const { state } = view;
  const query = getSearchQuery(state);
  if (!searchable(query) || state.readOnly) return false;
  const specs: { from: number; to: number; insert: string }[] = [];
  const cursor = query.getCursor(state);
  for (let next = cursor.next(); !next.done; next = cursor.next()) {
    const match = next.value as Match;
    specs.push({ from: match.from, to: match.to, insert: replacementFor(query, match) });
  }
  const last = specs.at(-1);
  if (!last) return false;
  const changes = state.changes(specs);
  stopCapturing();
  view.dispatch({
    changes,
    selection: EditorSelection.cursor(changes.mapPos(last.to, 1)),
    scrollIntoView: true,
    effects: EditorView.announce.of(state.phrase("replaced $ matches", specs.length)),
    userEvent: "input.replace.all",
  });
  stopCapturing();
  return true;
}

/** 置換の欄を出すかどうか（検索の欄の下）。 */
const setReplaceShown = StateEffect.define<boolean>();
const replaceShown = StateField.define<boolean>({
  create: () => false,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setReplaceShown)) value = effect.value;
    return value;
  },
});

/** 検索の欄の検索の入力欄。欄が閉じていれば `null`。 */
function searchInput(view: EditorView): HTMLInputElement | null {
  return view.dom.querySelector<HTMLInputElement>(".cm-search input[name=search]");
}

/** `query` の検索の入力だけを `text` にした検索（切り替えと置換の入力は保つ）。 */
function withSearch(query: SearchQuery, text: string): SearchQuery {
  return new SearchQuery({
    search: text,
    replace: query.replace,
    caseSensitive: query.caseSensitive,
    regexp: query.regexp,
    wholeWord: query.wholeWord,
    literal: true,
  });
}

/**
 * 「検索…」（`withReplace` が偽）・「検索と置換…」。欄を出して検索の入力欄にフォーカスを移し、入力全体を選ぶ。
 * 選択範囲が空でなく 1 行の中なら、その文字を検索の入力にする。「検索…」は、置換の欄が出ていれば出したままにする。
 */
export function openFind(view: EditorView, withReplace: boolean): boolean {
  const { state } = view;
  const previous = getSearchQuery(state);
  const sel = state.selection.main;
  const oneLine =
    !sel.empty && state.doc.lineAt(sel.from).number === state.doc.lineAt(sel.to).number;
  const query = oneLine ? withSearch(previous, state.sliceDoc(sel.from, sel.to)) : previous;
  const showReplace = withReplace || (searchPanelOpen(state) && state.field(replaceShown));
  view.dispatch({ effects: setReplaceShown.of(showReplace) });
  openSearchPanel(view);
  // CodeMirror は選択範囲の文字（複数の行でも）で入力を置き換え、置換の入力を捨てるので、決めた検索に戻す。
  if (!getSearchQuery(view.state).eq(query)) view.dispatch({ effects: setSearchQuery.of(query) });
  const input = searchInput(view);
  if (input) {
    input.focus();
    input.select();
  }
  return true;
}

/** 「次を検索」。欄が閉じていても、最後に検索した入力で次の一致を選ぶ。まだ検索していなければ何もしない。 */
export const findNextMatch: Command = (view) => {
  if (searchable(getSearchQuery(view.state))) findNext(view);
  return true;
};

/** 「前を検索」。 */
export const findPreviousMatch: Command = (view) => {
  if (searchable(getSearchQuery(view.state))) findPrevious(view);
  return true;
};

/** 「選択部分を検索に使用」。選択範囲の文字を検索の入力にする。欄は開かず、フォーカスも動かさない。 */
export const useSelectionForFind: Command = (view) => {
  const { state } = view;
  const sel = state.selection.main;
  if (sel.empty) return true;
  const query = withSearch(getSearchQuery(state), state.sliceDoc(sel.from, sel.to));
  if (!query.eq(getSearchQuery(state))) view.dispatch({ effects: setSearchQuery.of(query) });
  return true;
};

/** 欄を閉じてフォーカスをエディタに戻す（検索・置換の入力は保つ）。 */
const closeFind: Command = (view) => {
  const closed = closeSearchPanel(view);
  if (closed) view.focus();
  return closed;
};

function element<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Record<string, string>,
  children: (Node | string)[] = [],
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) {
    el.setAttribute(name, value);
  }
  el.append(...children);
  return el;
}

/** IME で変換している間のキー（Safari は変換を確定した Enter を keyCode 229 で送る）。 */
function composing(event: KeyboardEvent): boolean {
  return event.isComposing || event.keyCode === 229;
}

/**
 * 検索の欄と、その下の置換の欄（docs/spec/editor.md の「検索」）。部品・クラス名は CodeMirror の既定の欄に合わせ、
 * 検索の入力欄の右に一致の数を出す。置換の欄は「検索と置換…」で出したときだけ DOM に入れる。
 */
class FindPanel implements Panel {
  readonly dom: HTMLElement;
  readonly top = true;
  private query: SearchQuery;
  private readonly searchField: HTMLInputElement;
  private readonly replaceField: HTMLInputElement;
  private readonly caseField: HTMLInputElement;
  private readonly reField: HTMLInputElement;
  private readonly wordField: HTMLInputElement;
  private readonly count: HTMLElement;
  private readonly replaceRow: HTMLElement;

  constructor(
    private readonly view: EditorView,
    private readonly stopCapturing: StopCapturing,
  ) {
    this.query = getSearchQuery(view.state);
    const phrase = (text: string) => view.state.phrase(text);
    const commit = () => this.commit();
    const textField = (name: string, label: string, value: string, main: boolean) => {
      const field = element("input", {
        class: "cm-textfield",
        name,
        form: "",
        placeholder: label,
        "aria-label": label,
        ...(main ? { "main-field": "true" } : {}),
      });
      field.value = value;
      field.addEventListener("change", commit);
      field.addEventListener("keyup", commit);
      return field;
    };
    this.searchField = textField("search", phrase("Find"), this.query.search, true);
    this.replaceField = textField("replace", phrase("Replace"), this.query.replace, false);

    const checkbox = (name: string, checked: boolean) => {
      const box = element("input", { type: "checkbox", name, form: "" });
      box.checked = checked;
      box.addEventListener("change", commit);
      return box;
    };
    this.caseField = checkbox("case", this.query.caseSensitive);
    this.reField = checkbox("re", this.query.regexp);
    this.wordField = checkbox("word", this.query.wholeWord);

    const button = (name: string, label: string, run: () => void) => {
      const btn = element("button", { class: "cm-button", name, type: "button" }, [label]);
      btn.addEventListener("click", run);
      return btn;
    };
    const close = element(
      "button",
      { name: "close", type: "button", "aria-label": phrase("close") },
      ["×"],
    );
    close.addEventListener("click", () => closeFind(view));
    this.count = element("span", { class: "cm-search-count", "aria-live": "polite" });
    this.replaceRow = element("div", { class: "cm-search-replace" }, [
      this.replaceField,
      button("replace", phrase("replace"), () => this.replaceNext()),
      button("replaceAll", phrase("replace all"), () => this.replaceAll()),
    ]);

    this.dom = element("div", { class: "cm-search" }, [
      this.searchField,
      this.count,
      button("next", phrase("next"), () => findNextMatch(view)),
      button("prev", phrase("previous"), () => findPreviousMatch(view)),
      button("select", phrase("all"), () => selectMatches(view)),
      element("label", {}, [this.caseField, phrase("match case")]),
      element("label", {}, [this.reField, phrase("regexp")]),
      element("label", {}, [this.wordField, phrase("by word")]),
      close,
    ]);
    this.dom.addEventListener("keydown", (event) => this.keydown(event));
    this.showReplace(view.state.field(replaceShown));
    this.updateCount();
  }

  mount(): void {
    this.searchField.select();
  }

  update(update: ViewUpdate): void {
    let queryChanged = false;
    for (const tr of update.transactions) {
      for (const effect of tr.effects) {
        if (effect.is(setSearchQuery)) {
          queryChanged = true;
          if (!effect.value.eq(this.query)) this.setQuery(effect.value);
        }
        if (effect.is(setReplaceShown)) this.showReplace(effect.value);
      }
    }
    if (queryChanged || update.docChanged || update.selectionSet) this.updateCount();
  }

  private showReplace(shown: boolean): void {
    if (shown && !this.replaceRow.isConnected) this.dom.append(this.replaceRow);
    else if (!shown) this.replaceRow.remove();
  }

  private updateCount(): void {
    const label = matchCountLabel(countMatches(this.view.state, getSearchQuery(this.view.state)));
    if (this.count.textContent !== label) this.count.textContent = label;
  }

  private commit(): void {
    const query = new SearchQuery({
      search: this.searchField.value,
      replace: this.replaceField.value,
      caseSensitive: this.caseField.checked,
      regexp: this.reField.checked,
      wholeWord: this.wordField.checked,
      literal: true,
    });
    if (!query.eq(this.query)) {
      this.query = query;
      this.view.dispatch({ effects: setSearchQuery.of(query) });
    }
  }

  private replaceNext(): void {
    this.commit();
    replaceNextMatch(this.view, this.stopCapturing);
  }

  private replaceAll(): void {
    this.commit();
    replaceAllMatches(this.view, this.stopCapturing);
  }

  private setQuery(query: SearchQuery): void {
    this.query = query;
    this.searchField.value = query.search;
    this.replaceField.value = query.replace;
    this.caseField.checked = query.caseSensitive;
    this.reField.checked = query.regexp;
    this.wordField.checked = query.wholeWord;
  }

  private keydown(event: KeyboardEvent): void {
    // IME で変換している間の Enter・Esc は変換の確定・取り消しにする。Safari（WKWebView）では変換を Enter で確定した
    // ときに key が "Enter"・keyCode が 229 の keydown が来るので、key ではなく keyCode で Enter を見る。
    if (composing(event)) return;
    // Cmd+Shift+Enter はメニューの「エージェントに知らせる」に任せる（検索・置換しない）。
    if (isNotifyAgentKey(event)) return;
    if (runScopeHandlers(this.view, event, "search-panel")) {
      event.preventDefault();
    } else if (event.keyCode === 13 && event.target === this.searchField) {
      event.preventDefault();
      this.commit();
      (event.shiftKey ? findPreviousMatch : findNextMatch)(this.view);
    } else if (event.keyCode === 13 && event.target === this.replaceField) {
      event.preventDefault();
      if (event.metaKey || event.ctrlKey) this.replaceAll();
      else this.replaceNext();
    }
  }
}

/** 検索のキー（メニューの「編集」の「検索」の項目と同じ動き。前に文書のウィンドウがあればメニューが先に受ける）。 */
const findKeymap: readonly KeyBinding[] = [
  { key: "Mod-f", run: (view) => openFind(view, false), scope: "editor search-panel" },
  { key: "Mod-Alt-f", run: (view) => openFind(view, true), scope: "editor search-panel" },
  {
    key: "Mod-g",
    run: findNextMatch,
    shift: findPreviousMatch,
    scope: "editor search-panel",
    preventDefault: true,
  },
  {
    key: "F3",
    run: findNextMatch,
    shift: findPreviousMatch,
    scope: "editor search-panel",
    preventDefault: true,
  },
  { key: "Mod-e", run: useSelectionForFind, preventDefault: true },
  { key: "Escape", run: closeFind, scope: "editor search-panel" },
  { key: "Mod-Shift-l", run: selectSelectionMatches },
  { key: "Mod-Alt-g", run: gotoLine },
  { key: "Mod-d", run: selectNextOccurrence, preventDefault: true },
];

const findTheme = EditorView.baseTheme({
  ".cm-search-count": {
    display: "inline-block",
    minWidth: "4.5em",
    margin: "0 0.4em",
    fontSize: "80%",
    opacity: "0.75",
    fontVariantNumeric: "tabular-nums",
  },
  ".cm-search-replace": { marginTop: "2px" },
});

export interface EditorSearchOptions {
  /** 置換の前後で呼ぶ（人間の取り消しの履歴のまとまりを区切る）。 */
  stopCapturing?: StopCapturing;
}

/**
 * 検索と置換（docs/spec/editor.md の「検索」）と、欄の日本語の文言。検索・置換の入力は書いたとおりの文字で探し・
 * 入れる（`\n` などを読み替えない）。
 */
export function editorSearch({ stopCapturing = () => {} }: EditorSearchOptions = {}): Extension {
  return [
    search({ top: true, literal: true, createPanel: (view) => new FindPanel(view, stopCapturing) }),
    replaceShown,
    keymap.of(findKeymap),
    findTheme,
    EditorState.phrases.of(editorPhrases),
  ];
}
