import { expect, type Locator, type Page, test } from "@playwright/test";
import { FakeCanonical } from "./support/fake-canonical";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent, mockIpc } from "./support/mock-ipc";

// ファイルを開く・新しく作る（docs/spec/files.md）の画面の受け入れテスト。
// 画面を Vite で起動し、本体との IPC は e2e/support/mock-ipc.ts で模す。OS のファイルを選ぶ画面・保存先を決める画面は
// 本体が出すので、「画面が出る」は、画面が本体にその画面を出すよう頼んだ（コマンドを呼んだ）ことに読み替える。
// 本体の側（選んだパスをどう開くか・名称未設定の文書と最初の保存）は crates/with-editor-core/tests/acceptance/files.rs・
// untitled.rs で、
// OS の画面そのもの・メニュー・ウィンドウの数と位置は docs/manual-tests/files.md で確かめる。

const TOKEN = "0123456789abcdef".repeat(4);
const OPEN_FILE_DIALOG = "open_file_dialog";
const NEW_DOCUMENT = "new_document";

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
      new_document: () => null,
    },
    { label: "main" },
  );
  await page.goto("/");
  await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
  // 開始ウィンドウが出ている（接続情報のトークンが出ている）。
  await expect(page.locator("#app").getByText(TOKEN).first()).toBeVisible();
}

/** 画面が本体に頼んだ、選ぶ画面を出す・名称未設定の文書を開くコマンドの名前（呼んだ順）。 */
async function dialogCalls(page: Page): Promise<string[]> {
  return page.evaluate(
    ([open, create]) =>
      (window as unknown as { __IPC_CALLS__: { cmd: string }[] }).__IPC_CALLS__
        .map((c) => c.cmd)
        .filter((cmd) => cmd === open || cmd === create),
    [OPEN_FILE_DIALOG, NEW_DOCUMENT] as const,
  );
}

test("FILE-235: 開始ウィンドウの「ファイルを開く」を押すとファイルを選ぶ画面が出る", async ({
  page,
}) => {
  await openStartWindow(page);
  expect(await dialogCalls(page)).toEqual([]);

  await page.getByRole("button", { name: "ファイルを開く", exact: true }).click();

  await expect.poll(() => dialogCalls(page)).toEqual([OPEN_FILE_DIALOG]);
});

test("FILE-235: 開始ウィンドウの「新規作成」を押すと、保存先の画面を出さずに名称未設定の文書を開かせる", async ({
  page,
}) => {
  await openStartWindow(page);
  expect(await dialogCalls(page)).toEqual([]);

  await page.getByRole("button", { name: "新規作成", exact: true }).click();

  // 名称未設定の文書のウィンドウを開いて開始ウィンドウを閉じるのは本体（crates/with-editor-core/tests/acceptance/untitled.rs）。
  await expect.poll(() => dialogCalls(page)).toEqual([NEW_DOCUMENT]);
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
  encoding?: string;
  bom?: boolean;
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
  // 3 秒たつと消える。消えるときのフェード（200 ms。docs/spec/app.md の「知らせ」）を終えるまで進める。
  await page.clock.runFor(300);
  // 消える（画面に見えなくなる）。
  await expect(toast).toBeHidden();
});

