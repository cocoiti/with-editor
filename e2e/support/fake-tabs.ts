import type { Page } from "@playwright/test";
import { toBase64 } from "lib0/buffer";
import * as decoding from "lib0/decoding";
import * as encoding from "lib0/encoding";
import * as syncProtocol from "y-protocols/sync";
import * as Y from "yjs";
import { editColor } from "./fake-agent-colors";
import type { AgentEditRecord } from "./fake-canonical";
import { emitEvent, type IpcHandlers, mockIpc } from "./mock-ipc";

/** 本体が文書のウィンドウに送るタブの並び（イベント `document-tabs` と `document_window_tabs` の戻り値）。 */
export interface TabsPayload {
  revision: number;
  /** `path` は絶対パス。名称未設定の文書（docs/spec/files.md の「新しく作る」）は `null`。 */
  tabs: { documentId: string; name: string; path: string | null; dirty: boolean }[];
  /** 選んでいるタブの文書の ID（タブが 0 個のフォルダのウィンドウでは null）。 */
  selected: string | null;
  /** フォルダのウィンドウの開いたフォルダ（docs/spec/folders.md）。フォルダを開いていないウィンドウでは付けない。 */
  folder?: { path: string; name: string };
}

/** 開いておくファイル。 */
export interface FakeFile {
  name: string;
  /** 絶対パス（省略すると `/Users/u/{name}`）。名称未設定の文書は `null`。 */
  path?: string | null;
  content: string;
  /**
   * 本体が読んだファイルの文字コード・BOM・改行コード（`document_sync_connect` で画面に渡す。省略すると BOM のない
   * `UTF-8`・`LF`）。下端の欄の文字コードと改行コードの要素（docs/spec/app.md の「ウィンドウ」）に出る。
   */
  encoding?: string;
  bom?: boolean;
  lineEnding?: "LF" | "CRLF";
  /** 本体が読んだファイルの LF と CRLF が混ざっていたときの数（改行コードが混ざっていることの帯。省略すると出ない）。 */
  mixedLineEndings?: { lf: number; crlf: number } | null;
}

/** 画面から届いた更新を正本に入れるときの出どころ（送り返さない）。 */
const FROM_WINDOW = "fake-tabs:window";

/** 1 つの文書の正本（Yjs の `Doc`、共有の文字列の名前は `content`）。 */
class FakeDocument {
  readonly doc = new Y.Doc();
  readonly text: Y.Text;
  dirty = false;
  /** 真のあいだ、画面→本体の送信をすべて失敗させる。 */
  failing = false;
  failures = 0;
  connects = 0;
  /** 本体につないだときに画面に渡すエージェントの記録とセッション（`agent_edits_connect`）。 */
  snapshot: { sessions: unknown[]; edits: AgentEditRecord[] } = { sessions: [], edits: [] };
  /** 本体が読んだファイルの文字コード・BOM・改行コード（{@link FakeFile}）。 */
  encoding = "UTF-8";
  bom = false;
  lineEnding: "LF" | "CRLF" = "LF";
  mixedLineEndings: { lf: number; crlf: number } | null = null;

  constructor(
    readonly id: string,
    public name: string,
    public path: string | null,
    content: string,
    clientId: number,
  ) {
    this.doc.clientID = clientId;
    this.text = this.doc.getText("content");
    this.text.insert(0, content);
  }

  content(): string {
    return this.text.toString();
  }
}

/**
 * タブのある文書のウィンドウ（ラベル `window-1`）の本体を Node の側で模したもの（docs/spec/app.md の「タブ」・
 * docs/adr/2026-12-01-agent-color-by-name.md）。
 *
 * - タブの並びと選んでいるタブを持ち、変えたら `document-tabs` を送る。画面からの `tab_select`・`tab_select_number`・
 *   `tab_step`・`tab_close` は SPEC の「選ぶ・切り替える」「閉じる」のとおりに並びを変える
 * - 文書ごとに正本を持ち、`document_sync_connect`（引数 `documentId`）の Channel と `document_sync`（ヘッダ
 *   `document-id`）で y-sync のメッセージをやりとりする。画面から人間の変更が届いたらその文書を未保存にする
 * - 呼ばれたコマンドは window.__IPC_CALLS__ に残る
 */
