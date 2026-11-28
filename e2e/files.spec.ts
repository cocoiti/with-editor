import { expect, type Page, test } from "@playwright/test";
import { mockIpc } from "./support/mock-ipc";

// ファイルを開く・新しく作る（docs/spec/files.md）の画面の受け入れテスト。
// 画面を Vite で起動し、本体との IPC は e2e/support/mock-ipc.ts で模す。OS のファイルを選ぶ画面・保存先を決める画面は
// 本体が出すので、「画面が出る」は、画面が本体にその画面を出すよう頼んだ（コマンドを呼んだ）ことに読み替える。
// 本体の側（選んだ・決めたパスをどう開く・作るか）は crates/with-editor-core/tests/acceptance/files.rs で、
// OS の画面そのもの・メニュー・ウィンドウの数と位置は docs/manual-tests/files.md で確かめる。

const TOKEN = "0123456789abcdef".repeat(4);
const OPEN_FILE_DIALOG = "open_file_dialog";
const NEW_FILE_DIALOG = "new_file_dialog";

test.use({ viewport: { width: 640, height: 520 } });

/** 開始ウィンドウを開く。 */
async function openStartWindow(page: Page): Promise<void> {
  await mockIpc(
    page,
    {
      connection_info: () => ({
        port: 39217,
        token: "0123456789abcdef".repeat(4),
        url: "http://127.0.0.1:39217/mcp",
        command:
          'claude mcp add --transport http with-editor http://127.0.0.1:39217/mcp --header "Authorization: Bearer ' +
          "0123456789abcdef".repeat(4) +
          '"',
        status: { state: "listening", port: 39217 },
        statusMessage: "待ち受け中（127.0.0.1:39217）",
        saveError: null,
      }),
      open_file_dialog: () => null,
      new_file_dialog: () => null,
    },
    { label: "main" },
  );
  await page.goto("/");
  await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
  // 開始ウィンドウが出ている（接続情報のトークンが出ている）。
  await expect(page.locator("#app").getByText(TOKEN).first()).toBeVisible();
}

/** 画面が本体に頼んだ、選ぶ画面・保存先の画面を出すコマンドの名前（呼んだ順）。 */
async function dialogCalls(page: Page): Promise<string[]> {
  return page.evaluate(
    ([open, create]) =>
      (window as unknown as { __IPC_CALLS__: { cmd: string }[] }).__IPC_CALLS__
        .map((c) => c.cmd)
        .filter((cmd) => cmd === open || cmd === create),
    [OPEN_FILE_DIALOG, NEW_FILE_DIALOG] as const,
  );
}

test("FILE-016: 開始ウィンドウの「ファイルを開く」を押すとファイルを選ぶ画面が出る", async ({
  page,
}) => {
  await openStartWindow(page);
  expect(await dialogCalls(page)).toEqual([]);

  await page.getByRole("button", { name: "ファイルを開く", exact: true }).click();

  await expect.poll(() => dialogCalls(page)).toEqual([OPEN_FILE_DIALOG]);
});

test("FILE-016: 開始ウィンドウの「新規作成」を押すと保存先を決める画面が出る", async ({ page }) => {
  await openStartWindow(page);
  expect(await dialogCalls(page)).toEqual([]);

  await page.getByRole("button", { name: "新規作成", exact: true }).click();

  await expect.poll(() => dialogCalls(page)).toEqual([NEW_FILE_DIALOG]);
});