test("FILE-247: 知らせの上にポインタを置いたまま 5 秒たっても消えず、離してから 2.9 秒では出ていて、3 秒たつと消える", async ({
  page,
}) => {
  const canonical = new FakeCanonical(THREE_LINES);
  await openThreeLineWindow(page, canonical);

  await importLine2(page, canonical);
  const toast = page.getByText(IMPORTED, { exact: true });
  await expect(toast).toBeVisible();
  await toast.hover();

  await page.clock.runFor(5_000);
  await expect(toast).toBeVisible();
  expect(
    await toast.evaluate((el) =>
      el.checkVisibility({ opacityProperty: true, visibilityProperty: true }),
    ),
  ).toBe(true);

  // ポインタを離す（エディタの左上へ）。
  await page.mouse.move(5, 5);
  await page.clock.runFor(2_900);
  await expect(toast).toBeVisible();
  // 3 秒たつと消える（消えるフェードの 200 ms を含めて進める）。
  await page.clock.runFor(300);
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

// ---- 文字コードを指定して開き直す（docs/spec/files.md の「文字コード」の「開き直す」、docs/spec/app.md の「ウィンドウ」の下端の欄） ----
// 文書の文字コードは本体が `document-save-status` の `encoding`・`bom` で、開き直したことはイベント `document-reopened`
// （`displayName` は開き直したあとの表示の名前）で知らせる。下端の欄の一覧で選ぶと、画面は本体のコマンド `document_reopen`
// （`documentId`・`encoding`）を呼ぶ。読み直した本文は本体からの正本の変更（FakeCanonical.externalReplace）で模す。
// 確かめ・開き直せないときのシート・メニューのサブメニューは本体の側（crates/with-editor-core/tests/acceptance/files.rs）と
// docs/manual-tests/files.md で確かめる。

const REOPEN = "document_reopen";
const ENCODING_TOOLTIP = "文字コードを指定して開き直す";
const REOPEN_LIST = [
  "UTF-8",
  "UTF-16 LE",
  "UTF-16 BE",
  "Shift_JIS",
  "EUC-JP",
  "ISO-2022-JP",
  "windows-1252",
  "GBK",
  "Big5",
  "EUC-KR",
];

const encodingName = (display: string) =>
  `文字コード: ${display}。押すと文字コードを指定して開き直せます`;

/** 下端の欄の文字コードの要素。 */
const encodingButton = (page: Page, display: string) =>
  page.getByRole("button", { name: encodingName(display), exact: true });

/** 文字コードが `encoding`（BOM `bom`）の文書のウィンドウを開く。 */
async function openEncodedWindow(
  page: Page,
  canonical: FakeCanonical,
  status: { encoding: string; bom?: boolean; missing?: boolean; invalidEncoding?: string | null },
): Promise<void> {
  await page.clock.install();
  await canonical.attach(page, "window-1", { document_reopen: () => null });
  await page.goto("/");
  await expect(page.locator(".cm-content")).toContainText(canonical.content().split("\n")[0]);
  await page.clock.pauseAt(Date.now() + 60_000);
  await emitEvent(page, "document-save-status", saveStatus({ bom: false, ...status }));
}

/** 一覧の項目が、文字コードの名前（✓ の印を除いた読み上げの名前）でこの順に並ぶ。 */
async function expectChoices(items: Locator): Promise<void> {
  await expect(items).toHaveCount(REOPEN_LIST.length);
  for (const [i, name] of REOPEN_LIST.entries()) {
    await expect(items.nth(i)).toHaveAccessibleName(name);
    await expect(items.nth(i)).toContainText(name);
  }
}

/** 画面が本体に頼んだ開き直しの引数（呼んだ順）。 */
async function reopenCalls(page: Page): Promise<unknown[]> {
  return page.evaluate(
    (name) =>
      (window as unknown as { __IPC_CALLS__: { cmd: string; args: unknown }[] }).__IPC_CALLS__
        .filter((c) => c.cmd === name)
        .map((c) => c.args),
    REOPEN,
  );
}

test("APP-070: UTF-8 の文書では下端の欄の右端に UTF-8 の button が出て、読み上げの名前とツールチップが付き、押すと一覧が順に出て UTF-8 にだけ ✓ が付き、Esc で閉じると何も変わらない", async ({
  page,
}) => {
  const canonical = new FakeCanonical("abc\n");
  await openEncodedWindow(page, canonical, { encoding: "UTF-8" });

  const button = encodingButton(page, "UTF-8");
  await expect(button).toBeVisible();
  await expect(button).toHaveText("UTF-8");
  // 右端にある（ウィンドウの右半分）。
  const box = (await button.boundingBox())!;
  expect(box.x + box.width).toBeGreaterThan(page.viewportSize()!.width / 2);
  await button.hover();
  await expect(button).toHaveAccessibleDescription(ENCODING_TOOLTIP);

  await button.click();

  const menu = page.getByRole("menu");
  await expect(menu).toBeVisible();
  const items = menu.getByRole("menuitemradio");
  await expectChoices(items);
  // 区切りは ISO-2022-JP と windows-1252 の間に 1 つ。
  await expect(menu.getByRole("separator")).toHaveCount(1);
  const separator = (await menu.getByRole("separator").boundingBox())!;
  const iso = (await items.nth(5).boundingBox())!;
  const w1252 = (await items.nth(6).boundingBox())!;
  expect(separator.y).toBeGreaterThanOrEqual(iso.y + iso.height - 1);
  expect(separator.y + separator.height).toBeLessThanOrEqual(w1252.y + 1);
  // 要素の上に出る。
  const menuBox = (await menu.boundingBox())!;
  expect(menuBox.y + menuBox.height).toBeLessThanOrEqual(box.y + 1);
  for (const [i, name] of REOPEN_LIST.entries()) {
    await expect(items.nth(i)).toHaveAttribute("aria-checked", name === "UTF-8" ? "true" : "false");
  }

  await page.keyboard.press("Escape");

  await expect(menu).toBeHidden();
  await expect(button).toHaveText("UTF-8");
  expect(await reopenCalls(page)).toEqual([]);
  expect(canonical.content()).toBe("abc\n");
});

test("APP-070: 推測で windows-1250 になった文書では、下端の欄に windows-1250 が出て、一覧のどの項目にも ✓ が付かない", async ({
  page,
}) => {
  const canonical = new FakeCanonical("“ú–{Œê\n");
  await openEncodedWindow(page, canonical, { encoding: "windows-1250" });

  const button = encodingButton(page, "windows-1250");
  await expect(button).toHaveText("windows-1250");
  await button.click();

  const items = page.getByRole("menu").getByRole("menuitemradio");
  await expectChoices(items);
  for (let i = 0; i < REOPEN_LIST.length; i++) {
    await expect(items.nth(i)).toHaveAttribute("aria-checked", "false");
  }
});

test("FILE-143: 下端の欄で Shift_JIS を選ぶと本体に開き直しを頼み、本体が読み直すと本文が日本語になり、下端の欄が Shift_JIS になり、知らせ「Shift_JIS で開き直しました」が出る", async ({
  page,
}) => {
  const garbled = "“ú–{Œê\n";
  const canonical = new FakeCanonical(garbled);
  await openEncodedWindow(page, canonical, { encoding: "windows-1250" });

  await encodingButton(page, "windows-1250").click();
  await page.getByRole("menuitemradio", { name: "Shift_JIS", exact: true }).click();

  await expect
    .poll(() => reopenCalls(page))
    .toEqual([{ documentId: "doc-1", encoding: "Shift_JIS" }]);
  canonical.externalReplace(0, garbled.length, "日本語\n");
  await emitEvent(page, "document-save-status", saveStatus({ encoding: "Shift_JIS", bom: false }));
  await emitEvent(page, "document-reopened", { displayName: "Shift_JIS" });

  await expect(page.locator(".cm-line").nth(0)).toHaveText("日本語");
  await expect(encodingButton(page, "Shift_JIS")).toHaveText("Shift_JIS");
  const toast = page.getByText("Shift_JIS で開き直しました", { exact: true });
  await expect(toast).toBeVisible();
  // 3 秒と、消えるフェード（200 ms。docs/spec/app.md の「知らせ」）を進める。
  await page.clock.runFor(3_300);
  await expect(toast).toBeHidden();
  // 開き直したあとの一覧では Shift_JIS に ✓。
  await encodingButton(page, "Shift_JIS").click();
  await expect(page.getByRole("menuitemradio", { name: "Shift_JIS", exact: true })).toHaveAttribute(
    "aria-checked",
    "true",
  );
});

test("FILE-147: 開き直しで本文が入れ替わったあとに Cmd+Z を押しても、本文は開き直す前の内容に戻らない", async ({
  page,
}) => {
  const garbled = "“ú–{Œê\n";
  const canonical = new FakeCanonical(garbled);
  await openEncodedWindow(page, canonical, { encoding: "windows-1250" });
  await page.locator(".cm-content").click();

  canonical.externalReplace(0, garbled.length, "日本語\n");
  await emitEvent(page, "document-save-status", saveStatus({ encoding: "Shift_JIS", bom: false }));
  await emitEvent(page, "document-reopened", { displayName: "Shift_JIS" });
  await expect(page.locator(".cm-line").nth(0)).toHaveText("日本語");

  await page.keyboard.press("ControlOrMeta+z");

  await expect(page.locator(".cm-line").nth(0)).toHaveText("日本語");
  expect(canonical.content()).toBe("日本語\n");
});

// ---- 最後に保存した版に戻す（FILE-186・FILE-187 の画面の側） ----
// メニューの項目と確かめのシートは本体が出すので、「戻す」は本体が今の本文から読んだ内容への差分を出どころが外部の変更
// として正本に入れ（FakeCanonical.externalReplace）、保存の状態を知らせることで模す。「キャンセル」は本体が何もしない
// こと。読み直す内容・ファイル・シートの文言は crates/with-editor-core/tests/acceptance/revert.rs と
// docs/manual-tests/files.md で確かめる。

/** 本体が送るタブの並び（`a.md` の 1 つ。`dirty` はタブの `●`）。 */
function oneTab(dirty: boolean): Record<string, unknown> {
  return {
    revision: dirty ? 2 : 3,
    tabs: [{ documentId: "doc-1", name: "a.md", path: "/Users/u/a.md", dirty }],
    selected: "doc-1",
  };
}

/** `a.md`（`一\n`）の末尾に `追記` と打ち、本体が未保存と知らせる。 */
async function typeAppendedText(page: Page, canonical: FakeCanonical): Promise<void> {
  await page.clock.install();
  await canonical.attach(page, "window-1");
  await page.goto("/");
  await expect(page.locator(".cm-content")).toContainText("一");
  await page.clock.pauseAt(Date.now() + 60_000);
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("追記");
  await expect.poll(() => canonical.content()).toBe("一\n追記");
  await emitEvent(page, "document-save-status", saveStatus({ dirty: true }));
  await emitEvent(page, "document-tabs", oneTab(true));
  await expect(documentTab(page, "a.md")).toHaveAttribute("aria-label", /未保存/);
}

test("FILE-186: 「戻す」で本体が最後に保存した版にすると、追記 が消え、タブの ● が消え、続けて Cmd+Z を押しても 追記 は戻らない", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n");
  await typeAppendedText(page, canonical);

  canonical.externalReplace("一\n".length, "追記".length, "");
  await emitEvent(page, "document-save-status", saveStatus({}));
  await emitEvent(page, "document-tabs", oneTab(false));

  await expect(page.locator(".cm-content")).not.toContainText("追記");
  await expect(page.locator(".cm-line").nth(0)).toHaveText("一");
  await expect(documentTab(page, "a.md")).not.toHaveAttribute("aria-label", /未保存/);

  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+z");

  await expect(page.locator(".cm-content")).not.toContainText("追記");
  expect(canonical.content()).toBe("一\n");
});

test("FILE-187: 確かめで「キャンセル」を押して本体が何もしないとき、本文に 追記 が残り、タブの ● も残る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n");
  await typeAppendedText(page, canonical);

  await expect(page.locator(".cm-content")).toContainText("追記");
  await expect(documentTab(page, "a.md")).toHaveAttribute("aria-label", /未保存/);
  expect(canonical.content()).toBe("一\n追記");
});