export class FakeTabs {
  private readonly docs = new Map<string, FakeDocument>();
  private order: string[] = [];
  private selectedId: string | null;
  private revision = 1;
  private nextId = 1;
  private page: Page | null = null;
  private outgoing: Promise<void> = Promise.resolve();

  /** フォルダのウィンドウにするときの開いたフォルダ（`page.goto` の前に置く。e2e/support/fake-folder.ts）。 */
  folder: { path: string; name: string } | null = null;

  /** `files` をこの順にタブにし、`selected` 番目（0 から。省略するといちばん右）を選ぶ。 */
  constructor(files: FakeFile[], selected = files.length - 1) {
    for (const file of files) this.add(file);
    this.selectedId = this.order[selected] ?? null;
  }

  /** 文書の ID（左から `doc-1`・`doc-2`…）。 */
  ids(): string[] {
    return [...this.order];
  }

  selected(): string | null {
    return this.selectedId;
  }

  /** 開いているファイル（パスが同じもの）の文書の ID。 */
  idOfPath(path: string): string | undefined {
    return this.order.find((id) => this.doc(id).path === path);
  }

  /** 文書 `id` の正本の内容（MCP の `read_document` が読むもの）。 */
  content(id: string): string {
    return this.doc(id).content();
  }

  doc(id: string): FakeDocument {
    const doc = this.docs.get(id);
    if (!doc) throw new Error(`文書 ${id} はない`);
    return doc;
  }

  /** 今のタブの並び。 */
  payload(): TabsPayload {
    return {
      revision: this.revision,
      tabs: this.order.map((id) => {
        const d = this.doc(id);
        return { documentId: id, name: d.name, path: d.path, dirty: d.dirty };
      }),
      selected: this.selectedId,
      ...(this.folder ? { folder: this.folder } : {}),
    };
  }

  /** これまでにページへ送ると決めたメッセージを送り終えるまで待つ（本体のイベントをそのあとに送るため）。 */
  sent(): Promise<void> {
    return this.outgoing;
  }

