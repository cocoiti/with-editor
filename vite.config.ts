import { defineConfig } from "vitest/config";

// Tauri の開発サーバーは固定のポート（src-tauri/tauri.conf.json の devUrl）で待ち受ける。
// Playwright の受け入れテストは E2E_PORT（既定 3100）で別に起動する（playwright.config.ts）。
export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**"],
    },
  },
  build: {
    target: "safari16",
    outDir: "dist",
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.ts"],
  },
});