test("FILE-148: ファイルが見つかりませんの帯が出ている間は、下端の欄の文字コードの要素は名前を出したまま押せず、押しても一覧が出ない", async ({
  page,
}) => {
  const canonical = new FakeCanonical("abc\n");
  await openEncodedWindow(page, canonical, { encoding: "UTF-8" });
  await expect(encodingButton(page, "UTF-8")).not.toHaveAttribute("aria-disabled", "true");

  await emitEvent(page, "document-save-status", saveStatus({ encoding: "UTF-8", missing: true }));
  await expect(page.getByText(MISSING, { exact: true })).toBeVisible();

  const button = encodingButton(page, "UTF-8");
  await expect(button).toHaveAttribute("aria-disabled", "true");
  await expect(button).toHaveText("UTF-8");
  await button.click({ force: true });
  await expect(page.getByRole("menu")).toHaveCount(0);
  expect(await reopenCalls(page)).toEqual([]);

  // ファイルが戻って帯が消えたら、また押せる。
  await emitEvent(page, "document-save-status", saveStatus({ encoding: "UTF-8" }));
  await expect(encodingButton(page, "UTF-8")).not.toHaveAttribute("aria-disabled", "true");
});

test("FILE-149: 文字コードとして正しくない内容の帯が出ているときに UTF-8 で開き直すと、帯が消えて本文がファイルの内容になり、下端の欄が UTF-8 になる", async ({
  page,
}) => {
  const canonical = new FakeCanonical("日本語\n二行目\n");
  await openEncodedWindow(page, canonical, {
    encoding: "Shift_JIS",
    invalidEncoding: "Shift_JIS",
  });
  const banner = page.getByText(
    "アプリの外で Shift_JIS として正しくない内容に変わったため、取り込みませんでした",
    { exact: true },
  );
  await expect(banner).toBeVisible();

  await encodingButton(page, "Shift_JIS").click();
  await page.getByRole("menuitemradio", { name: "UTF-8", exact: true }).click();

  await expect.poll(() => reopenCalls(page)).toEqual([{ documentId: "doc-1", encoding: "UTF-8" }]);
  canonical.externalReplace(0, "日本語\n二行目\n".length, "あ\n");
  await emitEvent(page, "document-save-status", saveStatus({ encoding: "UTF-8" }));
  await emitEvent(page, "document-reopened", { displayName: "UTF-8" });

  await expect(banner).toHaveCount(0);
  await expect(page.locator(".cm-line").nth(0)).toHaveText("あ");
  await expect(encodingButton(page, "UTF-8")).toHaveText("UTF-8");
});

