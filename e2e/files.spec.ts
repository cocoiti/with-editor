import { expect, type Page, test } from "@playwright/test";
import { FakeCanonical } from "./support/fake-canonical";
import { emitEvent, mockIpc } from "./support/mock-ipc";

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

// ---- 自動保存・閉じる（docs/spec/files.md の「自動保存」「閉じる」）の文書のウィンドウの側 ----
// 文書のウィンドウ（入口は本番と同じ `/`、ラベル `doc-1`）を開き、本体の正本と同期の窓口は
// e2e/support/fake-canonical.ts で模す。保存の状態は本体が送るイベント `document-save-status`、閉じる・終了の前に
// 送り切らせるのはイベント `document-flush` で、画面はそれに `document_flushed` で答える。
// ファイルへの書き込み・題名の ● ・閉じるかどうかは本体の側（crates/with-editor-core/tests/acceptance/files.rs）で確かめる。
// つなぎ直しの 1 秒は実時間で待たず、時計を差し替えて止めておく。

const INITIAL = "既存の行\n";
const NO_PERMISSION = "保存できません: 書き込みの権限がありません";

async function openDocumentWindow(page: Page, canonical: FakeCanonical): Promise<void> {
  await page.clock.install();
  await canonical.attach(page, "doc-1");
  await page.goto("/");
  await expect(page.locator(".cm-content")).toContainText("既存の行");
  await page.clock.pauseAt(Date.now() + 60_000);
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
}

test("FILE-035: 本体が書き込みの権限がなくて書けなかったと知らせると、帯が「保存できません: 書き込みの権限がありません」になり、編集した内容はウィンドウに残る", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);
  await page.keyboard.insertText("追記");
  await expect.poll(() => canonical.content()).toBe(`${INITIAL}追記`);

  await emitEvent(page, "document-save-status", { dirty: true, error: NO_PERMISSION });

  await expect(page.getByText(NO_PERMISSION, { exact: true })).toBeVisible();
  await expect(page.locator(".cm-content")).toContainText("追記");

  // 同じ状態がもう一度届いても（次の書けなかった自動保存・閉じるダイアログの「キャンセル」）、帯は 1 つのまま。
  await emitEvent(page, "document-save-status", { dirty: true, error: NO_PERMISSION });
  await expect(page.getByText(NO_PERMISSION, { exact: true })).toHaveCount(1);
  await expect(page.locator(".cm-content")).toContainText("追記");
});

test("FILE-011: 本体が書けなかったと知らせると「保存できません」の帯が出て、そのあと書けたと知らせると帯が消え、編集した内容はウィンドウに残る", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);
  await page.keyboard.insertText("追記");
  await expect.poll(() => canonical.content()).toBe(`${INITIAL}追記`);

  await emitEvent(page, "document-save-status", { dirty: true, error: NO_PERMISSION });
  await expect(page.getByText(NO_PERMISSION, { exact: true })).toBeVisible();
  await expect(page.locator(".cm-content")).toContainText("追記");

  // 権限を戻して Cmd+S で書けた。
  await emitEvent(page, "document-save-status", { dirty: false, error: null });
  await expect(page.getByText(NO_PERMISSION, { exact: true })).toHaveCount(0);
  await expect(page.locator(".cm-content")).toContainText("追記");
});

test("FILE-038: 打った直後に閉じるとき、本体に送り切ったと知らせる前に、打った内容が正本に入っている", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);

  await page.keyboard.insertText("追記");
  await emitEvent(page, "document-flush", null);

  await expect.poll(() => canonical.flushed).toHaveLength(1);
  expect(canonical.flushed[0]).toBe(`${INITIAL}追記`);
});

test("FILE-038: 送信が失敗してまだ正本に届いていない変更も、閉じるときに送り切ってから知らせる", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);
  canonical.failNext(1);

  await page.keyboard.insertText("追記");
  await expect.poll(() => canonical.failures).toBe(1);
  // 時計は止めてあるので、つなぎ直しの 1 秒はまだ来ていない。
  expect(canonical.content()).toBe(INITIAL);

  await emitEvent(page, "document-flush", null);

  await expect.poll(() => canonical.flushed).toHaveLength(1);
  expect(canonical.flushed[0]).toBe(`${INITIAL}追記`);
});
