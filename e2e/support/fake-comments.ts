import type { Page } from "@playwright/test";
import { fromBase64, toBase64 } from "lib0/buffer";
import * as Y from "yjs";
import { emitEvent, type IpcHandlers } from "./mock-ipc";

/** コメントの送り手（docs/spec/comments.md の「スレッド」）。 */
export type Author = { kind: "human" } | { kind: "agent"; name: string };

export interface CommentRecord {
  commentId: string;
  author: Author;
  text: string;
  createdAt: string;
}

/** `list_comments` が返すスレッドの形（docs/spec/comments.md の「スレッド」）。 */
export interface ThreadView {
  threadId: string;
  documentId: string;
  path: string;
  state: "open" | "resolved";
  rangeDeleted: boolean;
  startLine: number;
  endLine: number;
  quotedText: string;
  currentText: string;
  comments: CommentRecord[];
  createdAt: string;
  resolvedAt: string | null;
}

/** 画面に送るスレッド（`ThreadView` に、範囲の始まり・終わりの RelativePosition の base64 を足したもの）。 */
export interface ThreadPayload extends ThreadView {
  start: string;
  end: string;
}

/** 文書のウィンドウに送るイベント（スレッドが変わったとき）。 */
export const COMMENT_CHANGED = "comment-changed";

/** SPEC の上限（docs/spec/comments.md の「スレッド」「コメントの文」）。 */
const MAX_THREADS = 500;
const MAX_COMMENTS = 200;
const MAX_TEXT = 5000;

const TEXT_ERROR = "INVALID_ARGUMENT: text は空でない 5000 文字までの文字列で指定してください。";
const EMPTY_RANGE_ERROR = "INVALID_ARGUMENT: コメントを付ける範囲を 1 文字以上選んでください。";
const TOO_MANY_THREADS = "INVALID_ARGUMENT: この文書のスレッドは 500 個までです。";
const TOO_MANY_COMMENTS = "INVALID_ARGUMENT: このスレッドのコメントは 200 個までです。";

/** 時刻は決めておく（乱数・実時間に依らない）。Asia/Tokyo で `10:15` になる。 */
export const FIXED_TIME = "2026-11-29T10:15:30+09:00";

interface Thread {
  threadId: string;
  documentId: string;
  state: "open" | "resolved";
  /** 範囲の文字がすべて消えたら真にし、戻さない。 */
  deleted: boolean;
  start: Y.RelativePosition;
  end: Y.RelativePosition;
  quotedText: string;
  comments: CommentRecord[];
  createdAt: string;
  resolvedAt: string | null;
  /** 作った順。 */
  order: number;
  /** 最後に画面に送った形（変わったときだけ送り直す）。 */
  lastSent: string;
}

/** 文書（正本の `Y.Text` とパス）。 */
export interface CommentDocument {
  text: Y.Text;
  path: string;
}

/**
 * コメントの本体（docs/spec/comments.md）を Node の側で模したもの。正本は e2e/support/fake-canonical.ts・
 * e2e/support/fake-tabs.ts の `Y.Text` をそのまま使い、範囲は Yjs の RelativePosition で持って本文の変更に追従させる。
 *
 * - 画面のコマンド `comments_connect`・`comment_add`・`comment_reply`・`comment_resolve`・`comment_reopen` を
 *   {@link handlers} で模す（{@link attach} のあと、FakeCanonical・FakeTabs の `attach` の `extra` に渡す）
 * - スレッドが変わったら（人の操作・エージェントの操作・本文の変更で範囲が変わった）、その文書のタブのある
 *   ウィンドウに `comment-changed` を送る（人の操作では、コマンドの戻り値を返したあとにも送る）
 * - MCP の `list_comments` に当たるものは {@link list}
 */
export class FakeComments {
  private readonly threads: Thread[] = [];
  private nextThread = 1;
  private nextComment = 1;
  private page: Page | null = null;
  private outgoing: Promise<void> = Promise.resolve();
  private readonly watched = new Set<string>();
  /** 真のあいだ、返信の送信を本体に届かなかったことにする。 */
  failReplies = false;
  /** 届かなかったときの理由の文。 */
  readonly sendFailure = "本体に送れません";

  constructor(
    private readonly documents: (documentId: string) => CommentDocument,
    /** 正本の更新を画面に送り終えるまで待つ（イベントをそのあとに送る）。 */
    private readonly sent: () => Promise<void>,
  ) {}