test("FILE-152: BOM 付きの UTF-8 の文書では下端の欄が UTF-8（BOM 付き）になり、一覧では UTF-8 に ✓ が付き、開き直すと知らせ「UTF-8（BOM 付き） で開き直しました」が出る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("a\n");
  await openEncodedWindow(page, canonical, { encoding: "UTF-8", bom: true });

  const button = encodingButton(page, "UTF-8（BOM 付き）");
  await expect(button).toHaveText("UTF-8（BOM 付き）");
  await button.click();
  await expect(page.getByRole("menuitemradio", { name: "UTF-8", exact: true })).toHaveAttribute(
    "aria-checked",
    "true",
  );
  await page.getByRole("menuitemradio", { name: "UTF-8", exact: true }).click();

  await expect.poll(() => reopenCalls(page)).toEqual([{ documentId: "doc-1", encoding: "UTF-8" }]);
  await emitEvent(page, "document-save-status", saveStatus({ encoding: "UTF-8", bom: true }));
  await emitEvent(page, "document-reopened", { displayName: "UTF-8（BOM 付き）" });

  await expect(page.getByText("UTF-8（BOM 付き） で開き直しました", { exact: true })).toBeVisible();
  await expect(encodingButton(page, "UTF-8（BOM 付き）")).toBeVisible();

  // 続けて windows-1252 で開き直すと、下端の欄が windows-1252 になる。
  canonical.externalReplace(0, "a\n".length, "ï»¿a\n");
  await emitEvent(page, "document-save-status", saveStatus({ encoding: "windows-1252" }));
  await emitEvent(page, "document-reopened", { displayName: "windows-1252" });
  await expect(page.locator(".cm-line").nth(0)).toHaveText("ï»¿a");
  await expect(encodingButton(page, "windows-1252")).toHaveText("windows-1252");
});

// ---- 名称変更と移動（docs/spec/files.md の「名称変更と移動」）の文書のウィンドウの側 ----
// 文書のウィンドウ（入口は本番と同じ `/`、ラベル `window-1`）を開き、タブと文書は e2e/support/fake-tabs.ts で模す。
// メニューの「名称変更…」は本体がウィンドウに送る `menu-rename`（`{ documentId }`）に、枠の「名称変更」（Return）で
// 本体に頼むことは `document_rename`（`{ documentId, name }`）を呼ぶことに読み替える。名前を確かめて変えるのは本体なので、
// 本体の答え（変えた・同じ名前なら `null`、変えなかったら理由の文）と、変えたあとに本体が送るタブの並び
// （`document-tabs` の名前・パス）は、ここでは SPEC のとおりに模す。本体の側の確かめ方・ファイルの名前の変わり方は
// crates/with-editor-core/tests/acceptance/relocate.rs、メニュー・OS のフォルダを選ぶ画面・ウィンドウの題名は
// docs/manual-tests/files.md で確かめる。待ちは要素の状態で待ち、実時間では待たない。

