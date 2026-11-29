import { fromBase64 } from "lib0/buffer";
import * as Y from "yjs";
import type { ThreadPayload } from "./backend";
import { threadNumber } from "./format";

/** 範囲（`Y.Text` の位置。エディタの位置と同じ）。 */
export interface CommentRange {
  from: number;
  to: number;
}

/** 画面で持つスレッド。範囲は本体が送った相対位置（本文の文字に付いた参照）で持ち、そのつど位置に直す。 */
export interface CommentThread {
  readonly payload: ThreadPayload;
  readonly threadId: string;
  /** 作った順の番号（`thread-{番号}`）。 */
  readonly number: number;
  readonly start: Y.RelativePosition;
  readonly end: Y.RelativePosition;
  /** 範囲の文字がすべて消えたか（本体が知らせたものと、画面で見つけたもの）。一度 `true` になったら戻さない。 */
  readonly deleted: boolean;
}

/** 右の欄に並べる順のスレッド（docs/spec/comments.md の「右の欄のコメント」）。 */
export interface OrderedThreads {
  /** `open` で範囲のあるもの（範囲の始まりの順、同じなら作った順）と、`open` で範囲がなくなったもの（作った順）。 */
  open: CommentThread[];
  /** 解決済み。解決した順の新しいものから。 */
  resolved: CommentThread[];
}

/** 新しいスレッドの入力中に、付ける範囲として仮に持つもの。 */
export interface DraftRange {
  readonly start: Y.RelativePosition;
  readonly end: Y.RelativePosition;
  /** 選んだときの範囲の文字。 */
  readonly quotedText: string;
}

/** 1 つの文書のスレッドと、選んでいるスレッド・入力中の仮の範囲。 */
export interface CommentsStore {
  /** 本体につないだときのスレッドを入れる（つなぎ直しでは、今のものを置き換える）。 */
  load(threads: readonly ThreadPayload[]): void;
  /** 本体から届いたスレッドを入れる（同じ ID なら置き換える）。 */
  upsert(thread: ThreadPayload): void;
  thread(threadId: string): CommentThread | undefined;
  /** すべてのスレッド（作った順）。 */
  threads(): CommentThread[];
  ordered(): OrderedThreads;
  /** 本文で強調するスレッド（`open` で範囲のあるもの）と、その今の範囲。範囲をまだ辿れないものは除く。 */
  highlighted(): { thread: CommentThread; range: CommentRange }[];
  /** スレッドの今の範囲。範囲がなくなった・まだ辿れないときは `null`。 */
  range(thread: CommentThread): CommentRange | null;
  /**
   * 位置 `pos` の文字（`pos` の直後の文字）を覆う強調のスレッド。重なるときは範囲の始まりがあとのもの（同じなら
   * 後に作ったもの）。
   */
  at(pos: number): CommentThread | null;
  /** 本文が変わったあとに、範囲の文字がすべて消えたスレッドを見つけて覚える。変わったら知らせる。 */
  checkRanges(): void;
  readonly selected: string | null;
  /** スレッドを選ぶ（`null` で選ばない状態にする）。 */
  select(threadId: string | null): void;
  readonly draft: DraftRange | null;
  setDraft(draft: DraftRange | null): void;
  /** 仮の範囲の今の位置。範囲の文字がなくなった・辿れないときは `null`。 */
  draftRange(): CommentRange | null;
  /** 変わったら `listener` を呼ぶ。戻り値で呼ぶのをやめる。 */
  subscribe(listener: () => void): () => void;
}

const decodePosition = (encoded: string) => Y.decodeRelativePosition(fromBase64(encoded));

/** 本文 `ytext` の、相対位置 `start`〜`end` の今の範囲。辿れなければ `undefined`、文字がなくなっていれば `null`。 */
function resolve(
  doc: Y.Doc,
  ytext: Y.Text,
  start: Y.RelativePosition,
  end: Y.RelativePosition,
): CommentRange | null | undefined {
  const from = Y.createAbsolutePositionFromRelativePosition(start, doc);
  const to = Y.createAbsolutePositionFromRelativePosition(end, doc);
  if (!from || !to || from.type !== ytext || to.type !== ytext) return undefined;
  return from.index < to.index ? { from: from.index, to: to.index } : null;
}

/**
 * 文書 `doc` のスレッドの記録（docs/spec/comments.md の「画面」）。範囲は本文 `ytext` の相対位置で持ち、本文の
 * 変更（人・エージェント・アプリの外・取り消し）に合わせて動く。範囲の文字がすべて消えたことは、本体の
 * `rangeDeleted` と、画面で範囲が空になったこと（{@link CommentsStore.checkRanges}）のどちらでも覚える。
 */
