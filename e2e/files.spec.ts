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

// ---- 保存・閉じる（docs/spec/files.md の「保存」「閉じる」）の文書のウィンドウの側 ----
// 文書のウィンドウ（入口は本番と同じ `/`、ラベル `window-1`）を開き、本体の正本と同期の窓口は
// e2e/support/fake-canonical.ts で模す。保存の状態は本体が送るイベント `document-save-status`、閉じる・終了の前に
// 送り切らせるのはイベント `document-flush` で、画面はそれに `document_flushed` で答える（Cmd+S・閉じる・終了の前）。
// ファイルへの書き込み・題名の ● ・確かめのダイアログ・閉じるかどうかは本体の側（crates/with-editor-core/tests/acceptance/files.rs）で確かめる。
// つなぎ直しの 1 秒は実時間で待たず、時計を差し替えて止めておく。

const INITIAL = "既存の行\n";
const NO_PERMISSION = "保存できません: 書き込みの権限がありません";

async function openDocumentWindow(page: Page, canonical: FakeCanonical): Promise<void> {
  await page.clock.install();
  await canonical.attach(page, "window-1");
  await page.goto("/");
  await expect(page.locator(".cm-content")).toContainText("既存の行");
  await page.clock.pauseAt(Date.now() + 60_000);
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
}

test("FILE-067: Cmd+S で本体が書き込みの権限がなくて書けなかったと知らせると、帯が「保存できません: 書き込みの権限がありません」になり、編集した内容はウィンドウに残る", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);
  await page.keyboard.insertText("追記");
  await expect.poll(() => canonical.content()).toBe(`${INITIAL}追記`);

  await emitEvent(page, "document-save-status", { dirty: true, error: NO_PERMISSION });

  await expect(page.getByText(NO_PERMISSION, { exact: true })).toBeVisible();
  await expect(page.locator(".cm-content")).toContainText("追記");

  // 同じ状態がもう一度届いても（もう一度 Cmd+S で書けなかった・閉じるダイアログの「キャンセル」）、帯は 1 つのまま。
  await emitEvent(page, "document-save-status", { dirty: true, error: NO_PERMISSION });
  await expect(page.getByText(NO_PERMISSION, { exact: true })).toHaveCount(1);
  await expect(page.locator(".cm-content")).toContainText("追記");
});