/** 名称変更を模した本体。`answer` が理由の文を返したら変えない。`null` なら、名前が変わったときはタブを付け替える。 */
interface FakeRename {
  tabs: FakeTabs;
  /** 画面が `document_rename` に渡したもの（呼んだ順）。 */
  calls: { documentId: string; name: string }[];
}

const RENAME_DIR = "/Users/u";

/** 本体の確かめ（SPEC の「名称変更」の順）を模す。`existing` は同じフォルダにあるほかのファイル、`openPaths` はほかの開いている文書。 */
function renameAnswer(
  current: string,
  input: string,
  existing: string[],
  openPaths: string[] = [],
  failure: string | null = null,
): string | null | { renamed: string } {
  const name = input.trim();
  if (name === "" || name === "." || name === ".." || name.includes("/") || name.includes(":")) {
    return "この名前は使えません";
  }
  if (name === current) return null;
  if (existing.some((e) => e === name))
    return `“${name}” はすでにあります。別の名前にしてください。`;
  if (openPaths.includes(`${RENAME_DIR}/${name}`)) return "すでに開いている文書です";
  if (failure !== null) return failure;
  return { renamed: name };
}

async function openRenameWindow(
  page: Page,
  files: FakeFile[],
  options: { existing?: string[]; openPaths?: string[]; failure?: string } = {},
): Promise<FakeRename> {
  const tabs = new FakeTabs(files);
  const fake: FakeRename = { tabs, calls: [] };
  await page.exposeFunction(
    "__renameDocument",
    async ({ documentId, name }: { documentId: string; name: string }) => {
      fake.calls.push({ documentId, name });
      const d = tabs.doc(documentId);
      const answer = renameAnswer(
        d.name,
        name,
        options.existing ?? [],
        options.openPaths ?? [],
        options.failure ?? null,
      );
      if (answer !== null && typeof answer === "object") {
        await tabs.rename(documentId, answer.renamed, `${RENAME_DIR}/${answer.renamed}`);
        return null;
      }
      return answer;
    },
  );
  await tabs.attach(page, {
    document_rename: (args) =>
      (
        window as unknown as { __renameDocument: (a: unknown) => Promise<string | null> }
      ).__renameDocument(args),
  });
  await page.goto("/");
  await expect(page.getByRole("tablist").first()).toBeVisible();
  await expect(page.locator(".cm-content")).toContainText(
    files[files.length - 1].content.split("\n")[0],
  );
  return fake;
}

const renameDialog = (page: Page): Locator => page.getByRole("dialog", { name: "名称変更" });
const renameInput = (page: Page): Locator =>
  renameDialog(page).getByRole("textbox", { name: "名前" });

/** 読み上げの名前が `name` で始まるタブ（`a.md` と `a.md 未保存` の両方）。 */
function documentTab(page: Page, name: string): Locator {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return page
    .locator(".document-tab-bar")
    .getByRole("tab", { name: new RegExp(`^${escaped}( |$)`) });
}

async function chooseRename(page: Page, fake: FakeRename): Promise<void> {
  const id = fake.tabs.selected();
  await fake.tabs.sent();
  await emitEvent(page, "menu-rename", { documentId: id });
  await expect(renameDialog(page)).toBeVisible();
}

/** 枠の入力欄を `name` にして Return を押す。 */
async function submitRename(page: Page, name: string): Promise<void> {
  await renameInput(page).fill(name);
  await renameInput(page).press("Enter");
}

test("FILE-171: a.md で「名称変更…」を選ぶと題名 名称変更 の枠が出て、入力欄が a.md で a だけが選ばれ、「キャンセル」「名称変更」が並び、Esc で閉じると名前は変わらない", async ({
  page,
}) => {
  const fake = await openRenameWindow(page, [{ name: "a.md", content: "一\n" }]);

  await chooseRename(page, fake);

  await expect(renameDialog(page)).toHaveAttribute("aria-modal", "true");
  await expect(renameInput(page)).toHaveValue("a.md");
  await expect(renameInput(page)).toBeFocused();
  const selection = await renameInput(page).evaluate((el) => {
    const input = el as HTMLInputElement;
    return [input.selectionStart, input.selectionEnd];
  });
  expect(selection).toEqual([0, 1]);
  const buttons = await renameDialog(page)
    .getByRole("button")
    .evaluateAll((els) => els.map((el) => el.textContent?.trim()));
  expect(buttons).toEqual(["キャンセル", "名称変更"]);

  await page.keyboard.press("Escape");

  await expect(renameDialog(page)).toHaveCount(0);
  expect(fake.calls).toEqual([]);
  await expect(documentTab(page, "a.md")).toBeVisible();
  expect(fake.tabs.doc(fake.tabs.selected()!).name).toBe("a.md");
});

