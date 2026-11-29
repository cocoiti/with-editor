import * as decoding from "lib0/decoding";
import * as encoding from "lib0/encoding";
import * as syncProtocol from "y-protocols/sync";
import * as Y from "yjs";

/** 本体（正本）へ送れなかったときに、つなぎ直すまでの間（ms）。docs/spec/sync.md の「ウィンドウと正本の同期が途切れたとき」。 */
export const RECONNECT_DELAY_MS = 1000;

/** 続けて送れなかった回数がこれに達したら、同期できないことを知らせる（docs/spec/sync.md）。 */
export const FAILURES_BEFORE_NOTICE = 3;

/**
 * 本体から届いた更新を画面の `Y.Doc` に入れるときの出どころ。エディタの入力とは違う出どころなので、
 * 人間の取り消しの履歴（`Y.UndoManager`）はこれを追わない（EDIT-004）。
 */
export const BACKEND_ORIGIN = "with-editor:backend";

/** 開いている文書（本体の `DocumentWindowInfo`）。 */
export interface DocumentWindowInfo {
  /** 文書のファイル名。 */
  name: string;
  /** 文書の絶対パス。名称未設定の文書（docs/spec/files.md の「新しく作る」）は `null`。 */
  path: string | null;
  /** 最後に書けなかったときの帯の文言（`保存できません: {理由}`）。書けていれば `null`（docs/spec/files.md）。 */
  saveError?: string | null;
  /** ファイルがなくなっている（docs/spec/files.md の「ファイルがなくなったとき」）。 */
  missing?: boolean;
  /** アプリの外で文書の文字コードとして正しくない内容に変わったときの、その文字コードの名前（docs/spec/files.md の「外部の変更」）。 */
  invalidEncoding?: string | null;
  /** アプリの外でテキストでない内容に変わった（docs/spec/files.md の「外部の変更」）。 */
  notText?: boolean;
  /** 未保存の間にアプリの外でファイルが変わった（docs/spec/files.md の「未保存の変更があるとき」）。 */
  externalChange?: boolean;
  /** 文書の文字コードの名前（docs/spec/files.md の「文字コード」の「名前」）。 */
  encoding?: string;
  /** 文書の文字コードが BOM 付きか。 */
  bom?: boolean;
  /** 保存するときに書く改行コード（docs/spec/files.md の「改行コード」）。 */
  lineEnding?: "LF" | "CRLF";
  /** 読んだファイルの LF と CRLF が混ざっていたときの、その数（docs/spec/files.md の「混ざっているとき」）。 */
  mixedLineEndings?: MixedLineEndings | null;
  /** 控えから復元した文書で、初めてつないだ（知らせを出す。docs/spec/files.md の「復元」）。 */
  restored?: boolean;
}

/** LF と CRLF が混ざった改行の数（本体の `with_editor_core::text::MixedLineEndings`）。 */
export interface MixedLineEndings {
  /** 前に `\r` の付かない `\n` の数。 */
  lf: number;
  /** `\r\n` の数。 */
  crlf: number;
}

/**
 * 本体の同期の窓口とのやりとり。メッセージは y-sync（y-protocols の sync）の 1 つ分のバイト列
 * （docs/adr/2026-11-28-window-sync-over-ipc.md）。
 */
export interface SyncTransport {
  /** 本体の窓口につなぐ（つなぎ直すときも呼ぶ）。本体からのメッセージは `onMessage` に届く。 */
  connect(onMessage: (message: Uint8Array) => void): Promise<DocumentWindowInfo>;
  /** 本体へメッセージを 1 つ送る。送れなかったら失敗する。 */
  send(message: Uint8Array): Promise<void>;
}

export interface DocumentSyncOptions {
  /** 同期できないことを知らせる（`true`）・知らせを消す（`false`）。 */
  onTrouble?: (troubled: boolean) => void;
  /** 本体から SyncStep2 が届き、正本の内容がそろったとき（最初の 1 回とつなぎ直したあと）。 */
  onSynced?: () => void;
  /** 本体の窓口につないだとき。初めてつないだときも、つなぎ直したときも呼ぶ。 */
  onConnected?: (info: DocumentWindowInfo) => void;
  /**
   * 同期できないことを知らせている間に、まだ本体へ送れていない変更があるか（`true`）・なくなったか（`false`）。
   * ある間は、本体が未保存の印を出し続ける（docs/spec/sync.md の「ウィンドウと正本の同期が途切れたとき」）。
   */
  onUnsent?: (unsent: boolean) => void;
  /** 単体テストで時計を差し替える。 */
  setTimer?: (callback: () => void, ms: number) => unknown;
}

export interface DocumentSync {
  /** 本体につないで同期を始める。初めてつなげた（失敗してつなぎ直したときはつながった）ら、文書の情報で解決する。 */
  start(): Promise<DocumentWindowInfo>;
  /**
   * 送っている途中の変更がすべて本体に届く（または送れなかった）まで待つ。閉じる・保存・終了の前に、画面で
   * 打ったばかりの変更を正本に入れるために使う（docs/spec/files.md の「保存」「閉じる」）。送れなかった変更が
   * 残っていなければ `true`。
   */
  flush(): Promise<boolean>;
  /** 同期をやめる。 */
  destroy(): void;
}

function message(write: (encoder: encoding.Encoder) => void): Uint8Array {
  const encoder = encoding.createEncoder();
  write(encoder);
  return encoding.toUint8Array(encoder);
}