test("FILE-067: 本体が書けなかったと知らせると「保存できません」の帯が出て、権限を戻して Cmd+S で書けたと知らせると帯が消え、編集した内容はウィンドウに残る", async ({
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

test("FILE-064: 打った直後に Cmd+W で閉じるとき、本体に送り切ったと知らせる前に、打った内容が正本に入っている", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);

  await page.keyboard.insertText("追記");
  await emitEvent(page, "document-flush", null);

  await expect.poll(() => canonical.flushed).toHaveLength(1);
  expect(canonical.flushed[0]).toBe(`${INITIAL}追記`);
});

test("FILE-064: 送信が失敗してまだ正本に届いていない変更も、閉じるときに送り切ってから知らせる", async ({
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

// ---- 外部の変更・ファイルがなくなったとき（docs/spec/files.md の「外部の変更」「ファイルがなくなったとき」）の文書のウィンドウの側 ----
// 本体が外部の変更を取り込んだことは、正本の変更（FakeCanonical.externalReplace）とイベント `document-imported`、
// 帯は `document-save-status` の `missing`（ファイルが見つかりません）・`invalidEncoding`（文書の文字コードとして正しくない内容。値は文字コードの名前）・
// `externalChange`（未保存の間の外部の変更）・`error` で知らせる。
// 帯の「元の場所に保存」「別の場所に保存」「ディスクの内容にする」「自分の内容を残す」は、本体のコマンド
// `document_save_in_place`・`document_save_as`・`document_use_disk`・`document_keep_mine` を呼ぶことに読み替える
// （OS の保存先の画面・ダイアログ・ファイルの読み書きは本体の側 crates/with-editor-core/tests/acceptance/external.rs と
// docs/manual-tests/files.md で確かめる）。知らせが消える 3 秒は実時間で待たず、止めた時計を進める。

const IMPORTED = "アプリの外での変更を取り込みました";
const MISSING = "ファイルが見つかりません";
const NOT_UTF8 = "アプリの外で UTF-8 として正しくない内容に変わったため、取り込みませんでした";
const THREE_LINES = "既存の行\n二\n三\n";
const SAVE_IN_PLACE = "document_save_in_place";
const SAVE_AS = "document_save_as";
const USE_DISK = "document_use_disk";
const KEEP_MINE = "document_keep_mine";
const EXTERNAL_CHANGE = "アプリの外でファイルが変更されました。保存していない変更があります。";

/** 3 行の文書のウィンドウを開く。帯のボタンが呼ぶ保存のコマンドも模す。 */
async function openThreeLineWindow(page: Page, canonical: FakeCanonical): Promise<void> {
  await page.clock.install();
  await canonical.attach(page, "window-1", {
    document_save_in_place: () => null,
    document_save_as: () => null,
    document_use_disk: () => null,
    document_keep_mine: () => null,
  });
  await page.goto("/");
  await expect(page.locator(".cm-content")).toContainText("既存の行");
  await page.clock.pauseAt(Date.now() + 60_000);
}

/** 本体が知らせる保存の状態。 */
function saveStatus(status: {
  dirty?: boolean;
  error?: string | null;
  missing?: boolean;
  invalidEncoding?: string | null;
  externalChange?: boolean;
}): Record<string, unknown> {
  return {
    dirty: false,
    error: null,
    missing: false,
    invalidEncoding: null,
    externalChange: false,
    ...status,
  };
}

/** 画面が本体に頼んだ帯のボタンのコマンドの名前（呼んだ順）。 */
async function saveCalls(page: Page): Promise<string[]> {
  return page.evaluate(
    (names) =>
      (window as unknown as { __IPC_CALLS__: { cmd: string }[] }).__IPC_CALLS__
        .map((c) => c.cmd)
        .filter((cmd) => names.includes(cmd)),
    [SAVE_IN_PLACE, SAVE_AS, USE_DISK, KEEP_MINE],
  );
}

/** 外部の変更で 2 行目（`二`、正本の `line2` の位置から）を `変更済み` にしたことにする。 */
async function importLine2(
  page: Page,
  canonical: FakeCanonical,
  line2: number = "既存の行\n".length,
): Promise<void> {
  canonical.externalReplace(line2, "二".length, "変更済み");
  await emitEvent(page, "document-imported", null);
}

test("FILE-007: 別のプログラムが 2 行目を `変更済み` に書き換えて本体が取り込むと、ウィンドウの 2 行目が `変更済み` になり、知らせが出る", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);

  await importLine2(page, canonical);

  await expect(page.locator(".cm-line").nth(1)).toHaveText("変更済み");
  await expect(page.getByText(IMPORTED, { exact: true })).toBeVisible();
});

test("FILE-042: 外部の変更を取り込んだとき、右下に知らせが出て 3 秒で消え、帯の欄には何も出ない", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);
  const editorBefore = await page.locator(".cm-editor").boundingBox();

  await importLine2(page, canonical);

  const toast = page.getByText(IMPORTED, { exact: true });
  await expect(toast).toBeVisible();
  const viewport = page.viewportSize()!;
  const box = (await toast.boundingBox())!;
  // 右下: 知らせはウィンドウの右半分・下半分にある。
  expect(box.x).toBeGreaterThan(viewport.width / 2);
  expect(box.x + box.width).toBeLessThanOrEqual(viewport.width);
  expect(box.y).toBeGreaterThan(viewport.height / 2);
  expect(box.y + box.height).toBeLessThanOrEqual(viewport.height);
  // 帯の欄には何も出ず、エディタの広さは変わらない。
  await expect(page.getByText(MISSING, { exact: true })).toHaveCount(0);
  await expect(page.getByText(NOT_UTF8, { exact: true })).toHaveCount(0);
  expect(await page.locator(".cm-editor").boundingBox()).toEqual(editorBefore);

  await page.clock.runFor(2_900);
  await expect(toast).toBeVisible();
  await page.clock.runFor(200);
  // 消える（画面に見えなくなる）。
  await expect(toast).toBeHidden();
});