  /**
   * `page` を、この本体の文書のウィンドウ（ラベル `window-1`）としてつなぐ（`page.goto` の前に呼ぶ）。
   * `extra` のコマンドも模す（e2e/support/fake-comments.ts のコメントのコマンドなど）。
   */
  async attach(page: Page, extra: IpcHandlers = {}): Promise<void> {
    this.page = page;
    await page.exposeFunction("__fakeTabs", (cmd: string, args: unknown) => this.handle(cmd, args));
    await page.addInitScript(() => {
      const w = window as unknown as Record<string, unknown>;
      const channels: Record<string, { onmessage: (m: ArrayLike<number>) => void }> = {};
      w.__tabChannels = channels;
      w.__callTabs = async (cmd: string, args: unknown) => {
        const result = (await (
          w.__fakeTabs as (c: string, a: unknown) => Promise<{ value?: unknown; error?: string }>
        )(cmd, args)) as { value?: unknown; error?: string };
        // Tauri と同じく、失敗は文字列で投げる。
        if (result.error !== undefined) throw result.error;
        return result.value;
      };
      w.__deliverToTab = (id: string, bytes: ArrayLike<number>) => {
        channels[id]?.onmessage(bytes);
      };
    });
    const call = (cmd: string) =>
      `(args) => window.__callTabs(${JSON.stringify(cmd)}, args === undefined ? null : args)`;
    await mockIpc(
      page,
      {
        document_window_tabs: new Function(`return ${call("tabs")}`)(),
        tab_select: new Function(`return ${call("select")}`)(),
        tab_select_number: new Function(`return ${call("selectNumber")}`)(),
        tab_step: new Function(`return ${call("step")}`)(),
        tab_close: new Function(`return ${call("close")}`)(),
        agent_edits_connect: new Function(`return ${call("agentEdits")}`)(),
        document_flushed: new Function(`return ${call("flushed")}`)(),
        document_save_in_place: () => null,
        document_save_as: () => null,
        // 選んでいるタブの出し方（メニューの「表で表示」「テキストで表示」のため）。window.__IPC_CALLS__ に残る。
        document_view_mode: () => null,
        document_preview_mode: () => null,
        // ウィンドウの記録（docs/spec/app.md の「ウィンドウの復元」）。開き直したウィンドウではない。
        window_session_state: () => null,
        window_restore_state: () => null,
        document_use_disk: () => null,
        document_keep_mine: () => null,
        document_dismiss_line_endings: () => null,
        // 表の行の番号・列の見出しのメニュー。項目は window.__IPC_CALLS__ に残り、選んだことはイベント
        // `table-context-menu` で送る。
        table_context_menu: () => null,
        // コメント（docs/spec/comments.md の「画面」）。スレッドはないものとし、呼んだことは window.__IPC_CALLS__ に残る。
        comments_connect: () => [],
        comment_target: () => null,
        agent_edit_target: () => null,
        editor_context_menu: () => null,
        ...extra,
        document_sync_connect: (args) => {
          const w = window as unknown as Record<string, unknown>;
          const { documentId, channel } = args as { documentId: string; channel: unknown };
          (w.__tabChannels as Record<string, unknown>)[documentId] = channel;
          return (w.__callTabs as (c: string, a: unknown) => Promise<unknown>)("connect", {
            documentId,
          });
        },
        document_sync: (args, options) => {
          const w = window as unknown as Record<string, unknown>;
          const headers = (options as { headers?: unknown } | undefined)?.headers;
          const documentId =
            headers instanceof Headers
              ? headers.get("document-id")
              : Array.isArray(headers)
                ? (headers.find((h: [string, string]) => h[0] === "document-id") ?? [])[1]
                : (headers as Record<string, string> | undefined)?.["document-id"];
          const bytes = Array.from(args as Uint8Array);
          return (w.__callTabs as (c: string, a: unknown) => Promise<unknown>)("sync", {
            documentId,
            bytes,
          });
        },
      },
      { label: "window-1" },
    );
  }

  /** 新しいファイルを、選んでいるタブのすぐ右に開いて選ぶ（Cmd+O）。文書の ID を返す。 */
  async open(file: FakeFile): Promise<string> {
    const at =
      this.selectedId === null ? this.order.length : this.order.indexOf(this.selectedId) + 1;
    const id = this.add(file, at);
    this.selectedId = id;
    await this.changed();
    return id;
  }

  /** 本体の側でタブを選んだ（メニューの「次のタブを表示」・すでに開いているファイルを開き直す）。 */
  async select(id: string): Promise<void> {
    this.doc(id);
    this.selectedId = id;
    await this.changed();
  }

  /** 本体の側でタブを閉じた（Cmd+W）。 */
  async close(id: string): Promise<void> {
    this.closeTab(id);
    await this.changed();
  }

  /** 文書 `id` を「別の場所に保存」で `name`（パスは `path`、省略すると `/Users/u/{name}`）にしたことにする。 */
  async rename(id: string, name: string, path = `/Users/u/${name}`): Promise<void> {
    const d = this.doc(id);
    d.name = name;
    d.path = path;
    await this.changed();
  }

  /**
   * 名称未設定の文書 `id` を最初の保存（docs/spec/files.md の「新しく作る」）で `name`（パスは `path`、省略すると
   * `/Users/u/{name}`）に書けたことにする。タブの名前とパスが変わり、未保存の印が消える。
   */
  async firstSave(id: string, name: string, path = `/Users/u/${name}`): Promise<void> {
    const d = this.doc(id);
    d.name = name;
    d.path = path;
    d.dirty = false;
    await this.changed();
  }

