import { invoke } from "@tauri-apps/api/core";

/** 本体のコマンドの名前（src-tauri/src/commands/comments.rs）。 */
export const COMMENTS_CONNECT = "comments_connect";
export const COMMENT_ADD = "comment_add";
export const COMMENT_REPLY = "comment_reply";
export const COMMENT_RESOLVE = "comment_resolve";
export const COMMENT_REOPEN = "comment_reopen";
export const COMMENT_TARGET = "comment_target";
export const EDITOR_CONTEXT_MENU = "editor_context_menu";

/** スレッドが変わったときに本体が送るイベント（src-tauri/src/commands/comments.rs）。中身は {@link DocumentThread}。 */
export const COMMENT_CHANGED = "comment-changed";

/** メニューの「表示」の「コメント」で、本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。 */
export const MENU_COMMENTS = "menu-comments";

/**
 * メニューの「編集」の「コメントを追加」と、エディタのコンテキストメニューの「コメントを追加」で、本体が前にある
 * 文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。選んでいるタブに届ける。
 */
export const MENU_ADD_COMMENT = "menu-add-comment";

/** コメントを書いた人（本体の `Author`）。 */
export type CommentAuthor = { kind: "human" } | { kind: "agent"; name: string };

/** スレッドの 1 件の発言（本体の `Comment`）。 */
export interface CommentPayload {
  commentId: string;
  author: CommentAuthor;
  text: string;
  /** 書いた時刻（RFC 3339）。 */
  createdAt: string;
}

/** 本体が送るスレッド（`with_editor_core::comments::ThreadPayload`。docs/spec/comments.md の「スレッド」）。 */
export interface ThreadPayload {
  threadId: string;
  documentId: string;
  path: string | null;
  state: "open" | "resolved";
  rangeDeleted: boolean;
  startLine: number;
  endLine: number;
  quotedText: string;
  currentText: string;
  /** 古い順。1 件以上。 */
  comments: CommentPayload[];
  createdAt: string;
  resolvedAt: string | null;
  /** 範囲の始まり・終わり（Yjs の `RelativePosition` の符号化を base64 にしたもの）。 */
  start: string;
  end: string;
}

/** {@link COMMENT_CHANGED} の中身。 */
export interface DocumentThread {
  documentId: string;
  thread: ThreadPayload;
}

/**
 * 本体とのやりとり。タブの文書ごとに作る。失敗は本体のエラーの文（`INVALID_ARGUMENT: …` など）か、送れなかった
 * 理由で投げる。
 */
export interface CommentsBackend {
  /** この文書の今のスレッド（解決済みを含む）を受け取る。この後の変化はイベントで届く。 */
  connect(): Promise<ThreadPayload[]>;
  /**
   * 範囲 `start`〜`end`（画面の `Y.Doc` の `RelativePosition` の符号化）に `text` を最初のコメントとしてスレッドを
   * 作る（docs/adr/2026-11-29-comment-ranges-as-relative-positions.md）。
   */
  add(start: Uint8Array, end: Uint8Array, text: string): Promise<ThreadPayload>;
  reply(threadId: string, text: string): Promise<ThreadPayload>;
  resolve(threadId: string): Promise<ThreadPayload>;
  reopen(threadId: string): Promise<ThreadPayload>;
}

/** 文書 `documentId` のスレッドについて本体とやりとりする。 */
export function tauriCommentsBackend(documentId: string): CommentsBackend {
  return {
    connect: () => invoke<ThreadPayload[]>(COMMENTS_CONNECT, { documentId }),
    add: (start, end, text) =>
      invoke<ThreadPayload>(COMMENT_ADD, {
        documentId,
        start: Array.from(start),
        end: Array.from(end),
        text,
      }),
    reply: (threadId, text) => invoke<ThreadPayload>(COMMENT_REPLY, { threadId, text }),
    resolve: (threadId) => invoke<ThreadPayload>(COMMENT_RESOLVE, { threadId }),
    reopen: (threadId) => invoke<ThreadPayload>(COMMENT_REOPEN, { threadId }),
  };
}

/**
 * 呼んだウィンドウの選んでいるタブで「コメントを追加」を押せるかを本体に知らせる。本体は前にある文書の
 * ウィンドウのものでメニューの「編集」の「コメントを追加」を押せるかを決める。
 */
export async function tauriCommentTarget(enabled: boolean): Promise<void> {
  await invoke(COMMENT_TARGET, { enabled });
}

/** エディタのコンテキストメニュー（「カット」「コピー」「ペースト」・区切り・「コメントを追加」）を出す。 */
export type ShowEditorMenu = (canComment: boolean) => Promise<void>;

export const tauriEditorContextMenu: ShowEditorMenu = async (canComment) => {
  await invoke(EDITOR_CONTEXT_MENU, { canComment });
};
