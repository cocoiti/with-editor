import { toBase64 } from "lib0/buffer";
import { vi } from "vitest";
import * as Y from "yjs";
import type { CommentAuthor, CommentsBackend, ThreadPayload } from "./backend";

/** 単体テスト用の時刻（ローカルの 10 時 15 分）。 */
export const AT = new Date(2026, 10, 29, 10, 15, 30).toISOString();

/**
 * 単体テスト用のスレッド。範囲は `ytext` の `from`〜`to` を、本体と同じ付け方（始まりは後ろ、終わりは前に付く）の
 * 相対位置にしたもの。
 */
export function threadPayload(
  ytext: Y.Text,
  number: number,
  from: number,
  to: number,
  overrides: Partial<ThreadPayload> = {},
): ThreadPayload {
  const encode = (index: number, assoc: number) =>
    toBase64(Y.encodeRelativePosition(Y.createRelativePositionFromTypeIndex(ytext, index, assoc)));
  const text = ytext.toString().slice(from, to);
  return {
    threadId: `thread-${number}`,
    documentId: "doc-1",
    path: "/tmp/a.md",
    state: "open",
    rangeDeleted: false,
    startLine: 1,
    endLine: 1,
    quotedText: text,
    currentText: text,
    comments: [comment(`comment-${number}`, "言い換えたい")],
    createdAt: AT,
    resolvedAt: null,
    start: encode(from, 0),
    end: encode(to, -1),
    ...overrides,
  };
}

export function comment(
  commentId: string,
  text: string,
  author: CommentAuthor = { kind: "human" },
): ThreadPayload["comments"][number] {
  return { commentId, author, text, createdAt: AT };
}

/**
 * 単体テスト用に、本体のコメントの操作（src-tauri/src/commands/comments.rs）を模したもの。スレッドは `ytext` の上に
 * 作り、操作の結果のスレッドを返す。`fail` に文を入れると、次の操作をその文で失敗させる。
 */
export function fakeCommentsBackend(ytext: () => Y.Text, initial: ThreadPayload[] = []) {
  const threads = new Map(initial.map((t) => [t.threadId, t]));
  let next = initial.length;
  let failure: string | null = null;
  const take = () => {
    if (failure == null) return;
    const reason = failure;
    failure = null;
    throw reason;
  };
  const doc = () => ytext().doc!;
  const backend: CommentsBackend = {
    connect: vi.fn(async () => [...threads.values()]),
    add: vi.fn(async (start: Uint8Array, end: Uint8Array, text: string) => {
      take();
      const from = Y.createAbsolutePositionFromRelativePosition(
        Y.decodeRelativePosition(start),
        doc(),
      )!.index;
      const to = Y.createAbsolutePositionFromRelativePosition(
        Y.decodeRelativePosition(end),
        doc(),
      )!.index;
      next += 1;
      const thread = threadPayload(ytext(), next, from, to, {
        comments: [comment(`comment-${next}`, text.trim())],
      });
      threads.set(thread.threadId, thread);
      return thread;
    }),
    reply: vi.fn(async (threadId: string, text: string) => {
      take();
      const thread = threads.get(threadId)!;
      const replied: ThreadPayload = {
        ...thread,
        state: "open",
        resolvedAt: null,
        comments: [...thread.comments, comment(`reply-${thread.comments.length}`, text.trim())],
      };
      threads.set(threadId, replied);
      return replied;
    }),
    resolve: vi.fn(async (threadId: string) => {
      take();
      const resolved: ThreadPayload = {
        ...threads.get(threadId)!,
        state: "resolved",
        resolvedAt: AT,
      };
      threads.set(threadId, resolved);
      return resolved;
    }),
    reopen: vi.fn(async (threadId: string) => {
      take();
      const reopened: ThreadPayload = {
        ...threads.get(threadId)!,
        state: "open",
        resolvedAt: null,
      };
      threads.set(threadId, reopened);
      return reopened;
    }),
  };
  return {
    backend,
    threads: () => [...threads.values()],
    /** 次の操作を `reason` で失敗させる。 */
    fail(reason: string) {
      failure = reason;
    },
  };
}
