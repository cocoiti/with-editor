import {
  SearchQuery,
  closeSearchPanel,
  findNext,
  findPrevious,
  getSearchQuery,
  search,
  searchKeymap,
  selectMatches,
  setSearchQuery,
} from "@codemirror/search";
import { EditorState, type Extension } from "@codemirror/state";
import {
  type EditorView,
  type Panel,
  type ViewUpdate,
  keymap,
  runScopeHandlers,
} from "@codemirror/view";

/**
 * CodeMirror の文言（`EditorState.phrases`）の日本語。検索の欄の文言は docs/spec/editor.md の「検索」。
 * 読み上げの文言と「行へ移動」も合わせて訳す。
 */
export const editorPhrases: Record<string, string> = {
  Find: "検索",
  next: "次へ",
  previous: "前へ",
  all: "すべて選択",
  "match case": "大文字と小文字を区別",
  regexp: "正規表現",
  "by word": "単語単位",
  close: "閉じる",
  "current match": "現在の一致",
  "on line": "行",
  "Go to line": "行へ移動",
  go: "移動",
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

/**
 * 検索だけの欄（置換の欄は出さない。docs/spec/editor.md の「検索」）。
 * CodeMirror の既定の欄から置換の欄とボタンを除き、ほかの部品・クラス名・キーの扱いは同じにする。
 */
class FindPanel implements Panel {
  readonly dom: HTMLElement;
  readonly top = true;
  private query: SearchQuery;
  private readonly searchField: HTMLInputElement;
  private readonly caseField: HTMLInputElement;
  private readonly reField: HTMLInputElement;
  private readonly wordField: HTMLInputElement;

  constructor(private readonly view: EditorView) {
    this.query = getSearchQuery(view.state);
    const phrase = (text: string) => view.state.phrase(text);
    const commit = () => this.commit();

    this.searchField = element("input", {
      class: "cm-textfield",
      name: "search",
      form: "",
      "main-field": "true",
      placeholder: phrase("Find"),
      "aria-label": phrase("Find"),
    });
    this.searchField.value = this.query.search;
    this.searchField.addEventListener("change", commit);
    this.searchField.addEventListener("keyup", commit);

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
    close.addEventListener("click", () => closeSearchPanel(view));

    this.dom = element("div", { class: "cm-search" }, [
      this.searchField,
      button("next", phrase("next"), () => findNext(view)),
      button("prev", phrase("previous"), () => findPrevious(view)),
      button("select", phrase("all"), () => selectMatches(view)),
      element("label", {}, [this.caseField, phrase("match case")]),
      element("label", {}, [this.reField, phrase("regexp")]),
      element("label", {}, [this.wordField, phrase("by word")]),
      close,
    ]);
    this.dom.addEventListener("keydown", (event) => this.keydown(event));
  }

  mount(): void {
    this.searchField.select();
  }

  update(update: ViewUpdate): void {
    for (const tr of update.transactions) {
      for (const effect of tr.effects) {
        if (effect.is(setSearchQuery) && !effect.value.eq(this.query)) {
          this.setQuery(effect.value);
        }
      }
    }
  }

  private commit(): void {
    const query = new SearchQuery({
      search: this.searchField.value,
      caseSensitive: this.caseField.checked,
      regexp: this.reField.checked,
      wholeWord: this.wordField.checked,
    });
    if (!query.eq(this.query)) {
      this.query = query;
      this.view.dispatch({ effects: setSearchQuery.of(query) });
    }
  }

  private setQuery(query: SearchQuery): void {
    this.query = query;
    this.searchField.value = query.search;
    this.caseField.checked = query.caseSensitive;
    this.reField.checked = query.regexp;
    this.wordField.checked = query.wholeWord;
  }

  private keydown(event: KeyboardEvent): void {
    if (runScopeHandlers(this.view, event, "search-panel")) {
      event.preventDefault();
    } else if (event.keyCode === 13 && event.target === this.searchField) {
      // 既定の欄と同じく keyCode で見る。Safari（WKWebView）では IME の変換を Enter で確定したときに
      // key が "Enter"・keyCode が 229 の keydown が来るので、key で見ると確定と同時に次の一致へ移ってしまう。
      event.preventDefault();
      (event.shiftKey ? findPrevious : findNext)(this.view);
    }
  }
}

/** 検索（Cmd+F で欄を出す。Enter で次、Shift+Enter で前、Esc で閉じる）と、欄の日本語の文言。 */
export function editorSearch(): Extension {
  return [
    search({ top: true, createPanel: (view) => new FindPanel(view) }),
    keymap.of(searchKeymap),
    EditorState.phrases.of(editorPhrases),
  ];
}
