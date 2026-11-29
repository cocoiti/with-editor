import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { createCommentsStore, draftFor } from "./store";
import { threadPayload } from "./test-support";

function setup(content = "一\n古い文\n三\n") {
  const doc = new Y.Doc();
  const ytext = doc.getText("content");
  ytext.insert(0, content);
  return { doc, ytext, store: createCommentsStore(doc, ytext) };
}

describe("createCommentsStore", () => {
  it("範囲は本文の変更に合わせて動き、端のすぐ外に入った文字は範囲に入らない", () => {
    const { ytext, store } = setup();
    store.load([threadPayload(ytext, 1, 2, 5)]);
    const thread = store.thread("thread-1")!;

    ytext.insert(0, "x\ny\n");
    expect(store.range(thread)).toEqual({ from: 6, to: 9 });
    ytext.insert(6, "[");
    ytext.insert(10, "]");
    expect(ytext.toString().slice(7, 10)).toBe("古い文");
    expect(store.range(thread)).toEqual({ from: 7, to: 10 });
  });

  it("範囲の文字がすべて消えたら、文字が戻っても範囲がなくなったままにする（COMMENT-022）", () => {
    const { ytext, store } = setup();
    store.load([threadPayload(ytext, 1, 2, 5)]);
    const listener = vi.fn();
    store.subscribe(listener);

    ytext.delete(2, 3);
    store.checkRanges();
    expect(store.thread("thread-1")!.deleted).toBe(true);
    expect(listener).toHaveBeenCalledTimes(1);
    ytext.insert(2, "古い文");
    store.checkRanges();
    expect(store.thread("thread-1")!.deleted).toBe(true);
    expect(store.range(store.thread("thread-1")!)).toBeNull();
    expect(store.highlighted()).toEqual([]);
    // 本体からスレッドが届き直しても戻さない。
    store.upsert(threadPayload(ytext, 1, 2, 5));
    expect(store.thread("thread-1")!.deleted).toBe(true);
  });

  it("並びは範囲の始まりの順、範囲がなくなったもの、解決済みは解決した新しい順", () => {
    const { ytext, store } = setup("一二三四五六\n");
    store.load([
      threadPayload(ytext, 1, 4, 5),
      threadPayload(ytext, 2, 0, 1),
      threadPayload(ytext, 3, 2, 3, { rangeDeleted: true }),
      threadPayload(ytext, 4, 1, 2, { state: "resolved", resolvedAt: "2026-11-29T10:00:00+09:00" }),
      threadPayload(ytext, 5, 3, 4, { state: "resolved", resolvedAt: "2026-11-29T11:00:00+09:00" }),
      threadPayload(ytext, 6, 0, 1),
    ]);

    const { open, resolved } = store.ordered();
    expect(open.map((t) => t.threadId)).toEqual(["thread-2", "thread-6", "thread-1", "thread-3"]);
    expect(resolved.map((t) => t.threadId)).toEqual(["thread-5", "thread-4"]);
  });

  it("重なるところの強調は、範囲の始まりがあとのもの（同じなら後に作ったもの）", () => {
    const { ytext, store } = setup("あいうえおかきく\n");
    store.load([
      threadPayload(ytext, 1, 0, 6),
      threadPayload(ytext, 2, 2, 4),
      threadPayload(ytext, 3, 2, 4),
    ]);
    expect(store.at(1)?.threadId).toBe("thread-1");
    expect(store.at(3)?.threadId).toBe("thread-3");
    expect(store.at(7)).toBeNull();
  });

  it("仮の範囲も本文の変更に合わせて動き、文字がすべて消えたら null", () => {
    const { ytext, store } = setup();
    store.setDraft(draftFor(ytext, 2, 5));
    expect(store.draft!.quotedText).toBe("古い文");
    ytext.insert(0, "x");
    expect(store.draftRange()).toEqual({ from: 3, to: 6 });
    ytext.delete(3, 3);
    expect(store.draftRange()).toBeNull();
  });

  it("選べるスレッドは 1 つで、つなぎ直してなくなったら選ばない状態にする", () => {
    const { ytext, store } = setup();
    store.load([threadPayload(ytext, 1, 2, 5), threadPayload(ytext, 2, 0, 1)]);
    store.select("thread-1");
    store.select("thread-2");
    expect(store.selected).toBe("thread-2");
    store.load([threadPayload(ytext, 1, 2, 5)]);
    expect(store.selected).toBeNull();
  });
});
