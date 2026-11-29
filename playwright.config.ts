import { defineConfig, devices } from "@playwright/test";

// 画面の受け入れテスト。画面を Vite で起動し、本体との IPC は e2e/support/mock-ipc.ts で模す。
// ほかの作業ツリーとぶつからないよう、ポートは E2E_PORT で変えられる（既定 3100）。
const port = Number(process.env.E2E_PORT ?? 3100);

export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? "list" : "line",
  use: {
    baseURL: `http://127.0.0.1:${port}`,
  },
  projects: [
    // CI の runner の VM に依存ライブラリが入っているのは Chromium だけなので、Chromium で確かめる。
    // アプリの WebView（WKWebView）に固有の振る舞いは docs/manual-tests/ の手順で手で確かめる。
    // 重いテスト（題名に @heavy）は、ほかのテストを走らせ終えてから 1 本だけで走らせる。並行で走らせると、
    // CI の VM の CPU を取り合ってほかのテストのスクロールやフォーカスが遅れ、落ちることがあった（#36）。
    { name: "chromium", use: { ...devices["Desktop Chrome"] }, grepInvert: /@heavy/ },
    {
      name: "chromium-heavy",
      use: { ...devices["Desktop Chrome"] },
      grep: /@heavy/,
      dependencies: ["chromium"],
      fullyParallel: false,
    },
  ],
  webServer: {
    command: `npx vite --host 127.0.0.1 --port ${port} --strictPort`,
    url: `http://127.0.0.1:${port}`,
    reuseExistingServer: false,
  },
});
