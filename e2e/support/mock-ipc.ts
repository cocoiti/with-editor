import type { Page } from "@playwright/test";

/** 本体のコマンドの名前から、模した応答を返す関数への対応。 */
export type IpcHandlers = Record<string, (args: unknown) => unknown>;

/**
 * 画面の読み込みの前に、Tauri の IPC（window.__TAURI_INTERNALS__）を模したものを入れる。
 * `@tauri-apps/api` の `invoke` は、ここで渡した handlers の応答を受け取る。
 * 呼ばれたコマンドは window.__IPC_CALLS__ に残るので、テストから確かめられる。
 */
export async function mockIpc(page: Page, handlers: IpcHandlers = {}): Promise<void> {
  const source = Object.fromEntries(
    Object.entries(handlers).map(([cmd, fn]) => [cmd, fn.toString()]),
  );
  await page.addInitScript((handlerSources: Record<string, string>) => {
    const calls: { cmd: string; args: unknown }[] = [];
    const handlers = Object.fromEntries(
      Object.entries(handlerSources).map(([cmd, src]) => [
        cmd,
        // テストのコードから渡した関数を、ページの中で作り直す。
        new Function(`return (${src})`)() as (args: unknown) => unknown,
      ]),
    );
    let nextCallbackId = 1;
    Object.assign(window, {
      __IPC_CALLS__: calls,
      __TAURI_INTERNALS__: {
        metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
        transformCallback: () => nextCallbackId++,
        invoke: async (cmd: string, args: unknown) => {
          calls.push({ cmd, args });
          const handler = handlers[cmd];
          if (!handler) {
            throw new Error(`模していないコマンド: ${cmd}`);
          }
          return handler(args);
        },
      },
    });
  }, source);
}