export function createCommentsStore(doc: Y.Doc, ytext: Y.Text): CommentsStore {
  const threads = new Map<string, CommentThread>();
  /** 画面で範囲がなくなったと見つけたスレッド。 */
  const vanished = new Set<string>();
  const listeners = new Set<() => void>();
  let selected: string | null = null;
  let draft: DraftRange | null = null;
  const notify = () => listeners.forEach((listener) => listener());

  const make = (payload: ThreadPayload): CommentThread => ({
    payload,
    threadId: payload.threadId,
    number: threadNumber(payload.threadId),
    start: decodePosition(payload.start),
    end: decodePosition(payload.end),
    deleted: payload.rangeDeleted || vanished.has(payload.threadId),
  });

  const put = (payload: ThreadPayload) => {
    const thread = make(payload);
    threads.set(thread.threadId, thread);
    if (!thread.deleted && resolve(doc, ytext, thread.start, thread.end) === null)
      markVanished(thread);
  };

  const markVanished = (thread: CommentThread) => {
    vanished.add(thread.threadId);
    threads.set(thread.threadId, { ...thread, deleted: true });
  };

  const range = (thread: CommentThread): CommentRange | null =>
    thread.deleted ? null : (resolve(doc, ytext, thread.start, thread.end) ?? null);

  const byNumber = (a: CommentThread, b: CommentThread) => a.number - b.number;

  const store: CommentsStore = {
    load(payloads) {
      threads.clear();
      for (const payload of payloads) put(payload);
      if (selected && !threads.has(selected)) selected = null;
      notify();
    },
    upsert(payload) {
      put(payload);
      notify();
    },
    thread: (threadId) => threads.get(threadId),
    threads: () => [...threads.values()].sort(byNumber),
    ordered() {
      const all = store.threads();
      const placed = all
        .filter((t) => t.payload.state === "open" && !t.deleted)
        .map((thread) => ({ thread, from: range(thread)?.from ?? Number.MAX_SAFE_INTEGER }))
        .sort((a, b) => a.from - b.from || byNumber(a.thread, b.thread))
        .map(({ thread }) => thread);
      const gone = all.filter((t) => t.payload.state === "open" && t.deleted);
      const resolved = all
        .filter((t) => t.payload.state === "resolved")
        .sort(
          (a, b) =>
            (b.payload.resolvedAt ?? "").localeCompare(a.payload.resolvedAt ?? "") ||
            b.number - a.number,
        );
      return { open: [...placed, ...gone], resolved };
    },
    highlighted() {
      return store.threads().flatMap((thread) => {
        if (thread.payload.state !== "open") return [];
        const r = range(thread);
        return r ? [{ thread, range: r }] : [];
      });
    },
    range,
    at(pos) {
      let best: { thread: CommentThread; from: number } | null = null;
      for (const { thread, range: r } of store.highlighted()) {
        if (pos < r.from || pos >= r.to) continue;
        if (
          !best ||
          r.from > best.from ||
          (r.from === best.from && thread.number > best.thread.number)
        )
          best = { thread, from: r.from };
      }
      return best?.thread ?? null;
    },
    checkRanges() {
      let changed = false;
      for (const thread of threads.values()) {
        if (thread.deleted) continue;
        if (resolve(doc, ytext, thread.start, thread.end) === null) {
          markVanished(thread);
          changed = true;
        }
      }
      if (changed) notify();
    },
    get selected() {
      return selected;
    },
    select(threadId) {
      if (selected === threadId) return;
      selected = threadId;
      notify();
    },
    get draft() {
      return draft;
    },
    setDraft(next) {
      draft = next;
      notify();
    },
    draftRange() {
      if (!draft) return null;
      return resolve(doc, ytext, draft.start, draft.end) ?? null;
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  return store;
}

/**
 * 本文 `ytext` の `from`〜`to` を、付ける範囲の相対位置にする。始まりは最初の文字に（後ろに付く）、終わりは最後の
 * 文字に（前に付く）付け、範囲の端のすぐ外に入った文字は範囲に入れない（本体の `Assoc::After`・`Assoc::Before` と同じ）。
 */
export function draftFor(ytext: Y.Text, from: number, to: number): DraftRange {
  return {
    start: Y.createRelativePositionFromTypeIndex(ytext, from, 0),
    end: Y.createRelativePositionFromTypeIndex(ytext, to, -1),
    quotedText: ytext.toString().slice(from, to),
  };
}