test("FILE-170: a.md に 追記 と打って保存していない状態で b.md に名称変更すると、タブが b.md の未保存になり、本文はそのまま、帯も取り込みの知らせも出ない", async ({
  page,
}) => {
  const fake = await openRenameWindow(page, [{ name: "a.md", content: "一\n" }]);
  const id = fake.tabs.selected()!;
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("追記");
  await expect.poll(() => fake.tabs.content(id)).toBe("一\n追記");
  await expect(documentTab(page, "a.md")).toHaveAttribute("aria-label", /未保存/);

  await chooseRename(page, fake);
  await submitRename(page, "b.md");

  await expect(renameDialog(page)).toHaveCount(0);
  expect(fake.calls).toEqual([{ documentId: id, name: "b.md" }]);
  await expect(documentTab(page, "b.md")).toHaveAttribute("aria-label", /^b\.md .*未保存/);
  await expect(documentTab(page, "a.md")).toHaveCount(0);
  await expect(documentTab(page, "b.md").getByText("●", { exact: true })).toBeAttached();
  await expect(page.locator(".cm-content")).toContainText("追記");
  expect(fake.tabs.content(id)).toBe("一\n追記");
  await expect(page.getByText(MISSING, { exact: true })).toHaveCount(0);
  await expect(page.getByText(IMPORTED, { exact: true })).toHaveCount(0);
});

test("FILE-172: c.md があるときに c.md を入れると枠は閉じず理由の文が出て、入力を変えると消える。A.md では枠が閉じてタブが A.md になり、a.md のままなら枠が閉じて何も変わらない", async ({
  page,
}) => {
  const fake = await openRenameWindow(page, [{ name: "a.md", content: "a\n" }], {
    existing: ["a.md", "c.md"],
  });

  await chooseRename(page, fake);
  await submitRename(page, "c.md");

  const alert = renameDialog(page).getByRole("alert");
  await expect(alert).toHaveText("“c.md” はすでにあります。別の名前にしてください。");
  await expect(renameDialog(page)).toBeVisible();
  await expect(documentTab(page, "a.md")).toBeVisible();

  await renameInput(page).press("Backspace");
  await expect(renameDialog(page).getByText("はすでにあります", { exact: false })).toHaveCount(0);

  // 今の名前のまま Return を押すと、何もせずに閉じる。
  await submitRename(page, "a.md");
  await expect(renameDialog(page)).toHaveCount(0);
  await expect(documentTab(page, "a.md")).toBeVisible();

  await chooseRename(page, fake);
  await submitRename(page, "A.md");

  await expect(renameDialog(page)).toHaveCount(0);
  await expect(documentTab(page, "A.md")).toBeVisible();
  await expect(documentTab(page, "a.md")).toHaveCount(0);
});

test("FILE-173: 空白だけ・x/y.md・a:b.md・.. では枠が閉じず この名前は使えません が出て、前後に空白のある b.md では b.md に変わる", async ({
  page,
}) => {
  const fake = await openRenameWindow(page, [{ name: "a.md", content: "a\n" }]);
  await chooseRename(page, fake);

  for (const input of ["   ", "x/y.md", "a:b.md", ".."]) {
    await submitRename(page, input);
    await expect(renameDialog(page).getByRole("alert")).toHaveText("この名前は使えません");
    await expect(renameDialog(page)).toBeVisible();
    await expect(documentTab(page, "a.md")).toBeVisible();
  }

  await submitRename(page, " b.md ");

  await expect(renameDialog(page)).toHaveCount(0);
  await expect(documentTab(page, "b.md")).toBeVisible();
});

test("FILE-176: 書き込みの権限がなくて変えられないとき、枠は閉じず 名称変更できません: 書き込みの権限がありません が出て、タブは a.md のまま", async ({
  page,
}) => {
  const fake = await openRenameWindow(page, [{ name: "a.md", content: "a\n" }], {
    failure: "名称変更できません: 書き込みの権限がありません",
  });
  await chooseRename(page, fake);

  await submitRename(page, "b.md");

  await expect(renameDialog(page).getByRole("alert")).toHaveText(
    "名称変更できません: 書き込みの権限がありません",
  );
  await expect(renameDialog(page)).toBeVisible();
  await expect(documentTab(page, "a.md")).toBeVisible();
  await expect(documentTab(page, "b.md")).toHaveCount(0);
});

test("FILE-184: b.md が開いているときに a.md を b.md にしようとすると、枠は閉じず すでに開いている文書です が出て、a.md は変わらない", async ({
  page,
}) => {
  const fake = await openRenameWindow(
    page,
    [
      { name: "b.md", content: "b\n" },
      { name: "a.md", content: "a\n" },
    ],
    { openPaths: [`${RENAME_DIR}/b.md`] },
  );
  await chooseRename(page, fake);

  await submitRename(page, "b.md");

  await expect(renameDialog(page).getByRole("alert")).toHaveText("すでに開いている文書です");
  await expect(renameDialog(page)).toBeVisible();
  await expect(documentTab(page, "a.md")).toBeVisible();
});

