import type { Page } from "@playwright/test";
import { toBase64 } from "lib0/buffer";
import * as decoding from "lib0/decoding";
import * as encoding from "lib0/encoding";
import * as syncProtocol from "y-protocols/sync";
import * as Y from "yjs";
import { editColor } from "./fake-agent-colors";
import { type IpcHandlers, mockIpc } from "./mock-ipc";

/** 本体が画面に送るエージェントの編集の記録（docs/adr/2026-11-28-agent-edit-events-to-window.md）。 */
export interface AgentEditRecord {
  editId: string;
  sessionId: string | null;
  agentName: string;
  /** 本体が付けたエージェントの色（e2e/support/fake-agent-colors.ts）。 */
  color: string;
  /** 編集を入れた時刻（RFC 3339、UTC）。 */
  at: string;
  tool: string;
  /** アプリの外の編集か（docs/spec/agent-edits.md の「アプリの外の編集」）。省略は `false`。 */
  external?: boolean;
  deletedText: string;
  insertedText: string;
  /** 範囲の始まり・終わり（Yjs の RelativePosition の符号化を base64 にしたもの）。 */
  start: string;
  end: string;
}

/** 画面から届いた更新を正本に入れるときの出どころ（送り返さない）。 */
const FROM_WINDOW = "fake-canonical:window";

/**
 * 本体の正本と同期の窓口を Node の側で模したもの（docs/spec/sync.md・docs/adr/2026-11-28-window-sync-over-ipc.md）。
 * 正本は Yjs の `Doc`（共有の文字列の名前は `content`）。文書のウィンドウ（ページ）とは y-sync のメッセージを
 * 1 つずつやりとりする。画面→本体はコマンド `document_sync`（本文にバイト列）、本体→画面は
 * `document_sync_connect` で受け取った Channel に送る。画面が送り切ったことの通知（`document_flushed`）は、
 * その時点の正本の内容を {@link flushed} に残す。
 *
 * - SyncStep1 には SyncStep2 と正本の SyncStep1 を返す。SyncStep2・Update は正本に入れる
 * - 正本のほかの更新（{@link agentInsert} のエージェントの編集）は、ウィンドウに Update で送る
 * - {@link failNext}・{@link failing} で、画面→本体の送信を失敗させる（送れなかったことにし、正本には入れない）
 *
 * MCP の `read_document` に当たる正本の内容は {@link content} で読む。
 */
export class FakeCanonical {
  readonly doc = new Y.Doc();
  private readonly text: Y.Text;
  private page: Page | null = null;
  /** ページへ送るメッセージの順を保つ。 */
  private outgoing: Promise<void> = Promise.resolve();
  /** これから失敗させる送信の数。 */
  private failuresLeft = 0;
  /** 真のあいだ、送信をすべて失敗させる。 */
  failing = false;
  /** 失敗させた送信の数。 */
  failures = 0;
  /** つないだ（`document_sync_connect`）回数。 */
  connects = 0;
  /** 画面が送り切ったことを知らせた（`document_flushed`）ときの、その時点の正本の内容。知らせた順。 */
  readonly flushed: string[] = [];

  constructor(content: string) {
    // 乱数に依らないよう、正本の client ID を決めておく。
    this.doc.clientID = 1;
    this.text = this.doc.getText("content");
    this.text.insert(0, content);
    this.doc.on("update", (update: Uint8Array, origin: unknown) => {
      if (origin === FROM_WINDOW) return;
      const encoder = encoding.createEncoder();
      syncProtocol.writeUpdate(encoder, update);
      this.send(encoding.toUint8Array(encoder));
    });
  }

  /** 正本の内容（MCP の `read_document` が読むもの）。 */
  content(): string {
    return this.text.toString();
  }

  /** これまでにページへ送ると決めたメッセージを送り終えるまで待つ（本体のイベントをそのあとに送るため）。 */
  sent(): Promise<void> {
    return this.outgoing;
  }

  /** 次の `count` 回の送信を失敗させる。 */
  failNext(count: number): void {
    this.failuresLeft = count;
  }

  /** エージェントが正本の `index`（UTF-16 で数える。省略すると末尾）に `text` を入れたことにする。 */
  agentInsert(text: string, index: number = this.text.length): void {
    this.doc.transact(() => this.text.insert(index, text), "agent");
  }