  /** `page` を、この本体につなぐ（`page.goto` の前に呼ぶ）。返したコマンドを `attach` の `extra` に渡す。 */
  async attach(page: Page): Promise<IpcHandlers> {
    this.page = page;
    await page.exposeFunction("__fakeComments", (cmd: string, args: unknown) =>
      this.handle(cmd, args),
    );
    await page.addInitScript(() => {
      const w = window as unknown as Record<string, unknown>;
      w.__callComments = async (cmd: string, args: unknown) => {
        const result = (await (
          w.__fakeComments as (
            c: string,
            a: unknown,
          ) => Promise<{ value?: unknown; error?: string }>
        )(cmd, args)) as { value?: unknown; error?: string };
        // Tauri と同じく、失敗は文字列で投げる。
        if (result.error !== undefined) throw result.error;
        return result.value;
      };
    });
    // バイト列（Uint8Array・配列）は配列にして Node の側に渡す。
    const call = (cmd: string) =>
      `(args) => {
        const a = Object.assign({}, args || {});
        for (const k of ["start", "end"]) if (a[k] !== undefined && typeof a[k] !== "string") a[k] = Array.from(a[k]);
        return window.__callComments(${JSON.stringify(cmd)}, a);
      }`;
    return {
      comments_connect: new Function(`return ${call("connect")}`)(),
      comment_add: new Function(`return ${call("add")}`)(),
      comment_reply: new Function(`return ${call("reply")}`)(),
      comment_resolve: new Function(`return ${call("resolve")}`)(),
      comment_reopen: new Function(`return ${call("reopen")}`)(),
    };
  }

  /**
   * スレッドを置いておく（画面がつなぐ前なら `comments_connect` で渡し、つないだあとなら `comment-changed` を送る）。
   * 範囲は本文の `anchorText` の最初の一致（`occurrence` 番目、0 から）。
   */
  seed(
    documentId: string,
    anchorText: string,
    comments: { author: Author; text: string }[],
    { occurrence = 0, state = "open" }: { occurrence?: number; state?: "open" | "resolved" } = {},
  ): ThreadView {
    const text = this.documents(documentId).text;
    const content = text.toString();
    let index = -1;
    for (let i = 0; i <= occurrence; i++) index = content.indexOf(anchorText, index + 1);
    if (index < 0) throw new Error(`本文に ${anchorText} がない`);
    const thread = this.create(documentId, index, index + anchorText.length, comments);
    if (state === "resolved") {
      thread.state = "resolved";
      thread.resolvedAt = FIXED_TIME;
    }
    this.changed(thread);
    return this.view(thread);
  }

  /** エージェントが `add_comment` を呼んだことにする（`anchorText` は本文で 1 か所だけに一致するものにする）。 */
  async agentAdd(
    documentId: string,
    anchorText: string,
    text: string,
    name = "claude-code",
  ): Promise<ThreadView> {
    const view = this.seed(documentId, anchorText, [{ author: { kind: "agent", name }, text }]);
    await this.outgoing;
    return view;
  }

  /** 送ると決めたイベントを送り終えるまで待つ。 */
  settled(): Promise<void> {
    return this.outgoing;
  }

  /**
   * MCP の `list_comments` に当たるもの。`documentId` を省くとすべての文書。並びは `list_comments` と同じ
   * （範囲のある open を範囲の始まりの順、範囲のなくなった open を作った順、解決済みは `includeResolved` のときだけ）。
   */
  list(documentId?: string, includeResolved = false): ThreadView[] {
    const threads = this.threads.filter(
      (t) =>
        (documentId === undefined || t.documentId === documentId) &&
        (includeResolved || t.state === "open"),
    );
    const views = threads.map((t) => ({ t, v: this.view(t), r: this.range(t) }));
    views.sort((a, b) => {
      const ka = a.v.rangeDeleted ? 1 : 0;
      const kb = b.v.rangeDeleted ? 1 : 0;
      if (ka !== kb) return ka - kb;
      if (ka === 0 && a.r.start !== b.r.start) return a.r.start - b.r.start;
      return a.t.order - b.t.order;
    });
    return views.map((x) => x.v);
  }

  private create(
    documentId: string,
    start: number,
    end: number,
    comments: { author: Author; text: string }[],
  ): Thread {
    const text = this.documents(documentId).text;
    this.watch(documentId);
    const thread: Thread = {
      threadId: `thread-${this.nextThread++}`,
      documentId,
      state: "open",
      deleted: false,
      start: Y.createRelativePositionFromTypeIndex(text, start, 0),
      end: Y.createRelativePositionFromTypeIndex(text, end, -1),
      quotedText: text.toString().slice(start, end),
      comments: comments.map((c) => ({
        commentId: `comment-${this.nextComment++}`,
        author: c.author,
        text: c.text,
        createdAt: FIXED_TIME,
      })),
      createdAt: FIXED_TIME,
      resolvedAt: null,
      order: this.threads.length,
      lastSent: "",
    };
    this.threads.push(thread);
    return thread;
  }

  /** 本文の変更で範囲が変わったら画面に送り直す。 */
  private watch(documentId: string): void {
    if (this.watched.has(documentId)) return;
    this.watched.add(documentId);
    const text = this.documents(documentId).text;
    text.doc!.on("update", () => {
      for (const t of this.threads) if (t.documentId === documentId) this.changed(t);
    });
  }

  private range(t: Thread): { start: number; end: number } {
    const doc = this.documents(t.documentId).text.doc!;
    const s = Y.createAbsolutePositionFromRelativePosition(t.start, doc)?.index ?? 0;
    const e = Y.createAbsolutePositionFromRelativePosition(t.end, doc)?.index ?? s;
    if (e <= s) t.deleted = true;
    return { start: s, end: Math.max(s, e) };
  }