test("FILE-182: エージェントが足し人間が打ったあとに b.md に名称変更しても、Cmd+Z で 人間 だけが消え、エージェント の変更は残る", async ({
  page,
}) => {
  const fake = await openRenameWindow(page, [{ name: "a.md", content: "一\n" }]);
  const id = fake.tabs.selected()!;
  fake.tabs.agentInsert(id, "エージェント");
  await expect(page.locator(".cm-content")).toContainText("エージェント");
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("人間");
  await expect.poll(() => fake.tabs.content(id)).toBe("一\nエージェント人間");

  await chooseRename(page, fake);
  await submitRename(page, "b.md");
  await expect(renameDialog(page)).toHaveCount(0);
  await expect(documentTab(page, "b.md")).toBeVisible();

  await emitEvent(page, "menu-undo", null);

  await expect.poll(() => fake.tabs.content(id)).toBe("一\nエージェント");
  await expect(page.locator(".cm-content")).not.toContainText("人間");
  await expect(page.locator(".cm-content")).toContainText("エージェント");
});

// ---- 新しく作る（docs/spec/files.md の「新しく作る」）の文書のウィンドウの側 ----
// 「Cmd+N」「新規作成」で本体が名称未設定の文書を開いたことは、本体がタブ（`path: null`・`name: "名称未設定"`）を
// 足して `document-tabs` を送ることに読み替える（e2e/support/fake-tabs.ts）。名前の付け方・ファイルを作らないこと・
// `list_documents` は本体の側（crates/with-editor-core/tests/acceptance/untitled.rs）、メニューの項目が押せないこと・
// 保存先の画面は docs/manual-tests/files.md で確かめる。

const UNTITLED: FakeFile = { name: "名称未設定", path: null, content: "" };

/** ファイルのある `files` のタブの文書のウィンドウを開く。 */
async function openTabsWindow(page: Page, files: FakeFile[]): Promise<FakeTabs> {
  const tabs = new FakeTabs(files);
  await tabs.attach(page, { document_reopen: () => null });
  await page.goto("/");
  await expect(page.getByRole("tablist").first()).toBeVisible();
  await expect(page.locator(".cm-content")).toContainText(
    files[files.length - 1].content.split("\n")[0],
  );
  return tabs;
}

test("FILE-233: 文書のウィンドウで Cmd+N を押すと、名前が 名称未設定 で ● のない空のタブが開いて選ばれ、ツールチップは まだ保存していません。続けて押すと 名称未設定 2 のタブが開く", async ({
  page,
}) => {
  const tabs = await openTabsWindow(page, [{ name: "a.md", content: "エー\n" }]);

  const id = await tabs.open(UNTITLED);

  const untitled = documentTab(page, "名称未設定");
  await expect(untitled).toHaveAttribute("aria-selected", "true");
  await expect(untitled).not.toHaveAttribute("aria-label", /未保存/);
  const dot = untitled.getByText("●", { exact: true });
  await expect
    .poll(() =>
      dot.evaluate((el) => el.checkVisibility({ opacityProperty: true, visibilityProperty: true })),
    )
    .toBe(false);
  await expect(untitled).toHaveAttribute("title", "まだ保存していません");
  await expect(page.locator(".cm-content")).not.toContainText("エー");
  await expect(page.locator(".cm-content")).toHaveText("");
  expect(tabs.content(id)).toBe("");
  await expect(documentTab(page, "a.md")).toHaveAttribute("title", "/Users/u/a.md");

  await tabs.open({ ...UNTITLED, name: "名称未設定 2" });

  const second = documentTab(page, "名称未設定 2");
  await expect(second).toHaveAttribute("aria-selected", "true");
  await expect(second).toHaveAttribute("title", "まだ保存していません");
  await expect(page.locator(".document-tab-bar").getByRole("tab")).toHaveCount(3);
});

test("FILE-243: 名称未設定 に打って ● が出ているとき、下端の欄の文字コードの要素は UTF-8 を出して押せず（aria-disabled=true）、押しても一覧が出ない。行と列は 行 1、列 4、改行コードは LF", async ({
  page,
}) => {
  const tabs = await openTabsWindow(page, [{ name: "a.md", content: "エー\n" }]);
  const id = await tabs.open(UNTITLED);
  await expect(documentTab(page, "名称未設定")).toHaveAttribute("aria-selected", "true");
  await page.locator(".cm-content").click();
  await page.keyboard.insertText("打った");
  await expect.poll(() => tabs.content(id)).toBe("打った");
  await expect(documentTab(page, "名称未設定")).toHaveAttribute("aria-label", /未保存/);
  await emitEvent(page, "document-save-status", saveStatus({ dirty: true, encoding: "UTF-8" }));

  const button = encodingButton(page, "UTF-8");
  await expect(button).toHaveText("UTF-8");
  await expect(button).toHaveAttribute("aria-disabled", "true");
  await button.click({ force: true });
  await expect(page.getByRole("menu")).toHaveCount(0);
  expect(await reopenCalls(page)).toEqual([]);
  const statusBar = page.locator(".document-status");
  await expect(statusBar.getByText("行 1、列 4", { exact: true })).toBeVisible();
  await expect(statusBar.getByText("LF", { exact: true })).toBeVisible();
});

