import * as decoding from "lib0/decoding";
import * as encoding from "lib0/encoding";
import * as syncProtocol from "y-protocols/sync";
import * as Y from "yjs";
import type { DocumentWindowInfo, SyncTransport } from "./sync";

/** 模した本体で、ウィンドウから届いた更新を正本に入れるときの出どころ。 */
const HUMAN_ORIGIN = "human:doc-1";

/**
 * 単体テスト用に、本体の同期の窓口（crates/with-editor-core/src/sync.rs）を Yjs で模したもの。
 * `doc` が正本。`failSends` で、次から何回の送信を失敗させるかを決める（`Infinity` で失敗し続ける）。
 */
export function fakeSyncBackend(content = "", info: DocumentWindowInfo = defaultInfo) {
  const doc = new Y.Doc();
  if (content) doc.getText("content").insert(0, content);
  let onMessage: ((message: Uint8Array) => void) | null = null;
  let failing = 0;
  const sent: Uint8Array[] = [];

  const deliver = (bytes: Uint8Array) => onMessage?.(bytes);
  doc.on("update", (update: Uint8Array, origin: unknown) => {
    if (origin === HUMAN_ORIGIN) return;
    const encoder = encoding.createEncoder();
    syncProtocol.writeUpdate(encoder, update);
    deliver(encoding.toUint8Array(encoder));
  });

  const transport: SyncTransport = {
    async connect(handler) {
      onMessage = handler;
      return info;
    },
    async send(message) {
      if (failing > 0) {
        failing -= 1;
        throw "同期の窓口がありません";
      }
      sent.push(message);
      const reply = encoding.createEncoder();
      const type = syncProtocol.readSyncMessage(
        decoding.createDecoder(message),
        reply,
        doc,
        HUMAN_ORIGIN,
      );
      if (encoding.length(reply) > 0) deliver(encoding.toUint8Array(reply));
      if (type === syncProtocol.messageYjsSyncStep1) {
        const step1 = encoding.createEncoder();
        syncProtocol.writeSyncStep1(step1, doc);
        deliver(encoding.toUint8Array(step1));
      }
    },
  };

  return {
    doc,
    transport,
    /** 正本の今の内容。 */
    text: () => doc.getText("content").toString(),
    /** 次から `count` 回の送信を失敗させる。 */
    failSends(count: number) {
      failing = count;
    },
    /** 届いたメッセージ（失敗したものは含まない）。 */
    sent,
    /** 本体から読めないものを送ったことにする。 */
    deliver,
  };
}

const defaultInfo: DocumentWindowInfo = { name: "a.md", path: "/tmp/a.md" };

/** 単体テスト用の時計。`advance` で、`ms` までに来るタイマーを呼ぶ。 */
export function fakeTimers() {
  const timers: { at: number; callback: () => void }[] = [];
  let now = 0;
  return {
    setTimer: (callback: () => void, ms: number) => {
      timers.push({ at: now + ms, callback });
    },
    async advance(ms: number) {
      now += ms;
      for (;;) {
        const index = timers.findIndex((t) => t.at <= now);
        if (index < 0) break;
        const [timer] = timers.splice(index, 1);
        timer.callback();
        await flush();
      }
      await flush();
    },
    pending: () => timers.length,
  };
}

/** 約束（Promise）の続きを流し切る。 */
export async function flush(): Promise<void> {
  for (let i = 0; i < 10; i += 1) await Promise.resolve();
}