test("FILE-043: 本体が UTF-8 として正しくない内容に変わったと知らせると、帯が出て、文書は変わらず、取り込みの知らせは出ない", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);

  await emitEvent(page, "document-save-status", saveStatus({ invalidEncoding: "UTF-8" }));

  await expect(page.getByText(NOT_UTF8, { exact: true })).toBeVisible();
  await expect(page.getByText(IMPORTED, { exact: true })).toBeHidden();
  await expect(page.locator(".cm-content")).toHaveText(/既存の行\s*二\s*三/);
  expect(canonical.content()).toBe(THREE_LINES);
});

test("FILE-071: UTF-8 として正しくない内容の帯が出たあとに人間が 1 文字打っても帯は残り、Cmd+S で本体が書けたと知らせると、帯が消える", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);
  await emitEvent(page, "document-save-status", saveStatus({ invalidEncoding: "UTF-8" }));
  await expect(page.getByText(NOT_UTF8, { exact: true })).toBeVisible();

  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("字");
  await expect.poll(() => canonical.content()).toBe(`${THREE_LINES}字`);
  await emitEvent(
    page,
    "document-save-status",
    saveStatus({ dirty: true, invalidEncoding: "UTF-8" }),
  );
  await expect(page.getByText(NOT_UTF8, { exact: true })).toBeVisible();
  // Cmd+S で書けた。
  await emitEvent(page, "document-save-status", saveStatus({}));

  await expect(page.getByText(NOT_UTF8, { exact: true })).toHaveCount(0);
  await expect(page.locator(".cm-content")).toContainText("字");
});

const NOT_SHIFT_JIS =
  "アプリの外で Shift_JIS として正しくない内容に変わったため、取り込みませんでした";
const NOT_TEXT = "アプリの外でテキストでない内容に変わったため、取り込みませんでした";
const UNREPRESENTABLE = "保存できません: Shift_JIS で表せない文字があります（1 行 4 列の「😀」）";

test("FILE-139: Shift_JIS の文書で本体が Shift_JIS として正しくない内容に変わったと知らせると、その名前の帯が出て、文書は変わらず、取り込みの知らせは出ない", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);

  await emitEvent(page, "document-save-status", saveStatus({ invalidEncoding: "Shift_JIS" }));

  await expect(page.getByText(NOT_SHIFT_JIS, { exact: true })).toBeVisible();
  await expect(page.getByText(NOT_UTF8, { exact: true })).toHaveCount(0);
  await expect(page.getByText(IMPORTED, { exact: true })).toBeHidden();
  await expect(page.locator(".cm-content")).toHaveText(/既存の行\s*二\s*三/);
  expect(canonical.content()).toBe(THREE_LINES);
});

test("FILE-129: テキストでない内容の帯が出ているときに本体が UTF-8 として正しくない内容に変わったと知らせると、テキストでない内容の帯が消え、UTF-8 として正しくない内容の帯だけが出る", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);
  await emitEvent(page, "document-save-status", { ...saveStatus({}), notText: true });
  await expect(page.getByText(NOT_TEXT, { exact: true })).toBeVisible();

  await emitEvent(page, "document-save-status", {
    ...saveStatus({ invalidEncoding: "UTF-8" }),
    notText: false,
  });

  await expect(page.getByText(NOT_UTF8, { exact: true })).toHaveCount(1);
  await expect(page.getByText(NOT_UTF8, { exact: true })).toBeVisible();
  await expect(page.getByText(NOT_TEXT, { exact: true })).toHaveCount(0);
  expect(canonical.content()).toBe(THREE_LINES);
});

