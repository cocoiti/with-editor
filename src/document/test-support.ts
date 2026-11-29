import * as decoding from "lib0/decoding";
import * as encoding from "lib0/encoding";
import * as syncProtocol from "y-protocols/sync";
import * as Y from "yjs";
import type { TabInfo, TabsBackend, TabsState } from "./backend";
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

/** 単体テスト用の、1 つのタブの情報。 */
export function tabInfo(
  documentId: string,
  name = "a.md",
  path: string | null = `/tmp/${name}`,
): TabInfo {
  return { documentId, name, path, dirty: false };
}

/**
 * 単体テスト用に、本体のタブの操作（src-tauri/src/commands/tabs.rs）を模したもの。並びと選んでいるタブを持ち、
 * 操作を `calls` に残す。変えたら `onChange` に新しい状態を渡す（本体の `document-tabs` の代わり）。
 */
export function fakeTabsBackend(
  tabs: TabInfo[] = [tabInfo("doc-1")],
  selected: string | null = tabs[0]?.documentId ?? null,
  folder: TabsState["folder"] = null,
) {
  let state: TabsState = { revision: 1, tabs, selected, folder };
  const calls: unknown[][] = [];
  let onChange: (state: TabsState) => void = () => {};
  const change = (next: Partial<TabsState>) => {
    state = { ...state, ...next, revision: state.revision + 1 };
    onChange(state);
  };
  const backend: TabsBackend = {
    current: async () => state,
    async select(documentId) {
      calls.push(["select", documentId]);
      change({ selected: documentId });
    },
    async selectNumber(number) {
      calls.push(["selectNumber", number]);
    },
    async step(forward) {
      calls.push(["step", forward]);
    },
    async close(documentId) {
      calls.push(["close", documentId]);
    },
  };
  return {
    backend,
    calls,
    state: () => state,
    change,
    /** 変えたことを受け取る（`document-tabs` を送る代わり）。 */
    onChange(handler: (state: TabsState) => void) {
      onChange = handler;
    },
  };
}