  /** 文書 `id` の保存の状態（未保存の印）を変える。 */
  async setDirty(id: string, dirty: boolean): Promise<void> {
    this.doc(id).dirty = dirty;
    await this.changed();
  }

  /** エージェントが文書 `id` の正本の `index`（UTF-16）に `text` を入れたことにする（記録は送らない）。 */
  agentInsert(id: string, text: string, index?: number): void {
    const d = this.doc(id);
    d.doc.transact(() => d.text.insert(index ?? d.text.length, text), "agent");
  }

  /**
   * エージェントが文書 `id` の正本の `index` から `remove` 文字を消して `insert` を入れたことにし、本体が送る
   * 記録のイベント `agent-edit-added`（`documentId` 付き）を送る。範囲の符号化は e2e/support/fake-canonical.ts と同じ。
   */
  async agentEdit(
    id: string,
    index: number,
    remove: number,
    insert: string,
    record: {
      editId: string;
      sessionId: string | null;
      agentName: string;
      tool: string;
      at: string;
    },
  ): Promise<AgentEditRecord> {
    const d = this.doc(id);
    const deletedText = d.content().slice(index, index + remove);
    d.doc.transact(() => {
      if (remove > 0) d.text.delete(index, remove);
      if (insert) d.text.insert(index, insert);
    }, record.editId);
    const encode = (at: number, assoc: number) =>
      toBase64(Y.encodeRelativePosition(Y.createRelativePositionFromTypeIndex(d.text, at, assoc)));
    const start = encode(index, 0);
    const end = insert === "" ? start : encode(index + insert.length, -1);
    const edit: AgentEditRecord = {
      ...record,
      color: editColor(record),
      deletedText,
      insertedText: insert,
      start,
      end,
    };
    await this.outgoing;
    await emitEvent(this.requirePage(), "agent-edit-added", { documentId: id, ...edit });
    return edit;
  }

  private add(file: FakeFile, at = this.order.length): string {
    const id = `doc-${this.nextId}`;
    const d = new FakeDocument(
      id,
      file.name,
      file.path === undefined ? `/Users/u/${file.name}` : file.path,
      file.content,
      this.nextId,
    );
    if (file.encoding) d.encoding = file.encoding;
    if (file.bom) d.bom = file.bom;
    if (file.lineEnding) d.lineEnding = file.lineEnding;
    if (file.mixedLineEndings) d.mixedLineEndings = file.mixedLineEndings;
    this.nextId += 1;
    d.doc.on("update", (update: Uint8Array, origin: unknown) => {
      if (origin === FROM_WINDOW) return;
      const encoder = encoding.createEncoder();
      syncProtocol.writeUpdate(encoder, update);
      this.send(id, encoding.toUint8Array(encoder));
    });
    this.docs.set(id, d);
    this.order.splice(at, 0, id);
    return id;
  }

  private closeTab(id: string): void {
    const index = this.order.indexOf(id);
    if (index < 0) return;
    this.order.splice(index, 1);
    if (this.selectedId === id) {
      this.selectedId = this.order[Math.min(index, this.order.length - 1)] ?? null;
    }
  }

  /**
   * 並びが変わったので `document-tabs` を送り、届くまで待つ。画面からのコマンド（{@link FakeTabs.handle}）の中でも
   * 待ってから応答を返す。待たずに投げると、テストが終わってページが閉じたあとに送りが失敗し、テストが落ちる（#128）。
   */
  private async changed(): Promise<void> {
    this.revision += 1;
    if (this.page) await emitEvent(this.page, "document-tabs", this.payload());
  }

  private requirePage(): Page {
    if (!this.page) throw new Error("ページにつないでいない");
    return this.page;
  }