test("FILE-136: 本体が Shift_JIS で表せない文字のため書けなかったと知らせると、その行・列と文字の帯が出て、表せない文字を消して書けたと知らせると帯が消える", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);

  await emitEvent(
    page,
    "document-save-status",
    saveStatus({ dirty: true, error: UNREPRESENTABLE }),
  );

  await expect(page.getByText(UNREPRESENTABLE, { exact: true })).toBeVisible();
  await expect(page.locator(".cm-content")).toHaveText(/既存の行\s*二\s*三/);

  // 😀 を消して Cmd+S で書けた。
  await emitEvent(page, "document-save-status", saveStatus({}));
  await expect(page.getByText(UNREPRESENTABLE, { exact: true })).toHaveCount(0);
});

test("FILE-010: ファイルが見つからないと知らせると、帯に「元の場所に保存」「別の場所に保存」が出て、「元の場所に保存」を押すと本体に頼み、書けたら帯が消える", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);

  await emitEvent(page, "document-save-status", saveStatus({ missing: true }));

  await expect(page.getByText(MISSING, { exact: true })).toBeVisible();
  const saveAs = page.getByRole("button", { name: "別の場所に保存", exact: true });
  await expect(saveAs).toBeVisible();
  // 編集は続けられる。
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("追記");
  await expect.poll(() => canonical.content()).toBe(`${THREE_LINES}追記`);
  await emitEvent(page, "document-save-status", saveStatus({ dirty: true, missing: true }));
  expect(await saveCalls(page)).toEqual([]);

  await page.getByRole("button", { name: "元の場所に保存", exact: true }).click();

  await expect.poll(() => saveCalls(page)).toEqual([SAVE_IN_PLACE]);
  await emitEvent(page, "document-save-status", saveStatus({}));
  await expect(page.getByText(MISSING, { exact: true })).toHaveCount(0);
  await expect(page.locator(".cm-content")).toContainText("追記");
});

test("FILE-047: 「元の場所に保存」で書けなかったと知らせると、`保存できません: {理由}` の帯が出て、`ファイルが見つかりません` の帯も残る", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);
  await emitEvent(page, "document-save-status", saveStatus({ missing: true }));
  await page.getByRole("button", { name: "元の場所に保存", exact: true }).click();
  await expect.poll(() => saveCalls(page)).toEqual([SAVE_IN_PLACE]);

  const error = "保存できません: No such file or directory (os error 2)";
  await emitEvent(page, "document-save-status", saveStatus({ missing: true, error }));

  await expect(page.getByText(error, { exact: true })).toBeVisible();
  await expect(page.getByText(MISSING, { exact: true })).toBeVisible();
});

test("FILE-072: 「別の場所に保存」を押すと本体に頼み、別の場所に書けたと知らせると帯が消える", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);
  await emitEvent(page, "document-save-status", saveStatus({ missing: true }));

  await page.getByRole("button", { name: "別の場所に保存", exact: true }).click();

  await expect.poll(() => saveCalls(page)).toEqual([SAVE_AS]);
  await emitEvent(page, "document-save-status", saveStatus({}));
  await expect(page.getByText(MISSING, { exact: true })).toHaveCount(0);
});

test("FILE-049: 「別の場所に保存」の画面を取り消した（本体から何も知らせが来ない）とき、`ファイルが見つかりません` の帯が残る", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);
  await emitEvent(page, "document-save-status", saveStatus({ missing: true }));

  await page.getByRole("button", { name: "別の場所に保存", exact: true }).click();
  await expect.poll(() => saveCalls(page)).toEqual([SAVE_AS]);
  // 取り消したので、本体は状態を変えない（同じ状態を送り直しても帯は 1 つのまま）。
  await emitEvent(page, "document-save-status", saveStatus({ missing: true }));

  await expect(page.getByText(MISSING, { exact: true })).toHaveCount(1);
  await expect(page.getByRole("button", { name: "別の場所に保存", exact: true })).toBeVisible();
});

