import type { Page } from "@playwright/test";

/**
 * 本体のコマンドの名前から、模した応答を返す関数への対応。2 つ目の引数は `invoke` の options（ヘッダなど）。
 * `document_sync` の文書の ID はヘッダ `document-id` に入る。
 */
export type IpcHandlers = Record<string, (args: unknown, options?: unknown) => unknown>;

export interface MockIpcOptions {
  /** 今のウィンドウのラベル（既定 `main`、開始ウィンドウ）。画面はこれで出すものを振り分ける。 */
  label?: string;
}

/**
 * 画面の読み込みの前に、Tauri の IPC（window.__TAURI_INTERNALS__）を模したものを入れる。
 * `@tauri-apps/api` の `invoke` は、ここで渡した handlers の応答を受け取る。
 * 呼ばれたコマンドは window.__IPC_CALLS__ に残るので、テストから確かめられる。
 * イベントの受け取り（`listen`）は模してあり、本体からのイベントは {@link emitEvent} で送る。
 */
export async function mockIpc(
  page: Page,
  handlers: IpcHandlers = {},
  { label = "main" }: MockIpcOptions = {},
): Promise<void> {
  const source = Object.fromEntries(
    Object.entries(handlers).map(([cmd, fn]) => [cmd, fn.toString()]),
  );
  await page.addInitScript(
    ({ handlerSources, label }: { handlerSources: Record<string, string>; label: string }) => {
      const calls: { cmd: string; args: unknown; options?: unknown }[] = [];
      const handlers = Object.fromEntries(
        Object.entries(handlerSources).map(([cmd, src]) => [
          cmd,
          // テストのコードから渡した関数を、ページの中で作り直す。
          new Function(`return (${src})`)() as (args: unknown, options?: unknown) => unknown,
        ]),
      );
      const callbacks = new Map<number, (payload: unknown) => void>();
      // イベントの名前から、受け取る関数の ID（`listen` が渡す handler）。
      const listeners = new Map<string, Set<number>>();
      let nextCallbackId = 1;
      let nextEventId = 1;
      Object.assign(window, {
        __IPC_CALLS__: calls,
        __EMIT_EVENT__: (event: string, payload: unknown) => {
          for (const id of listeners.get(event) ?? []) {
            callbacks.get(id)?.({ event, id: nextEventId++, payload });
          }
        },
        __TAURI_INTERNALS__: {
          metadata: { currentWindow: { label }, currentWebview: { label } },
          transformCallback: (callback: (payload: unknown) => void) => {
            const id = nextCallbackId++;
            callbacks.set(id, callback);
            return id;
          },
          unregisterCallback: (id: number) => callbacks.delete(id),
          invoke: async (cmd: string, args: unknown, options?: unknown) => {
            calls.push({ cmd, args, options });
            if (cmd === "plugin:event|listen") {
              const { event, handler } = args as { event: string; handler: number };
              const ids = listeners.get(event) ?? new Set<number>();
              ids.add(handler);
              listeners.set(event, ids);
              return handler;
            }
            if (cmd === "plugin:event|unlisten") {
              const { event, eventId } = args as { event: string; eventId: number };
              listeners.get(event)?.delete(eventId);
              return null;
            }
            const handler = handlers[cmd];
            if (!handler) {
              throw new Error(`模していないコマンド: ${cmd}`);
            }
            return handler(args, options);
          },
        },
        __TAURI_EVENT_PLUGIN_INTERNALS__: {
          unregisterListener: (event: string, eventId: number) =>
            listeners.get(event)?.delete(eventId),
        },
      });
    },
    { handlerSources: source, label },
  );
}

/** 本体からイベントを送ったことにする（`listen` で受け取っている画面に届く）。 */
export async function emitEvent(page: Page, event: string, payload: unknown): Promise<void> {
  await page.evaluate(
    ([event, payload]) =>
      (window as unknown as { __EMIT_EVENT__: (e: string, p: unknown) => void }).__EMIT_EVENT__(
        event as string,
        payload,
      ),
    [event, payload] as const,
  );
}
