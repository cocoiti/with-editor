import { type CommentField, createCommentField } from "./field";
import {
  authorName,
  CANCEL_LABEL,
  cardLabel,
  EMPTY_MESSAGE,
  formatTime,
  NEW_THREAD_LABEL,
  quoteLine,
  RANGE_DELETED_MESSAGE,
  REOPEN_LABEL,
  REPLY_LABEL,
  RESOLVE_LABEL,
  resolvedHeading,
  SUBMIT_LABEL,
} from "./format";
import type { CommentThread, OrderedThreads } from "./store";

export interface CommentsPanelOptions {
  /** 札を押した（Enter・Space を含む）。 */
  onSelect(threadId: string): void;
  /** Esc を押した（選ばない状態にする）。 */
  onDeselect(): void;
  /** 「解決」「再び開く」を押した。失敗したら出す文を返す。 */
  onResolve(threadId: string): Promise<string | null>;
  onReopen(threadId: string): Promise<string | null>;
  /** 返信の欄で送った。失敗したら出す文を返す。 */
  onReply(threadId: string, text: string): Promise<string | null>;
  /** 新しいスレッドの入力欄で付けた。失敗したら出す文を返す。 */
  onSubmitNew(text: string): Promise<string | null>;
  /** 新しいスレッドの入力欄をやめた。 */
  onCancelNew(): void;
}

/** 右の欄に入れる「コメント」の中身。 */
export interface CommentsPanel {
  readonly element: HTMLElement;
  /** スレッドの並びと選んでいるスレッドを出し直す。入力中の文字・フォーカス・スクロールの位置は変えない。 */
  render(threads: OrderedThreads, selected: string | null): void;
  /** 新しいスレッドの入力欄を、付ける範囲の文字 `quotedText` と一緒に先頭に出す（入力は残す）。 */
  openComposer(quotedText: string): void;
  /** 新しいスレッドの入力欄を閉じ、入力を空にする。 */
  closeComposer(): void;
  readonly composerOpen: boolean;
  readonly composer: CommentField;
  readonly reply: CommentField;
  /** そのスレッドの札が見える位置まで右の欄をスクロールする。 */
  scrollToCard(threadId: string): void;
  /** スレッドの札の要素。 */
  card(threadId: string): HTMLElement | undefined;
}

interface Card {
  readonly element: HTMLLIElement;
  update(thread: CommentThread, selected: boolean): void;
}

/**
 * 右の欄の「コメント」（docs/spec/comments.md の「右の欄のコメント」「アクセシビリティ」）。先頭に新しいスレッドの
 * 入力欄、その下に `open` のスレッドの札の並び、開閉できる見出し `解決済み（{n}）` と解決済みの札の並びを出す。
 * 札はスレッドの ID ごとに作って使い回し、出し直しても入力中の文字・フォーカス・スクロールの位置を保つ。
 */