test("FILE-073: ファイルが戻ってきて本体が取り込むと、その内容が文書に入り、帯が消える", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);
  await emitEvent(page, "document-save-status", saveStatus({ missing: true }));
  await expect(page.getByText(MISSING, { exact: true })).toBeVisible();

  await importLine2(page, canonical);
  await emitEvent(page, "document-save-status", saveStatus({}));

  await expect(page.locator(".cm-line").nth(1)).toHaveText("変更済み");
  await expect(page.getByText(MISSING, { exact: true })).toHaveCount(0);
});

test("EDIT-005: 外部の変更で 2 行目が変わったあとに Cmd+Z を押しても、2 行目の変更は戻らず、その前の人間の編集がなければ何も変わらない", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);
  await page.locator(".cm-content").click();
  await importLine2(page, canonical);
  await expect(page.locator(".cm-line").nth(1)).toHaveText("変更済み");

  await page.keyboard.press("ControlOrMeta+z");

  await expect(page.locator(".cm-line").nth(1)).toHaveText("変更済み");
  await expect(page.locator(".cm-line").nth(0)).toHaveText("既存の行");
  await expect(page.locator(".cm-line").nth(2)).toHaveText("三");
  expect(canonical.content()).toBe("既存の行\n変更済み\n三\n");
});

test("EDIT-005: 人間が 1 行目に打って保存したあとに外部の変更で 2 行目が変わり、Cmd+Z を押すと、人間の編集だけが戻る", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+Home");
  await page.keyboard.press("End");
  await page.keyboard.insertText("X");
  await expect.poll(() => canonical.content()).toBe("既存の行X\n二\n三\n");
  await importLine2(page, canonical, "既存の行X\n".length);
  await expect(page.locator(".cm-line").nth(1)).toHaveText("変更済み");

  await page.keyboard.press("ControlOrMeta+z");

  await expect(page.locator(".cm-line").nth(0)).toHaveText("既存の行");
  await expect(page.locator(".cm-line").nth(1)).toHaveText("変更済み");
  await expect.poll(() => canonical.content()).toBe("既存の行\n変更済み\n三\n");
});

// ---- 未保存の変更があるときの外部の変更（FILE-093・FILE-095・FILE-097・FILE-098・FILE-100） ----
// 本体が重ならない変更を取り込んだことは正本の変更とイベント `document-imported` で、重なるので取り込まずに帯を出すことは
// `document-save-status` の `externalChange` で、帯のボタンは本体のコマンドを呼ぶことで、押したあとの文書の変化は本体からの
// 正本の変更（FakeCanonical.externalReplace）で模す。重なるかの判断・文書を入れる・入れないの判断とファイル・上書きの
// 確かめのシートは crates/with-editor-core/tests/acceptance/external.rs と docs/manual-tests/files.md。

/** 3 行目の始まり（正本の位置）。 */
const LINE_3 = "既存の行\n二\n".length;

/** 人間が 3 行目の末尾に `人間` と打つ。 */
async function typeAtEndOfLine3(page: Page, canonical: FakeCanonical): Promise<void> {
  await openThreeLineWindow(page, canonical);
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.insertText("人間");
  await expect.poll(() => canonical.content()).toBe("既存の行\n二\n三人間\n");
  await emitEvent(page, "document-save-status", saveStatus({ dirty: true }));
}

/** 人間が 3 行目に `人間` と打ったあと、本体が外部の変更の帯を出したと知らせる（FILE-095）。 */
async function showExternalChange(page: Page, canonical: FakeCanonical): Promise<void> {
  await typeAtEndOfLine3(page, canonical);
  await emitEvent(page, "document-save-status", saveStatus({ dirty: true, externalChange: true }));
}