  private view(t: Thread): ThreadView {
    const d = this.documents(t.documentId);
    const content = d.text.toString();
    const { start, end } = this.range(t);
    const lineOf = (i: number) => content.slice(0, i).split("\n").length;
    let last = end - 1;
    if (last > start && content[last] === "\n") last -= 1;
    return {
      threadId: t.threadId,
      documentId: t.documentId,
      path: d.path,
      state: t.state,
      rangeDeleted: t.deleted,
      startLine: lineOf(start),
      endLine: t.deleted ? lineOf(start) : lineOf(Math.max(start, last)),
      quotedText: t.quotedText,
      currentText: t.deleted ? "" : content.slice(start, end),
      comments: t.comments.map((c) => ({ ...c })),
      createdAt: t.createdAt,
      resolvedAt: t.resolvedAt,
    };
  }

  private payload(t: Thread): ThreadPayload {
    const view = this.view(t);
    const text = this.documents(t.documentId).text;
    const { start, end } = this.range(t);
    const encode = (at: number, assoc: number) =>
      toBase64(Y.encodeRelativePosition(Y.createRelativePositionFromTypeIndex(text, at, assoc)));
    return { ...view, start: encode(start, 0), end: encode(end, -1) };
  }

  /** スレッドの見える形が変わっていたら `comment-changed` を送る。 */
  private changed(t: Thread): void {
    const view = JSON.stringify(this.view(t));
    if (view === t.lastSent) return;
    t.lastSent = view;
    const page = this.page;
    if (!page) return;
    const event = { documentId: t.documentId, thread: this.payload(t) };
    this.outgoing = this.outgoing
      .then(() => this.sent())
      .then(() => emitEvent(page, COMMENT_CHANGED, event))
      .catch(() => undefined);
  }

  private thread(threadId: unknown): Thread | string {
    if (typeof threadId !== "string" || threadId === "") {
      return "INVALID_ARGUMENT: threadId は list_comments が返した文字列で指定してください。";
    }
    const t = this.threads.find((x) => x.threadId === threadId);
    return (
      t ??
      `THREAD_NOT_FOUND: ${threadId} はありません。list_comments で今のスレッドを確かめてください。`
    );
  }

  private static clean(text: unknown): string | null {
    if (typeof text !== "string") return null;
    const trimmed = text.replace(/^[ \t\r\n]+|[ \t\r\n]+$/g, "").replace(/\r\n/g, "\n");
    const n = [...trimmed].length;
    return n >= 1 && n <= MAX_TEXT ? trimmed : null;
  }

  private async handle(cmd: string, args: unknown): Promise<{ value?: unknown; error?: string }> {
    const a = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      case "connect": {
        const documentId = String(a.documentId);
        this.watch(documentId);
        const threads = this.threads.filter((t) => t.documentId === documentId);
        for (const t of threads) t.lastSent = JSON.stringify(this.view(t));
        return { value: threads.map((t) => this.payload(t)) };
      }
      case "add": {
        const documentId = String(a.documentId);
        const text = FakeComments.clean(a.text);
        if (text === null) return { error: TEXT_ERROR };
        const doc = this.documents(documentId).text.doc!;
        const decode = (bytes: unknown) => {
          const raw =
            typeof bytes === "string" ? fromBase64(bytes) : Uint8Array.from(bytes as number[]);
          return Y.createAbsolutePositionFromRelativePosition(Y.decodeRelativePosition(raw), doc)
            ?.index;
        };
        const start = decode(a.start);
        const end = decode(a.end);
        if (start === undefined || end === undefined || end <= start) {
          return { error: EMPTY_RANGE_ERROR };
        }
        if (this.threads.filter((t) => t.documentId === documentId).length >= MAX_THREADS) {
          return { error: TOO_MANY_THREADS };
        }
        const thread = this.create(documentId, start, end, [{ author: { kind: "human" }, text }]);
        const value = this.payload(thread);
        this.changed(thread);
        return { value };
      }
      case "reply": {
        if (this.failReplies) return { error: this.sendFailure };
        const t = this.thread(a.threadId);
        if (typeof t === "string") return { error: t };
        const text = FakeComments.clean(a.text);
        if (text === null) return { error: TEXT_ERROR };
        if (t.comments.length >= MAX_COMMENTS) return { error: TOO_MANY_COMMENTS };
        t.comments.push({
          commentId: `comment-${this.nextComment++}`,
          author: { kind: "human" },
          text,
          createdAt: FIXED_TIME,
        });
        t.state = "open";
        t.resolvedAt = null;
        const value = this.payload(t);
        this.changed(t);
        return { value };
      }
      case "resolve":
      case "reopen": {
        const t = this.thread(a.threadId);
        if (typeof t === "string") return { error: t };
        if (cmd === "resolve" && t.state === "open") {
          t.state = "resolved";
          t.resolvedAt = FIXED_TIME;
        } else if (cmd === "reopen" && t.state === "resolved") {
          t.state = "open";
          t.resolvedAt = null;
        }
        const value = this.payload(t);
        this.changed(t);
        return { value };
      }
      default:
        return { error: `模していないコマンド: ${cmd}` };
    }
  }
}