export function createCommentsPanel(options: CommentsPanelOptions): CommentsPanel {
  const element = document.createElement("div");
  element.className = "comments-panel";

  const composerElement = document.createElement("div");
  composerElement.className = "comment-composer";
  composerElement.hidden = true;
  const composerQuote = document.createElement("div");
  composerQuote.className = "comment-quote";
  const composer = createCommentField({
    label: NEW_THREAD_LABEL,
    submitOn: "mod-enter",
    submitLabel: SUBMIT_LABEL,
    cancelLabel: CANCEL_LABEL,
    submit: (text) => options.onSubmitNew(text),
    cancel: () => options.onCancelNew(),
  });
  composerElement.append(composerQuote, composer.element);

  const list = document.createElement("ul");
  list.className = "comments-list";
  list.setAttribute("role", "list");
  const resolvedToggle = document.createElement("button");
  resolvedToggle.type = "button";
  resolvedToggle.className = "comments-resolved-toggle";
  resolvedToggle.setAttribute("aria-expanded", "false");
  const resolvedList = document.createElement("ul");
  resolvedList.className = "comments-list comments-resolved";
  resolvedList.setAttribute("role", "list");
  resolvedList.hidden = true;
  const empty = document.createElement("p");
  empty.className = "comments-empty";
  empty.textContent = EMPTY_MESSAGE;
  element.append(composerElement, list, resolvedToggle, resolvedList, empty);

  /** 解決済みの見出しを開いているか（文書ごと。この欄は文書ごとに作る）。 */
  let resolvedOpen = false;
  resolvedToggle.addEventListener("click", () => {
    resolvedOpen = !resolvedOpen;
    resolvedToggle.setAttribute("aria-expanded", String(resolvedOpen));
    resolvedList.hidden = !resolvedOpen;
  });

  let selectedId: string | null = null;
  const reply = createCommentField({
    label: REPLY_LABEL,
    submitOn: "enter",
    submit: (text) =>
      selectedId ? options.onReply(selectedId, text) : Promise.resolve<string | null>(null),
  });
  reply.element.classList.add("comment-reply");

  element.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || event.isComposing) return;
    if (selectedId == null) return;
    event.preventDefault();
    options.onDeselect();
  });

  const cards = new Map<string, Card>();

  const createCard = (threadId: string): Card => {
    const item = document.createElement("li");
    item.className = "comment-card";
    item.tabIndex = 0;
    item.dataset.threadId = threadId;
    const head = document.createElement("div");
    head.className = "comment-card-head";
    const quote = document.createElement("div");
    quote.className = "comment-quote";
    const action = document.createElement("button");
    action.type = "button";
    action.className = "comment-state-button";
    head.append(quote, action);
    const deletedNote = document.createElement("p");
    deletedNote.className = "comment-range-deleted";
    deletedNote.textContent = RANGE_DELETED_MESSAGE;
    const comments = document.createElement("ol");
    comments.className = "comment-items";
    const error = document.createElement("p");
    error.className = "comment-error";
    error.setAttribute("role", "alert");
    error.hidden = true;
    item.append(head, deletedNote, comments, error);

    let current: CommentThread | null = null;
    action.addEventListener("click", async (event) => {
      // ボタンを押したときは、札を押したときの選択・スクロールはしない。
      event.stopPropagation();
      if (!current) return;
      const resolved = current.payload.state === "resolved";
      const failure = await (resolved ? options.onReopen : options.onResolve)(threadId);
      error.textContent = failure ?? "";
      error.hidden = failure == null;
    });
    item.addEventListener("click", (event) => {
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest("button, textarea, .comment-reply")) return;
      options.onSelect(threadId);
      if (selectedId === threadId) reply.focus();
    });
    item.addEventListener("keydown", (event) => {
      if (event.target !== item || (event.key !== "Enter" && event.key !== " ")) return;
      event.preventDefault();
      options.onSelect(threadId);
    });

    /** 出しているコメントの ID の並び（変わったときだけ作り直す）。 */
    let shownComments = "";
    return {
      element: item,
      update(thread, selected) {
        current = thread;
        const { payload } = thread;
        quote.textContent = quoteLine(payload.quotedText);
        deletedNote.hidden = !thread.deleted;
        const resolved = payload.state === "resolved";
        action.textContent = resolved ? REOPEN_LABEL : `✓ ${RESOLVE_LABEL}`;
        action.setAttribute("aria-label", resolved ? REOPEN_LABEL : RESOLVE_LABEL);
        item.setAttribute("aria-label", cardLabel(payload, thread.deleted));
        item.classList.toggle("selected", selected);
        item.setAttribute("aria-current", selected ? "true" : "false");
        const ids = payload.comments.map((c) => c.commentId).join(" ");
        if (ids !== shownComments) {
          shownComments = ids;
          comments.replaceChildren(
            ...payload.comments.map((comment) => {
              const row = document.createElement("li");
              row.className = "comment-item";
              const meta = document.createElement("div");
              meta.className = "comment-meta";
              const name = document.createElement("span");
              name.className = "comment-author";
              name.textContent = authorName(comment.author);
              const time = document.createElement("span");
              time.className = "comment-time";
              time.textContent = formatTime(new Date(comment.createdAt));
              meta.append(name, time);
              const text = document.createElement("div");
              text.className = "comment-text";
              // 書式を解釈せずに文字のまま出す（改行は CSS で保つ）。
              text.textContent = comment.text;
              row.append(meta, text);
              return row;
            }),
          );
        }
      },
    };
  };

  /** `parent` の子を `items` の順にする。すでに並んでいる要素は動かさない（フォーカスを保つ）。 */
  const arrange = (parent: HTMLElement, items: readonly HTMLElement[]) => {
    items.forEach((item, index) => {
      if (parent.children[index] !== item)
        parent.insertBefore(item, parent.children[index] ?? null);
    });
    while (parent.children.length > items.length) parent.lastElementChild?.remove();
  };

  const render = (threads: OrderedThreads, selected: string | null) => {
    if (selected !== selectedId) {
      selectedId = selected;
      reply.clear();
    }
    const seen = new Set<string>();
    const place = (thread: CommentThread) => {
      seen.add(thread.threadId);
      let card = cards.get(thread.threadId);
      if (!card) {
        card = createCard(thread.threadId);
        cards.set(thread.threadId, card);
      }
      card.update(thread, thread.threadId === selected);
      return card.element;
    };
    arrange(list, threads.open.map(place));
    arrange(resolvedList, threads.resolved.map(place));
    for (const [id, card] of cards) {
      if (!seen.has(id)) {
        card.element.remove();
        cards.delete(id);
      }
    }
    // 返信の欄は選んでいるスレッドの札の下に置く。
    const host = selected ? cards.get(selected)?.element : undefined;
    if (host) {
      if (reply.element.parentElement !== host) host.append(reply.element);
    } else {
      reply.element.remove();
    }
    const resolvedCount = threads.resolved.length;
    resolvedToggle.hidden = resolvedCount === 0;
    resolvedToggle.textContent = resolvedHeading(resolvedCount);
    resolvedList.hidden = resolvedCount === 0 || !resolvedOpen;
    list.hidden = threads.open.length === 0;
    empty.hidden = threads.open.length + resolvedCount > 0 || !composerElement.hidden;
  };

  return {
    element,
    render,
    openComposer(quotedText) {
      composerQuote.textContent = quoteLine(quotedText);
      composerElement.hidden = false;
      empty.hidden = true;
    },
    closeComposer() {
      composerElement.hidden = true;
      composer.clear();
      empty.hidden = cards.size > 0;
    },
    get composerOpen() {
      return !composerElement.hidden;
    },
    composer,
    reply,
    scrollToCard(threadId) {
      cards.get(threadId)?.element.scrollIntoView?.({ block: "nearest" });
    },
    card: (threadId) => cards.get(threadId)?.element,
  };
}