const externalBanner = (page: Page) => page.locator('[data-banner="external-change"]');

test("FILE-093: 未保存の間に重ならない外部の変更を本体が取り込むと、人間の変更と両方が残り、知らせが出て、帯は出ない", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+Home");
  await page.keyboard.press("End");
  await page.keyboard.insertText("人間");
  await expect.poll(() => canonical.content()).toBe("既存の行人間\n二\n三\n");
  await emitEvent(page, "document-save-status", saveStatus({ dirty: true }));

  canonical.externalReplace("既存の行人間\n二\n".length, "三".length, "外の変更");
  await emitEvent(page, "document-imported", null);
  await emitEvent(page, "document-save-status", saveStatus({ dirty: true }));

  await expect(page.locator(".cm-line").nth(0)).toHaveText("既存の行人間");
  await expect(page.locator(".cm-line").nth(2)).toHaveText("外の変更");
  await expect(page.getByText(IMPORTED, { exact: true })).toBeVisible();
  await expect(page.getByText(EXTERNAL_CHANGE, { exact: true })).toHaveCount(0);
});

test("FILE-095: 未保存の変更と重なる外部の変更があったと知らせると、帯とボタン「ディスクの内容にする」「自分の内容を残す」が出て、文書は変わらず、取り込みの知らせは出ない", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await showExternalChange(page, canonical);

  await expect(page.getByText(EXTERNAL_CHANGE, { exact: true })).toBeVisible();
  await expect(externalBanner(page).getByRole("button")).toHaveText([
    "ディスクの内容にする",
    "自分の内容を残す",
  ]);
  await expect(page.getByText(IMPORTED, { exact: true })).toBeHidden();
  await expect(page.locator(".cm-line").nth(2)).toHaveText("三人間");
});

test("FILE-097: 帯の「ディスクの内容にする」を押すと本体に頼み、本体がディスクの内容にして帯を消すと、文書がその内容になり帯が消える", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await showExternalChange(page, canonical);

  await page.getByRole("button", { name: "ディスクの内容にする", exact: true }).click();

  await expect.poll(() => saveCalls(page)).toEqual([USE_DISK]);
  canonical.externalReplace(LINE_3, "三人間".length, "外の変更");
  await emitEvent(page, "document-save-status", saveStatus({}));
  await expect(page.locator(".cm-line").nth(2)).toHaveText("外の変更");
  await expect(page.getByText(EXTERNAL_CHANGE, { exact: true })).toHaveCount(0);
  await expect(page.getByText(IMPORTED, { exact: true })).toBeHidden();
});

test("FILE-098: 帯の「自分の内容を残す」を押すと本体に頼み、帯が消えても文書は変わらない", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await showExternalChange(page, canonical);

  await page.getByRole("button", { name: "自分の内容を残す", exact: true }).click();

  await expect.poll(() => saveCalls(page)).toEqual([KEEP_MINE]);
  await emitEvent(page, "document-save-status", saveStatus({ dirty: true }));
  await expect(page.getByText(EXTERNAL_CHANGE, { exact: true })).toHaveCount(0);
  await expect(page.locator(".cm-line").nth(2)).toHaveText("三人間");
  expect(canonical.content()).toBe("既存の行\n二\n三人間\n");
});

test("FILE-100: 帯が出ている間にファイルが元に戻ったと知らせると、帯が消え、文書は変わらない", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await showExternalChange(page, canonical);
  await expect(page.getByText(EXTERNAL_CHANGE, { exact: true })).toBeVisible();

  await emitEvent(page, "document-save-status", saveStatus({ dirty: true }));

  await expect(page.getByText(EXTERNAL_CHANGE, { exact: true })).toHaveCount(0);
  await expect(page.locator(".cm-line").nth(2)).toHaveText("三人間");
});