/**
 * 画面の `Y.Doc`（正本の複製）を本体の正本と同期する（docs/spec/sync.md）。
 * つないだら SyncStep1 を送り、本体の SyncStep2 で正本の内容を受け取る。画面での変更は Update ですぐに送る。
 * 送れなかったら 1 秒後につなぎ直し、SyncStep1 からやり直す（送れなかった変更は `Y.Doc` が持っているので、
 * 本体の SyncStep1 への返事の SyncStep2 で正本に入る）。続けて 3 回送れなかったら `onTrouble(true)`、
 * そのあと送れたら `onTrouble(false)` を呼ぶ。
 */
export function createDocumentSync(
  doc: Y.Doc,
  transport: SyncTransport,
  { onTrouble, onSynced, onConnected, onUnsent, setTimer = setTimeout }: DocumentSyncOptions = {},
): DocumentSync {
  let destroyed = false;
  let failures = 0;
  let troubled = false;
  let reconnectPending = false;
  /** 予約したつなぎ直しの番号。閉じる前にその場でつなぎ直したら、予約していた分は捨てる。 */
  let reconnectTicket = 0;
  /** 送れなかった変更があり、まだ正本にそろえ直したと確かめていない。 */
  let unsent = false;
  let resolveStart: ((info: DocumentWindowInfo) => void) | null = null;
  const inflight = new Set<Promise<unknown>>();
  const track = <T>(promise: Promise<T>): Promise<T> => {
    inflight.add(promise);
    void promise.finally(() => inflight.delete(promise));
    return promise;
  };

  /** 本体に知らせた「まだ送れていない変更がある」か。 */
  let reportedUnsent = false;
  const reportUnsent = () => {
    const next = troubled && unsent;
    if (reportedUnsent === next) return;
    reportedUnsent = next;
    onUnsent?.(next);
  };

  const setTroubled = (next: boolean) => {
    if (troubled === next) return;
    troubled = next;
    onTrouble?.(next);
    reportUnsent();
  };

  const failed = (error: unknown) => {
    if (destroyed) return;
    console.error("本体と同期できません", error);
    failures += 1;
    unsent = true;
    if (failures >= FAILURES_BEFORE_NOTICE) setTroubled(true);
    reportUnsent();
    scheduleReconnect();
  };

  const succeeded = () => {
    failures = 0;
    setTroubled(false);
  };

  const send = async (bytes: Uint8Array): Promise<boolean> => {
    if (destroyed) return false;
    try {
      await transport.send(bytes);
      succeeded();
      return true;
    } catch (error) {
      failed(error);
      return false;
    }
  };

  const receive = (bytes: Uint8Array) => {
    if (destroyed) return;
    const reply = encoding.createEncoder();
    let type: number;
    let unreadable: unknown = null;
    try {
      type = syncProtocol.readSyncMessage(
        decoding.createDecoder(bytes),
        reply,
        doc,
        BACKEND_ORIGIN,
        (error) => {
          unreadable = error;
        },
      );
    } catch (error) {
      unreadable = error;
      type = -1;
    }
    if (unreadable != null) {
      // 本体から読めないものが届いたら捨て、つなぎ直して内容をそろえる。
      console.error("本体から読めない同期のデータが届きました", unreadable);
      scheduleReconnect();
      return;
    }
    if (encoding.length(reply) > 0) void track(send(encoding.toUint8Array(reply)));
    if (type === syncProtocol.messageYjsSyncStep2) onSynced?.();
  };

  const connect = async () => {
    let info: DocumentWindowInfo;
    try {
      info = await transport.connect(receive);
    } catch (error) {
      failed(error);
      return;
    }
    if (destroyed) return;
    onConnected?.(info);
    resolveStart?.(info);
    resolveStart = null;
    await send(message((encoder) => syncProtocol.writeSyncStep1(encoder, doc)));
  };

  function scheduleReconnect() {
    if (reconnectPending || destroyed) return;
    reconnectPending = true;
    const ticket = ++reconnectTicket;
    setTimer(() => {
      if (ticket !== reconnectTicket) return;
      reconnectPending = false;
      if (!destroyed) void track(connect());
    }, RECONNECT_DELAY_MS);
  }

  const onUpdate = (update: Uint8Array, origin: unknown) => {
    // 本体から届いた更新は送り返さない。
    if (origin === BACKEND_ORIGIN) return;
    void track(send(message((encoder) => syncProtocol.writeUpdate(encoder, update))));
  };
  doc.on("update", onUpdate);

  return {
    start() {
      const started = new Promise<DocumentWindowInfo>((resolve) => {
        resolveStart = resolve;
      });
      void track(connect());
      return started;
    },
    async flush() {
      // 待っている間に送り始めたもの（SyncStep1 への返事など）も待つ。
      const settle = async () => {
        while (inflight.size > 0) await Promise.allSettled([...inflight]);
      };
      await settle();
      if (unsent && !destroyed) {
        // 送れなかった変更が残っている。つなぎ直しを待たずにその場でつなぎ直し、画面の内容をまるごと送る
        // （正本がすでに持っている部分は Yjs が重ねずに捨てる）。docs/spec/files.md の「閉じる」1。
        if (reconnectPending) {
          reconnectPending = false;
          reconnectTicket += 1;
          await track(connect());
        }
        const sent = await track(
          send(message((encoder) => syncProtocol.writeUpdate(encoder, Y.encodeStateAsUpdate(doc)))),
        );
        if (sent) {
          unsent = false;
          reportUnsent();
        }
        await settle();
      }
      return !unsent;
    },
    destroy() {
      destroyed = true;
      doc.off("update", onUpdate);
    },
  };
}
