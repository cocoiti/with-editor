import { expect, test } from "@playwright/test";
import { mockIpc } from "./support/mock-ipc";

// 受け入れテストの最小の例。SPEC の受け入れ条件はまだ当てていない（骨組みの確かめ）。
// 受け入れ条件を確かめるテストは、名前の先頭に ID（例 `APP-001`）を付ける。
test("画面が読み込まれ、準備ができた印が付く", async ({ page }) => {
  await mockIpc(page, {
    connection_info: () => ({
      port: 39217,
      token: "0".repeat(64),
      url: "http://127.0.0.1:39217/mcp",
      command: "claude mcp add",
      status: { state: "listening", port: 39217 },
      statusMessage: "待ち受け中（127.0.0.1:39217）",
      saveError: null,
    }),
  });
  await page.goto("/");

  await expect(page).toHaveTitle("with-editor");
  await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
});
