import { afterEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import {
  BACKEND_ORIGIN,
  createDocumentSync,
  type DocumentSync,
  FAILURES_BEFORE_NOTICE,
  RECONNECT_DELAY_MS,
} from "./sync";
import { fakeSyncBackend, fakeTimers, flush } from "./test-support";

const syncs: DocumentSync[] = [];

function setup(content = "本文\n") {
  const backend = fakeSyncBackend(content);
  const timers = fakeTimers();
  const doc = new Y.Doc();
  const ytext = doc.getText("content");
  const onTrouble = vi.fn<(troubled: boolean) => void>();
  const onSynced = vi.fn();
  const sync = createDocumentSync(doc, backend.transport, {
    onTrouble,
    onSynced,
    setTimer: timers.setTimer,
  });
  syncs.push(sync);
  return { backend, timers, doc, ytext, sync, onTrouble, onSynced };
}

afterEach(() => {
  for (const sync of syncs.splice(0)) sync.destroy();
  vi.restoreAllMocks();
});

describe("createDocumentSync", () => {
  it("つないだら正本の内容を受け取り、文書の情報で解決する", async () => {
    const { ytext, sync, onSynced } = setup("一\n😀二\n");

    const info = await sync.start();
    await flush();

    expect(info).toEqual({ name: "a.md", path: "/tmp/a.md" });
    expect(ytext.toString()).toBe("一\n😀二\n");
    expect(onSynced).toHaveBeenCalled();
  });

  it("画面で打った文字はすぐに正本に入る", async () => {
    const { backend, ytext, sync } = setup("ab");
    await sync.start();
    await flush();

    ytext.insert(1, "人間");
    await flush();

    expect(backend.text()).toBe("a人間b");
  });

  it("正本の変更は画面に入り、出どころは本体なので送り返さない", async () => {
    const { backend, doc, ytext, sync } = setup("ab");
    await sync.start();
    await flush();
    const origins: unknown[] = [];
    doc.on("update", (_: Uint8Array, origin: unknown) => origins.push(origin));
    const sentBefore = backend.sent.length;

    backend.doc.getText("content").insert(0, "エージェント");
    await flush();

    expect(ytext.toString()).toBe("エージェントab");
    expect(origins).toEqual([BACKEND_ORIGIN]);
    expect(backend.sent.length).toBe(sentBefore);
  });

  it("送信が 1 回失敗したら、1 秒後につなぎ直して打った内容を正本に入れる（SYNC-009）", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { backend, timers, ytext, sync, onTrouble } = setup("本文\n");
    await sync.start();
    await flush();
    backend.failSends(1);

    ytext.insert(0, "あいう");
    await flush();
    expect(ytext.toString()).toBe("あいう本文\n");
    expect(backend.text()).toBe("本文\n");

    await timers.advance(RECONNECT_DELAY_MS - 1);
    expect(backend.text()).toBe("本文\n");
    await timers.advance(1);
    expect(backend.text()).toBe("あいう本文\n");
    expect(onTrouble).not.toHaveBeenCalled();
  });

  it("3 回続けて送れなかったら知らせ、つながったら知らせを消して失敗の間の内容を入れる（SYNC-010）", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { backend, timers, ytext, sync, onTrouble } = setup("本文\n");
    await sync.start();
    await flush();
    backend.failSends(Infinity);

    for (const [i, chunk] of ["一", "二", "三"].entries()) {
      ytext.insert(ytext.length, chunk);
      await flush();
      expect(onTrouble).toHaveBeenCalledTimes(i + 1 >= FAILURES_BEFORE_NOTICE ? 1 : 0);
    }
    expect(onTrouble).toHaveBeenLastCalledWith(true);
    // つなぎ直しも失敗している間は、知らせたまま。
    await timers.advance(RECONNECT_DELAY_MS);
    await timers.advance(RECONNECT_DELAY_MS);
    expect(onTrouble).toHaveBeenCalledTimes(1);
    expect(timers.pending()).toBe(1);

    // 送れるようになったら、次のつなぎ直しでそろう。
    backend.failSends(0);
    backend.doc.getText("content").insert(0, "エ");
    await timers.advance(RECONNECT_DELAY_MS);

    expect(onTrouble).toHaveBeenLastCalledWith(false);
    expect(backend.text()).toBe("エ本文\n一二三");
    expect(ytext.toString()).toBe(backend.text());
  });

  it("つなぐこと自体に失敗しても、1 秒後につなぎ直す", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { backend, timers, ytext, sync } = setup("本文\n");
    const connect = backend.transport.connect;
    let attempts = 0;
    backend.transport.connect = async (handler) => {
      attempts += 1;
      if (attempts === 1) throw "まだ開いていません";
      return connect(handler);
    };

    const started = sync.start();
    await flush();
    expect(attempts).toBe(1);
    await timers.advance(RECONNECT_DELAY_MS);

    await expect(started).resolves.toEqual({ name: "a.md", path: "/tmp/a.md" });
    expect(ytext.toString()).toBe("本文\n");
  });

  it("本体から読めないものが届いても文書は変えず、つなぎ直す", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { backend, timers, ytext, sync } = setup("本文\n");
    await sync.start();
    await flush();

    backend.deliver(new Uint8Array([2, 5, 1, 2]));
    expect(ytext.toString()).toBe("本文\n");
    expect(timers.pending()).toBe(1);
    await timers.advance(RECONNECT_DELAY_MS);
    ytext.insert(0, "後");
    await flush();

    expect(backend.text()).toBe("後本文\n");
  });

  it("やめたあとは送らない", async () => {
    const { backend, ytext, sync } = setup("本文\n");
    await sync.start();
    await flush();

    sync.destroy();
    ytext.insert(0, "後");
    await flush();

    expect(backend.text()).toBe("本文\n");
  });

  it("flush は送っている途中の変更が本体に届くまで待つ", async () => {
    const backend = fakeSyncBackend("ab");
    const held: (() => void)[] = [];
    let holding = false;
    const transport = {
      connect: backend.transport.connect,
      async send(message: Uint8Array) {
        if (holding) await new Promise<void>((resolve) => held.push(resolve));
        await backend.transport.send(message);
      },
    };
    const doc = new Y.Doc();
    const sync = createDocumentSync(doc, transport);
    syncs.push(sync);
    await sync.start();
    await flush();

    holding = true;
    doc.getText("content").insert(2, "人間");
    let flushed = false;
    const done = sync.flush().then(() => {
      flushed = true;
    });
    await flush();
    expect(flushed).toBe(false);
    expect(backend.text()).toBe("ab");

    held.forEach((release) => release());
    await done;
    expect(backend.text()).toBe("ab人間");
  });

  it("flush は送れずにつなぎ直しを待っている変更も、その場でつなぎ直して送り切る（FILE-064）", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { backend, timers, ytext, sync } = setup("ab");
    await sync.start();
    await flush();
    backend.failSends(1);

    ytext.insert(0, "x");
    await flush();
    expect(backend.text()).toBe("ab");

    expect(await sync.flush()).toBe(true);
    expect(backend.text()).toBe("xab");

    // 予約していたつなぎ直しは捨てる。
    await timers.advance(RECONNECT_DELAY_MS);
    expect(backend.text()).toBe("xab");
    expect(ytext.toString()).toBe("xab");
  });

  it("flush は送れなかったときも終わり、送れなかった変更が残っていることを返す（SYNC-015）", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { backend, ytext, sync } = setup("ab");
    await sync.start();
    await flush();
    backend.failSends(Infinity);

    ytext.insert(0, "x");

    expect(await sync.flush()).toBe(false);
    expect(backend.text()).toBe("ab");
  });

  it("同期できないと知らせている間に送れていない変更があることを知らせ、送れたら取り消す（SYNC-015）", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const backend = fakeSyncBackend("ab");
    const timers = fakeTimers();
    const doc = new Y.Doc();
    const onUnsent = vi.fn<(unsent: boolean) => void>();
    const sync = createDocumentSync(doc, backend.transport, {
      onUnsent,
      setTimer: timers.setTimer,
    });
    syncs.push(sync);
    await sync.start();
    await flush();
    backend.failSends(Infinity);

    for (let i = 0; i < FAILURES_BEFORE_NOTICE; i += 1) {
      doc.getText("content").insert(0, "x");
      await flush();
    }
    expect(onUnsent.mock.calls).toEqual([[true]]);

    backend.failSends(0);
    expect(await sync.flush()).toBe(true);
    expect(onUnsent.mock.calls).toEqual([[true], [false]]);
    expect(backend.text()).toBe("xxxab");
  });
});