  private async handle(cmd: string, args: unknown): Promise<{ value?: unknown; error?: string }> {
    const a = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      case "tabs":
        return { value: this.payload() };
      case "select": {
        const id = String(a.documentId);
        if (!this.order.includes(id)) return { error: `タブ ${id} はない` };
        if (id !== this.selectedId) {
          this.selectedId = id;
          await this.changed();
        }
        return { value: null };
      }
      case "selectNumber": {
        const n = Number(a.number);
        const index = n === 9 ? this.order.length - 1 : n - 1;
        const id = this.order[index];
        if (n >= 1 && n <= 9 && id !== undefined && id !== this.selectedId) {
          this.selectedId = id;
          await this.changed();
        }
        return { value: null };
      }
      case "step": {
        if (this.order.length > 1) {
          const i = this.selectedId === null ? 0 : this.order.indexOf(this.selectedId);
          const next = (i + (a.forward ? 1 : -1) + this.order.length) % this.order.length;
          this.selectedId = this.order[next];
          await this.changed();
        }
        return { value: null };
      }
      case "close": {
        this.closeTab(String(a.documentId));
        await this.changed();
        return { value: null };
      }
      case "agentEdits":
        return { value: this.doc(String(a.documentId)).snapshot };
      case "flushed":
        return { value: null };
      case "connect": {
        const d = this.doc(String(a.documentId));
        d.connects += 1;
        return {
          value: {
            name: d.name,
            path: d.path,
            saveError: null,
            missing: false,
            invalidEncoding: null,
            encoding: d.encoding,
            bom: d.bom,
            lineEnding: d.lineEnding,
            mixedLineEndings: d.mixedLineEndings,
          },
        };
      }
      case "sync":
        return this.sync(String(a.documentId), a.bytes as number[]);
      default:
        return { error: `模していないコマンド: ${cmd}` };
    }
  }

  private async sync(id: string, bytes: number[]): Promise<{ value?: unknown; error?: string }> {
    const d = this.docs.get(id);
    if (!d) return { error: `文書 ${id} はない` };
    if (d.failing) {
      d.failures += 1;
      return { error: "本体に送れません" };
    }
    const before = d.content();
    const decoder = decoding.createDecoder(Uint8Array.from(bytes));
    const reply = encoding.createEncoder();
    const type = syncProtocol.readSyncMessage(decoder, reply, d.doc, FROM_WINDOW);
    if (encoding.length(reply) > 0) this.send(id, encoding.toUint8Array(reply));
    if (type === syncProtocol.messageYjsSyncStep1) {
      const step1 = encoding.createEncoder();
      syncProtocol.writeSyncStep1(step1, d.doc);
      this.send(id, encoding.toUint8Array(step1));
    }
    await this.outgoing;
    // 人間の変更が届いたら、書き終わるまで未保存（本体はタブの印を document-tabs で送る）。
    if (d.content() !== before && !d.dirty) {
      d.dirty = true;
      await this.changed();
    }
    return { value: null };
  }

  private send(id: string, message: Uint8Array): void {
    const page = this.page;
    if (!page) return;
    // ページへは base64 の文字列で渡す。数の配列のまま渡すと、Playwright が数を 1 つずつ包んで送るため、
    // 100 万文字の文書（約 1MB の更新）では受け渡しが重く、CI の負荷によっては 5 秒の待ちを超えた（#116）。
    const encoded = toBase64(message);
    this.outgoing = this.outgoing.then(() =>
      page.evaluate(
        ([i, b]) => {
          const w = window as unknown as {
            __deliverToTab: (id: string, m: ArrayLike<number>) => void;
          };
          const binary = atob(b);
          const bytes = new Uint8Array(binary.length);
          for (let k = 0; k < binary.length; k += 1) bytes[k] = binary.charCodeAt(k);
          w.__deliverToTab(i, bytes);
        },
        [id, encoded] as const,
      ),
    );
    // 待つのは sync と agentEdit。誰も待たないうちにページが閉じても、拒否を未処理のままにしない（#128）。
    this.outgoing.catch(() => undefined);
  }
}