  /**
   * エージェントが正本の `index`（UTF-16）から `remove` 文字を消して `insert` を入れたことにし、本体が画面に送る
   * 記録（イベント `agent-edit-added` の中身）を返す（docs/adr/2026-11-28-agent-edit-events-to-window.md）。
   * 範囲の始まりは後ろの文字に、終わりは前の文字に付け、入れたテキストが空なら始まりと同じ 1 点にする。
   */
  agentEdit(
    index: number,
    remove: number,
    insert: string,
    record: {
      editId: string;
      sessionId: string | null;
      agentName: string;
      tool: string;
      at: string;
      external?: boolean;
    },
  ): AgentEditRecord {
    const deletedText = this.text.toString().slice(index, index + remove);
    this.doc.transact(() => {
      if (remove > 0) this.text.delete(index, remove);
      if (insert) this.text.insert(index, insert);
    }, record.editId);
    const encode = (at: number, assoc: number) =>
      toBase64(
        Y.encodeRelativePosition(Y.createRelativePositionFromTypeIndex(this.text, at, assoc)),
      );
    const start = encode(index, 0);
    const end = insert === "" ? start : encode(index + insert.length, -1);
    return { ...record, color: editColor(record), deletedText, insertedText: insert, start, end };
  }

  /**
   * 表のツールの 1 回の呼び出しのように、エージェントが正本の複数の位置を 1 回の変更で書き換えたことにし、
   * 本体が画面に送る記録を返す（docs/spec/agent-edits.md の「表のツールの編集」）。`changes` の位置（UTF-16）は
   * どれも変更の前の本文で、重ならず位置の順に並ぶ。範囲は最初の変更の始まりから最後の変更の終わりまで
   * （間の変えていないテキストを含む）で、消したテキスト・入れたテキストはその範囲の前と後のテキスト。
   */
  agentChanges(
    changes: { index: number; remove: number; insert: string }[],
    record: {
      editId: string;
      sessionId: string | null;
      agentName: string;
      tool: string;
      at: string;
    },
  ): AgentEditRecord {
    const before = this.text.toString();
    const first = changes[0].index;
    const last = changes[changes.length - 1];
    const deletedText = before.slice(first, last.index + last.remove);
    let insertedText = "";
    let cursor = first;
    for (const change of changes) {
      insertedText += before.slice(cursor, change.index) + change.insert;
      cursor = change.index + change.remove;
    }
    this.doc.transact(() => {
      for (const change of [...changes].reverse()) {
        if (change.remove > 0) this.text.delete(change.index, change.remove);
        if (change.insert) this.text.insert(change.index, change.insert);
      }
    }, record.editId);
    const encode = (at: number, assoc: number) =>
      toBase64(
        Y.encodeRelativePosition(Y.createRelativePositionFromTypeIndex(this.text, at, assoc)),
      );
    const start = encode(first, 0);
    const end = insertedText === "" ? start : encode(first + insertedText.length, -1);
    return { ...record, color: editColor(record), deletedText, insertedText, start, end };
  }

  /**
   * アプリの外での変更を取り込んだことにする: 正本の `index`（UTF-16）から `length` 文字を `text` に置き換える。
   * 人間の編集ではないので、ウィンドウには Update で届く。
   */
  externalReplace(index: number, length: number, text: string): void {
    this.doc.transact(() => {
      this.text.delete(index, length);
      this.text.insert(index, text);
    }, "external");
  }