// ---- 改行コードが混ざっているとき（docs/spec/files.md の「改行コード」の「混ざっているとき」）の文書のウィンドウの側 ----
// 本体が読んだファイルの LF と CRLF の数は、つないだとき（`document_sync_connect` の `mixedLineEndings`）と
// `document-save-status` の `mixedLineEndings` で知らせる。帯の「閉じる」は本体のコマンド
// `document_dismiss_line_endings` を呼ぶことに読み替え、本体が帯を消した状態を `document-save-status` で送る。
// ファイルの中身・更新日時・保存で改行がそろうこと・外部の変更で数え直すことは本体の側
// crates/with-editor-core/tests/acceptance/line_endings.rs（FILE-005 は files.rs）で確かめる。

const MIXED_CRLF =
  "改行コードが混ざっています（LF 1 行・CRLF 2 行）。保存すると、すべて CRLF にそろえます。";
const MIXED_LF =
  "改行コードが混ざっています（LF 2 行・CRLF 1 行）。保存すると、すべて LF にそろえます。";
const DISMISS_LINE_ENDINGS = "document_dismiss_line_endings";

/** 画面が本体に頼んだコマンドのうち、名前が `name` のものの数。 */
async function callCount(page: Page, name: string): Promise<number> {
  return page.evaluate(
    (cmd) =>
      (window as unknown as { __IPC_CALLS__: { cmd: string }[] }).__IPC_CALLS__.filter(
        (c) => c.cmd === cmd,
      ).length,
    name,
  );
}

test("FILE-259: a\\r\\nb\\r\\nc\\n の mixed.md を開くと、閉じるのボタンのある改行コードの帯が出て下端の欄が CRLF。d を打って保存すると帯が消える", async ({
  page,
}) => {
  const tabs = await openTabsWindow(page, [
    {
      name: "mixed.md",
      content: "a\nb\nc\n",
      lineEnding: "CRLF",
      mixedLineEndings: { lf: 1, crlf: 2 },
    },
  ]);
  const banner = page.locator(".banner").filter({ hasText: MIXED_CRLF });
  await expect(banner).toBeVisible();
  await expect(banner.getByRole("button")).toHaveText(["閉じる"]);
  await expect(page.locator(".document-status").getByText("CRLF", { exact: true })).toBeVisible();

  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("d");
  await expect.poll(() => tabs.content(tabs.ids()[0])).toBe("a\nb\nc\nd");
  // 本体が保存を書き終え、帯を消した状態を知らせる。
  await emitEvent(page, "document-save-status", { ...saveStatus({}), lineEnding: "CRLF" });
  await expect(page.getByText(MIXED_CRLF, { exact: true })).toHaveCount(0);
});

test("FILE-260: mixed.md の改行コードの帯の閉じるを押すと、本体に帯を消すよう頼み、帯が消えてタブに ● は出ない", async ({
  page,
}) => {
  await openTabsWindow(page, [
    {
      name: "mixed.md",
      content: "a\nb\nc\n",
      lineEnding: "CRLF",
      mixedLineEndings: { lf: 1, crlf: 2 },
    },
  ]);
  const banner = page.locator(".banner").filter({ hasText: MIXED_CRLF });
  await banner.getByRole("button", { name: "閉じる" }).click();
  await expect.poll(() => callCount(page, DISMISS_LINE_ENDINGS)).toBe(1);
  await emitEvent(page, "document-save-status", { ...saveStatus({}), lineEnding: "CRLF" });

  await expect(page.getByText(MIXED_CRLF, { exact: true })).toHaveCount(0);
  await expect(documentTab(page, "mixed.md")).not.toHaveAttribute("aria-label", /未保存/);
  await expect(page.locator(".cm-content")).toHaveText(/a\s*b\s*c/);
});

test("FILE-261: 混ざっていない crlf.md と cr.txt を開いても改行コードの帯は出ない", async ({
  page,
}) => {
  await openTabsWindow(page, [
    { name: "cr.txt", content: "a\rb\nc\n" },
    { name: "crlf.md", content: "a\nb\n", lineEnding: "CRLF" },
  ]);
  await expect(page.getByText(/^改行コードが混ざっています/)).toHaveCount(0);
  await documentTab(page, "cr.txt").click();
  await expect(documentTab(page, "cr.txt")).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".cm-content")).toContainText("c");
  await expect(page.getByText(/^改行コードが混ざっています/)).toHaveCount(0);
});

test("FILE-262: lf.md が外で a\\r\\nb\\nc\\n に書き換えられて本体が取り込むと LF にそろえる帯が出て、a\\nb\\nc\\n に戻ると消える", async ({
  page,
}) => {
  await openTabsWindow(page, [{ name: "lf.md", content: "a\nb\n" }]);
  await expect(page.getByText(/^改行コードが混ざっています/)).toHaveCount(0);

  await emitEvent(page, "document-save-status", {
    ...saveStatus({}),
    lineEnding: "LF",
    mixedLineEndings: { lf: 2, crlf: 1 },
  });
  const banner = page.locator(".banner").filter({ hasText: MIXED_LF });
  await expect(banner).toBeVisible();
  await expect(banner.getByRole("button")).toHaveText(["閉じる"]);

  await emitEvent(page, "document-save-status", {
    ...saveStatus({}),
    lineEnding: "LF",
    mixedLineEndings: null,
  });
  await expect(page.getByText(MIXED_LF, { exact: true })).toHaveCount(0);
});