  /**
   * `page` を、ラベル `label` の文書のウィンドウとしてこの正本につなぐ（`page.goto` の前に呼ぶ）。ウィンドウの
   * タブは、この正本の文書（ID `doc-1`、`a.md`）の 1 つだけにする（`document_window_tabs`）。タブの操作の
   * コマンドは何もしない。`extra` のコマンドも模す（呼ばれたことは window.__IPC_CALLS__ に残る）。
   */
  async attach(page: Page, label: string, extra: IpcHandlers = {}): Promise<void> {
    this.page = page;
    await page.exposeFunction("__fakeCanonical", (cmd: string, args: number[] | null) =>
      this.handle(cmd, args),
    );
    await page.addInitScript(() => {
      const w = window as unknown as Record<string, unknown>;
      w.__callCanonical = async (cmd: string, args: unknown) => {
        const result = (await (
          w.__fakeCanonical as (
            c: string,
            a: unknown,
          ) => Promise<{ value?: unknown; error?: string }>
        )(cmd, args)) as { value?: unknown; error?: string };
        // Tauri と同じく、失敗は文字列で投げる。
        if (result.error !== undefined) throw result.error;
        return result.value;
      };
      w.__deliverToWindow = (bytes: number[]) => {
        const channel = w.__syncChannel as { onmessage: (m: number[]) => void } | undefined;
        channel?.onmessage(bytes);
      };
    });
    await mockIpc(
      page,
      {
        document_sync_connect: (args) => {
          const w = window as unknown as Record<string, unknown>;
          w.__syncChannel = (args as { channel: unknown }).channel;
          return (w.__callCanonical as (c: string, a: unknown) => Promise<unknown>)(
            "connect",
            null,
          );
        },
        document_sync: (args) => {
          const w = window as unknown as Record<string, unknown>;
          const bytes = Array.from(args as Uint8Array);
          return (w.__callCanonical as (c: string, a: unknown) => Promise<unknown>)("sync", bytes);
        },
        // エージェントの編集の見え方（e2e/agent-edits.spec.ts などは extra で差し替える）。
        agent_edits_connect: () => ({ sessions: [], edits: [] }),
        // タブ（docs/spec/app.md の「タブ」）。e2e/app.spec.ts などは extra で差し替える。
        document_window_tabs: () => ({
          revision: 1,
          tabs: [{ documentId: "doc-1", name: "a.md", path: "/Users/u/a.md", dirty: false }],
          selected: "doc-1",
        }),
        tab_select: () => null,
        tab_select_number: () => null,
        tab_step: () => null,
        tab_close: () => null,
        document_view_mode: () => null,
        document_preview_mode: () => null,
        // ウィンドウの記録（docs/spec/app.md の「ウィンドウの復元」）。開き直したウィンドウではない。
        window_session_state: () => null,
        window_restore_state: () => null,
        // 表の行の番号・列の見出しのメニュー。項目は window.__IPC_CALLS__ に残り、選んだことはイベント
        // `table-context-menu` で送る。
        table_context_menu: () => null,
        // コメント（docs/spec/comments.md の「画面」）。スレッドはないものとし、呼んだことは window.__IPC_CALLS__ に残る。
        comments_connect: () => [],
        comment_target: () => null,
        agent_edit_target: () => null,
        editor_context_menu: () => null,
        ...extra,
        document_flushed: () => {
          const w = window as unknown as Record<string, unknown>;
          return (w.__callCanonical as (c: string, a: unknown) => Promise<unknown>)(
            "flushed",
            null,
          );
        },
      },
      { label },
    );
  }

  private async handle(
    cmd: string,
    args: number[] | null,
  ): Promise<{ value?: unknown; error?: string }> {
    if (cmd === "connect") {
      this.connects += 1;
      return { value: { name: "a.md", path: "/Users/u/a.md" } };
    }
    if (cmd === "flushed") {
      this.flushed.push(this.content());
      return { value: null };
    }
    if (cmd !== "sync" || args === null) return { error: `模していないコマンド: ${cmd}` };
    if (this.failing || this.failuresLeft > 0) {
      this.failuresLeft = Math.max(0, this.failuresLeft - 1);
      this.failures += 1;
      return { error: "本体に送れません" };
    }
    const message = Uint8Array.from(args);
    const decoder = decoding.createDecoder(message);
    const reply = encoding.createEncoder();
    const type = syncProtocol.readSyncMessage(decoder, reply, this.doc, FROM_WINDOW);
    if (encoding.length(reply) > 0) this.send(encoding.toUint8Array(reply));
    if (type === syncProtocol.messageYjsSyncStep1) {
      const step1 = encoding.createEncoder();
      syncProtocol.writeSyncStep1(step1, this.doc);
      this.send(encoding.toUint8Array(step1));
    }
    await this.outgoing;
    return { value: null };
  }

  private send(message: Uint8Array): void {
    const page = this.page;
    if (!page) return;
    const bytes = Array.from(message);
    this.outgoing = this.outgoing.then(() =>
      page.evaluate((b) => {
        const w = window as unknown as { __deliverToWindow: (m: number[]) => void };
        w.__deliverToWindow(b);
      }, bytes),
    );
  }
}
