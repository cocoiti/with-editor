import { expect, type Locator, type Page, test } from "@playwright/test";
import {
  FakeFolder,
  file,
  folder,
  type FolderEntry,
  type FolderListError,
} from "./support/fake-folder";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent, mockIpc } from "./support/mock-ipc";

// フォルダとサイドバー（docs/spec/folders.md）の画面の側の受け入れテスト。
// 画面を Vite で起動し（入口は本番と同じ `/`、ラベル `window-1`）、本体は e2e/support/fake-tabs.ts（タブ）と
// e2e/support/fake-folder.ts（フォルダの中身・サイドバーから開く・監視の知らせ）で模す。
// フォルダの中身の並べ方・隠すもの・シンボリックリンク・監視の 2 秒・題名・`list_documents`・開く先の規則は本体が
// 決めるので crates/with-editor-core/tests/acceptance/folders.rs で、OS のフォルダを選ぶ画面・ダイアログ・
// ネイティブのメニュー（Ctrl+Cmd+S・Cmd+W・Cmd+S）・ウィンドウの大きさは docs/manual-tests/folders.md で確かめる。
// メニューの「サイドバーを隠す」は本体がウィンドウに送る `folder-sidebar` に読み替える。
// 待ちは要素の状態で待ち、実時間では待たない。

const WIDTH = 1200;
const HEIGHT = 800;
test.use({ viewport: { width: WIDTH, height: HEIGHT } });

const ROOT = "/Users/u/notes";
const HIGHLIGHT = "rgba(37, 99, 235, 0.15)";
const PLACEHOLDER = "サイドバーからファイルを選んでください";

const NOTES: FolderEntry[] = [folder("sub"), file("a.md"), file("b.txt"), file("c.json")];

/** `notes` のフォルダのウィンドウを開き、サイドバーの一覧が出るまで待つ。 */
async function openFolder(
  page: Page,
  entries: Record<string, FolderEntry[] | FolderListError> = { [ROOT]: NOTES },
  files: FakeFile[] = [],
  selected?: number,
): Promise<FakeFolder> {
  const tabs = new FakeTabs(files, selected);
  const fake = new FakeFolder(tabs, ROOT, "notes", entries);
  await fake.attach(page);
  await page.goto("/");
  await expect(tree(page)).toBeVisible();
  return fake;
}

const tree = (page: Page): Locator => page.getByRole("tree", { name: "notes" });
const rows = (page: Page): Locator => tree(page).getByRole("treeitem");
const separator = (page: Page): Locator => page.getByRole("separator");
// 右の欄の切り替え（tablist「右の欄」）と分けるため、タブの列はいちばん前の tablist とする。
const tabBar = (page: Page): Locator => page.getByRole("tablist").first();
const tabs = (page: Page): Locator => tabBar(page).getByRole("tab");
const editor = (page: Page): Locator => page.locator(".cm-content");

/** 名前が `name` の行。 */
function row(page: Page, name: string): Locator {
  return rows(page).filter({ has: page.getByText(name, { exact: true }) });
}

/** 一覧の行の名前（上から順。開閉の三角を除く）。 */
function rowNames(page: Page): Promise<string[]> {
  return rows(page).evaluateAll((els) =>
    els.map((el) => (el.textContent ?? "").replace(/[▸▾]/g, "").trim()),
  );
}

function tab(page: Page, name: string): Locator {
  return page.getByRole("tab", { name: new RegExp(`^${name.replace(/\./g, "\\.")}( |$)`) });
}

async function left(locator: Locator): Promise<number> {
  const box = await locator.boundingBox();
  if (!box) throw new Error("要素が見えない");
  return box.x;
}

/** 一覧をスクロールしている要素（tree かその祖先）の scrollTop。 */
function scrollTop(page: Page): Promise<number> {
  return tree(page).evaluate((el) => {
    for (let e: Element | null = el; e; e = e.parentElement) {
      if (e.scrollHeight > e.clientHeight + 1 && getComputedStyle(e).overflowY !== "visible") {
        return e.scrollTop;
      }
    }
    return 0;
  });
}

/** 一覧を `y` px までスクロールする。 */
async function scrollTo(page: Page, y: number): Promise<void> {
  await tree(page).evaluate((el, y) => {
    for (let e: Element | null = el; e; e = e.parentElement) {
      if (e.scrollHeight > e.clientHeight + 1 && getComputedStyle(e).overflowY !== "visible") {
        e.scrollTop = y;
        e.dispatchEvent(new Event("scroll"));
        return;
      }
    }
    throw new Error("一覧はスクロールしない");
  }, y);
}

/** 境目を、ウィンドウの左端から `x` px の位置までドラッグする。 */
async function dragSeparatorTo(page: Page, x: number): Promise<void> {
  const box = await separator(page).boundingBox();
  if (!box) throw new Error("境目が見えない");
  const y = box.y + box.height / 2;
  await page.mouse.move(box.x + box.width / 2, y);
  await page.mouse.down();
  for (const step of [0.25, 0.5, 0.75, 1]) {
    await page.mouse.move(box.x + box.width / 2 + (x - box.x - box.width / 2) * step, y);
  }
  await page.mouse.up();
}

const fillers = (prefix: string, n: number, kind: "file" | "folder" = "file"): FolderEntry[] =>
  Array.from({ length: n }, (_, i) => ({
    name: `${prefix}${String(i + 1).padStart(3, "0")}`,
    kind,
  }));

// ---------------------------------------------------------------------------------------------

test("FOLDER-001: notes を開くと、幅 240px のサイドバーに太字の notes と sub・a.md・b.txt・c.json がこの順に出て、タブは 0 個", async ({
  page,
}) => {
  await openFolder(page);

  await expect(rows(page)).toHaveCount(4);
  expect(await rowNames(page)).toEqual(["sub", "a.md", "b.txt", "c.json"]);
  const heading = page.getByText("notes", { exact: true });
  await expect(heading).toBeVisible();
  expect(
    Number(await heading.evaluate((el) => getComputedStyle(el).fontWeight)),
  ).toBeGreaterThanOrEqual(600);
  await expect(separator(page)).toHaveAttribute("aria-valuenow", "240");
  expect(await left(tabBar(page))).toBeCloseTo(240, 0);
  await expect(tabs(page)).toHaveCount(0);
  await expect(page.getByText(PLACEHOLDER)).toBeVisible();
});

test("FOLDER-002: a.md の行を押すと、そのウィンドウに a.md のタブが開いて選ばれ、行の背景が強調されて aria-selected が true になる", async ({
  page,
}) => {
  const fake = await openFolder(page);

  await row(page, "a.md").click();

  await expect(tab(page, "a.md")).toHaveAttribute("aria-selected", "true");
  await expect(tabs(page)).toHaveCount(1);
  await expect(editor(page)).toContainText("a.md の本文");
  expect(fake.opened).toEqual([`${ROOT}/a.md`]);
  await expect(row(page, "a.md")).toHaveAttribute("aria-selected", "true");
  await expect(row(page, "a.md")).toHaveCSS("background-color", HIGHLIGHT);
  await expect(row(page, "b.txt")).toHaveAttribute("aria-selected", "false");
});

test("FOLDER-004: 開いたフォルダ・開いている sub の中にファイルが増える・消えると一覧に出る・消え、sub は開いたままでスクロールの位置は変わらない", async ({
  page,
}) => {
  const root = [folder("sub"), ...fillers("f", 80)];
  const fake = await openFolder(page, { [ROOT]: root, [`${ROOT}/sub`]: [file("x.md")] });
  await row(page, "sub").click();
  await expect(row(page, "sub")).toHaveAttribute("aria-expanded", "true");
  await expect(row(page, "x.md")).toBeVisible();

  // 開いたフォルダのすぐ下に new.md を作って消す。
  fake.set(ROOT, [folder("sub"), file("new.md"), ...fillers("f", 80)]);
  await fake.changed(ROOT);
  await expect(row(page, "new.md")).toBeVisible();
  fake.set(ROOT, root);
  await fake.changed(ROOT);
  await expect(row(page, "new.md")).toHaveCount(0);

  // 一覧をスクロールしてから、開いている sub の中に new.md を作る。
  await scrollTo(page, 600);
  await expect.poll(() => scrollTop(page)).toBe(600);
  fake.set(`${ROOT}/sub`, [file("new.md"), file("x.md")]);
  await fake.changed(`${ROOT}/sub`);
  await expect.poll(() => fake.listed.filter((p) => p === `${ROOT}/sub`).length).toBe(2);
  await expect.poll(() => scrollTop(page)).toBe(600);

  await scrollTo(page, 0);
  await expect(row(page, "new.md")).toBeVisible();
  await expect(row(page, "sub")).toHaveAttribute("aria-expanded", "true");
  expect((await rowNames(page)).slice(0, 4)).toEqual(["sub", "new.md", "x.md", "f001"]);
});

test("FOLDER-006: a.md・b.txt のタブを全部閉じても、サイドバーは残り、エディタの場所に「サイドバーからファイルを選んでください」が出る", async ({
  page,
}) => {
  await openFolder(page, { [ROOT]: NOTES }, [
    { name: "a.md", path: `${ROOT}/a.md`, content: "エーの本文\n" },
    { name: "b.txt", path: `${ROOT}/b.txt`, content: "ビーの本文\n" },
  ]);
  await expect(tabs(page)).toHaveCount(2);
  await expect(page.getByText(PLACEHOLDER)).toHaveCount(0);

  await page.getByRole("button", { name: "b.txt を閉じる", exact: true }).click();
  await expect(tabs(page)).toHaveCount(1);
  await page.getByRole("button", { name: "a.md を閉じる", exact: true }).click();

  await expect(tabs(page)).toHaveCount(0);
  await expect(page.getByText(PLACEHOLDER)).toBeVisible();
  await expect(tree(page)).toBeVisible();
  await expect(rows(page)).toHaveCount(4);
  // 薄い色（不透明度 0.5）。
  expect(
    Number(await page.getByText(PLACEHOLDER).evaluate((el) => getComputedStyle(el).opacity)),
  ).toBeCloseTo(0.5, 2);
});

test("FOLDER-007: サイドバーを隠すとタブの列とエディタが左端から始まり、出し直すと元の幅で戻る。境目は 100px で 160px、600px で 480px にとどまる", async ({
  page,
}) => {
  const fake = await openFolder(page, { [ROOT]: NOTES }, [
    { name: "a.md", path: `${ROOT}/a.md`, content: "エーの本文\n" },
  ]);
  await expect(editor(page)).toContainText("エーの本文");

  await dragSeparatorTo(page, 300);
  await expect(separator(page)).toHaveAttribute("aria-valuenow", "300");
  expect(await left(tabBar(page))).toBeCloseTo(300, 0);

  await fake.toggleSidebar(false);
  await expect(tree(page)).toBeHidden();
  await expect.poll(() => left(tabBar(page))).toBeCloseTo(0, 0);
  expect(await left(page.locator(".cm-editor"))).toBeCloseTo(0, 0);

  await fake.toggleSidebar(true);
  await expect(tree(page)).toBeVisible();
  await expect(separator(page)).toHaveAttribute("aria-valuenow", "300");
  await expect.poll(() => left(tabBar(page))).toBeCloseTo(300, 0);

  await expect(separator(page)).toHaveAttribute("aria-orientation", "vertical");
  await expect(separator(page)).toHaveAttribute("aria-valuemin", "160");
  await expect(separator(page)).toHaveAttribute("aria-valuemax", "480");
  // 境目の上のポインタ（境目そのものか、掴める幅を広げる疑似要素）が左右の大きさを変えるポインタになる。
  const cursors = await separator(page).evaluate((el) =>
    [null, "::before", "::after"].map((pseudo) => getComputedStyle(el, pseudo).cursor),
  );
  expect(
    cursors.some((c) => /^(col|ew)-resize$/.test(c)),
    cursors.join(", "),
  ).toBe(true);

  await dragSeparatorTo(page, 100);
  await expect(separator(page)).toHaveAttribute("aria-valuenow", "160");
  expect(await left(tabBar(page))).toBeCloseTo(160, 0);
  await dragSeparatorTo(page, 600);
  await expect(separator(page)).toHaveAttribute("aria-valuenow", "480");
  expect(await left(tabBar(page))).toBeCloseTo(480, 0);
});

test("FOLDER-008: sub の行で → を押すと開いて aria-expanded が true、← で閉じて false。↓ で a.md に移って Enter で a.md がタブで開く", async ({
  page,
}) => {
  const fake = await openFolder(page, { [ROOT]: NOTES, [`${ROOT}/sub`]: [file("s.md")] });
  // Tab でサイドバーに移ると、最初の行（sub）にフォーカスを置く。
  await tree(page).focus();

  await page.keyboard.press("ArrowRight");
  await expect(row(page, "sub")).toHaveAttribute("aria-expanded", "true");
  await expect(row(page, "s.md")).toBeVisible();
  await page.keyboard.press("ArrowLeft");
  await expect(row(page, "sub")).toHaveAttribute("aria-expanded", "false");
  await expect(row(page, "s.md")).toHaveCount(0);

  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(tab(page, "a.md")).toHaveAttribute("aria-selected", "true");
  expect(fake.opened).toEqual([`${ROOT}/a.md`]);
});

test("FOLDER-010: sub を閉じた状態で sub/deep.md のタブを選ぶと、sub の行が開いて deep.md の行が強調され、見える位置に出る", async ({
  page,
}) => {
  // sub の前にフォルダを並べ、sub の中の行が一覧の最初の画面の外になるようにする。
  const before = fillers("d", 60, "folder");
  await openFolder(
    page,
    {
      [ROOT]: [...before, folder("sub"), file("a.md")],
      [`${ROOT}/sub`]: [file("deep.md")],
    },
    [
      { name: "a.md", path: `${ROOT}/a.md`, content: "エーの本文\n" },
      { name: "deep.md", path: `${ROOT}/sub/deep.md`, content: "ディープの本文\n" },
    ],
    0,
  );
  await expect(editor(page)).toContainText("エーの本文");

  await tab(page, "deep.md").click();

  await expect(editor(page)).toContainText("ディープの本文");
  await expect(row(page, "sub")).toHaveAttribute("aria-expanded", "true");
  await expect(row(page, "deep.md")).toHaveAttribute("aria-selected", "true");
  await expect(row(page, "deep.md")).toHaveCSS("background-color", HIGHLIGHT);
  await expect(row(page, "deep.md")).toBeInViewport();
});

test("FOLDER-012: ファイルだけを開いた文書のウィンドウにはサイドバーが出ない", async ({ page }) => {
  const tabsOnly = new FakeTabs([{ name: "a.md", content: "エーの本文\n" }]);
  await tabsOnly.attach(page);
  await page.goto("/");
  await expect(editor(page)).toContainText("エーの本文");

  await expect(page.getByRole("tree")).toHaveCount(0);
  await expect(page.getByRole("separator")).toHaveCount(0);
  expect(await left(tabBar(page))).toBeCloseTo(0, 0);
});

test("FOLDER-013: 開始ウィンドウの「ファイルを開く」の右に「フォルダを開く」のボタンが出て、押すとフォルダを選ぶ画面を本体に頼む", async ({
  page,
}) => {
  await mockIpc(
    page,
    {
      connection_info: () => ({
        port: 39217,
        token: "0".repeat(64),
        url: "http://127.0.0.1:39217/mcp",
        command: "c",
        eventsCommand: "e",
        status: { state: "listening", port: 39217 },
        statusMessage: "待ち受け中（127.0.0.1:39217）",
        saveError: null,
      }),
      open_folder_dialog: () => null,
    },
    { label: "main" },
  );
  await page.goto("/");
  const openFile = page.getByRole("button", { name: "ファイルを開く", exact: true });
  const openFolderButton = page.getByRole("button", { name: "フォルダを開く", exact: true });
  await expect(openFile).toBeVisible();
  await expect(openFolderButton).toBeVisible();
  const [a, b] = [await openFile.boundingBox(), await openFolderButton.boundingBox()];
  expect(b!.x).toBeGreaterThan(a!.x + a!.width - 1);
  expect(Math.abs(b!.y - a!.y)).toBeLessThan(2);

  await openFolderButton.click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as unknown as { __IPC_CALLS__: { cmd: string }[] }).__IPC_CALLS__.filter(
            (c) => c.cmd === "open_folder_dialog",
          ).length,
      ),
    )
    .toBe(1);
});

test("FOLDER-014: タブが 0 個のフォルダのウィンドウでは、下端の欄に文字コードの要素が出ず、Cmd+S を押しても保存を頼まない", async ({
  page,
}) => {
  await openFolder(page);
  await expect(page.getByText(PLACEHOLDER)).toBeVisible();

  await expect(page.getByRole("button", { name: /^文字コード/ })).toHaveCount(0);
  await expect(page.getByText(/UTF-8/)).toHaveCount(0);
  await page.keyboard.press("Meta+s");
  const saves = await page.evaluate(
    () =>
      (window as unknown as { __IPC_CALLS__: { cmd: string }[] }).__IPC_CALLS__.filter((c) =>
        c.cmd.startsWith("document_save"),
      ).length,
  );
  expect(saves).toBe(0);
  await expect(tabs(page)).toHaveCount(0);
});

test("FOLDER-015: notes の外の /tmp/x/out.md のタブを選んでいるとき、サイドバーのどの行も強調されない", async ({
  page,
}) => {
  await openFolder(page, { [ROOT]: NOTES }, [
    { name: "out.md", path: "/tmp/x/out.md", content: "外の本文\n" },
  ]);
  await expect(editor(page)).toContainText("外の本文");
  await expect(tab(page, "out.md")).toHaveAttribute("aria-selected", "true");

  await expect(rows(page)).toHaveCount(4);
  for (const name of ["sub", "a.md", "b.txt", "c.json"]) {
    await expect(row(page, name)).toHaveAttribute("aria-selected", "false");
    await expect(row(page, name)).not.toHaveCSS("background-color", HIGHLIGHT);
  }
});

test("FOLDER-017: sub を開くと sub2 が aria-level 2・aria-expanded false で 16px 深く出て、行は 24px。ツールチップは絶対パスで、長い名前は … で切れる", async ({
  page,
}) => {
  const long = `${"x".repeat(77)}.md`;
  await openFolder(page, {
    [ROOT]: [folder("sub"), file("a.md"), file(long)],
    [`${ROOT}/sub`]: [folder("sub2")],
    [`${ROOT}/sub/sub2`]: [file("deep.md")],
  });

  await row(page, "sub").click();
  const sub = row(page, "sub");
  const sub2 = row(page, "sub2");
  await expect(sub2).toBeVisible();
  await expect(sub).toHaveAttribute("aria-level", "1");
  await expect(sub2).toHaveAttribute("aria-level", "2");
  await expect(sub2).toHaveAttribute("aria-expanded", "false");
  await expect(sub).toHaveAttribute("aria-expanded", "true");
  const nameLeft = (r: Locator, name: string) => left(r.getByText(name, { exact: true }));
  expect((await nameLeft(sub2, "sub2")) - (await nameLeft(sub, "sub"))).toBeCloseTo(16, 0);
  // ファイルの行も三角の幅だけ空けるので、同じ深さのフォルダの行と名前の左端がそろう。
  expect(await nameLeft(row(page, "a.md"), "a.md")).toBeCloseTo(await nameLeft(sub, "sub"), 0);
  // 開いたフォルダのすぐ下の階層は左端から 8px。
  const subBox = await sub.boundingBox();
  const twisty = await sub.getByText("▾").boundingBox();
  expect(twisty!.x - subBox!.x).toBeCloseTo(8, 0);
  expect(subBox!.height).toBeCloseTo(24, 0);
  await expect(sub.getByText("▾")).toBeVisible();
  await expect(sub2.getByText("▸")).toBeVisible();

  await expect(row(page, "a.md")).toHaveAttribute("title", `${ROOT}/a.md`);
  const longName = row(page, long).getByText(long, { exact: true });
  await expect(longName).toHaveCSS("text-overflow", "ellipsis");
  expect(await longName.evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
});

test("FOLDER-018: 10,000 個のファイルのある many の行を押すと、1 秒以内に子の行が出て、描かれている行は見えている行の数ほどにとどまる @heavy", async ({
  page,
}) => {
  const children = fillers("file-", 10_000);
  await openFolder(page, { [ROOT]: [folder("many"), file("a.md")], [`${ROOT}/many`]: children });

  const started = Date.now();
  await row(page, "many").click();
  await expect(row(page, "file-001")).toBeVisible({ timeout: 1000 });
  expect(Date.now() - started).toBeLessThan(1000);

  // 見えている行は高さ 800px に 24px の行なので 34 行ほど。前後に少し余分に描いても 10,000 には遠い。
  const drawn = await rows(page).count();
  expect(drawn).toBeGreaterThan(10);
  expect(drawn).toBeLessThan(200);
  await expect(row(page, "file-10000")).toHaveCount(0);
});

test("FOLDER-020: 読む権限のない locked の行を開くと、子の行の代わりに灰色の「開けません」が 1 行出る（treeitem ではない）", async ({
  page,
}) => {
  await openFolder(page, {
    [ROOT]: [folder("locked"), file("a.md")],
    [`${ROOT}/locked`]: { notFound: false, message: "Permission denied (os error 13)" },
  });

  await row(page, "locked").click();

  const message = tree(page).getByText("開けません", { exact: true });
  await expect(message).toHaveCount(1);
  await expect(message).toBeVisible();
  await expect(rows(page)).toHaveCount(2);
  await expect(rows(page).filter({ hasText: "開けません" })).toHaveCount(0);
  const [color, opacity] = await message.evaluate((el) => [
    getComputedStyle(el).color,
    Number(getComputedStyle(el).opacity),
  ]);
  // 色は不透明度付き（薄い文字の色 rgba(60, 60, 67, 0.6) など）のこともある。
  const [r, g, b, alpha = 1] = (color.match(/[\d.]+/g) ?? []).map(Number);
  const translucent = opacity < 1 || alpha < 1;
  const gray = Math.max(r, g, b) - Math.min(r, g, b) < 24 && (translucent || (r > 60 && r < 200));
  expect(gray, `${color} / ${opacity}`).toBe(true);
});

test("FOLDER-021: notes がなくなると「フォルダが見つかりません」が出て a.md のタブは残り、作り直すと一覧が中のフォルダを閉じて出し直される", async ({
  page,
}) => {
  const fake = await openFolder(page, { [ROOT]: NOTES, [`${ROOT}/sub`]: [file("s.md")] }, [
    { name: "a.md", path: `${ROOT}/a.md`, content: "エーの本文\n" },
  ]);
  await row(page, "sub").click();
  await expect(row(page, "s.md")).toBeVisible();

  fake.set(ROOT, null);
  fake.set(`${ROOT}/sub`, null);
  await fake.changed(ROOT);
  await expect(page.getByText("フォルダが見つかりません")).toBeVisible();
  await expect(rows(page)).toHaveCount(0);
  await expect(tab(page, "a.md")).toHaveAttribute("aria-selected", "true");
  await expect(editor(page)).toContainText("エーの本文");

  fake.set(ROOT, NOTES);
  fake.set(`${ROOT}/sub`, [file("s.md")]);
  await fake.changed(ROOT);
  await expect(page.getByText("フォルダが見つかりません")).toHaveCount(0);
  await expect(rows(page)).toHaveCount(4);
  await expect(row(page, "sub")).toHaveAttribute("aria-expanded", "false");
  await expect(tab(page, "a.md")).toBeVisible();
});

test("FOLDER-022: a.md が消えると、サイドバーから a.md の行が消え、a.md のタブは残る", async ({
  page,
}) => {
  const fake = await openFolder(page, { [ROOT]: NOTES }, [
    { name: "a.md", path: `${ROOT}/a.md`, content: "エーの本文\n" },
  ]);
  await expect(row(page, "a.md")).toHaveAttribute("aria-selected", "true");

  fake.set(ROOT, [folder("sub"), file("b.txt"), file("c.json")]);
  await fake.changed(ROOT);
  // 本体はファイルがなくなったことを保存の状態で知らせる（docs/spec/files.md の「ファイルがなくなったとき」）。
  await emitEvent(page, "document-save-status", {
    dirty: false,
    error: null,
    missing: true,
    invalidEncoding: null,
    externalChange: false,
  });

  await expect(row(page, "a.md")).toHaveCount(0);
  await expect(rows(page)).toHaveCount(3);
  await expect(tab(page, "a.md")).toHaveAttribute("aria-selected", "true");
  await expect(editor(page)).toContainText("エーの本文");
  await expect(page.getByText("ファイルが見つかりません")).toBeVisible();
});

test("FOLDER-023: sub を閉じている間に sub/late.md ができても、sub の行を開くと late.md の行が出る", async ({
  page,
}) => {
  const fake = await openFolder(page, { [ROOT]: NOTES, [`${ROOT}/sub`]: [] });
  await row(page, "sub").click();
  await expect(row(page, "sub")).toHaveAttribute("aria-expanded", "true");
  await row(page, "sub").click();
  await expect(row(page, "sub")).toHaveAttribute("aria-expanded", "false");
  // 閉じたら監視をやめる（見えている開いたフォルダに sub がない）。
  await expect.poll(() => fake.watched.at(-1)).toEqual([]);

  fake.set(`${ROOT}/sub`, [file("late.md")]);
  await row(page, "sub").click();

  await expect(row(page, "late.md")).toBeVisible();
});

test("FOLDER-026: サイドバーの幅を 300px にしたウィンドウを閉じて同じフォルダを開き直すと、幅は 240px になる", async ({
  page,
}) => {
  await openFolder(page);
  await dragSeparatorTo(page, 300);
  await expect(separator(page)).toHaveAttribute("aria-valuenow", "300");

  // 同じフォルダのウィンドウを開き直す（ページを読み込み直す）。
  await page.reload();
  await expect(tree(page)).toBeVisible();

  await expect(separator(page)).toHaveAttribute("aria-valuenow", "240");
  expect(await left(tabBar(page))).toBeCloseTo(240, 0);
});

// ---- 名称変更のあとの一覧（docs/spec/files.md の FILE-183） ----
// メニューの「名称変更…」は本体が送る `menu-rename`、枠の「名称変更」は `document_rename` に読み替える。名前を変えた本体は、
// タブの並び（`document-tabs`）を新しい名前・パスにし、開いたフォルダの監視で `folder-changed` を送る（ここではそれを模す）。
// ウィンドウの題名（`b.md — notes`）は本体が決めるので crates/with-editor-core/tests/acceptance/relocate.rs で確かめる。

test("FILE-183: サイドバーから開いた a.md を「名称変更…」で b.md にすると、一覧から a.md の行が消えて b.md の行が出て、b.md の行が今の文書の行として強調される", async ({
  page,
}) => {
  const tabsFake = new FakeTabs([]);
  const fake = new FakeFolder(tabsFake, ROOT, "notes", { [ROOT]: NOTES });
  const renamed: { documentId: string; name: string }[] = [];
  await page.exposeFunction(
    "__renameDocument",
    async ({ documentId, name }: { documentId: string; name: string }) => {
      renamed.push({ documentId, name });
      await tabsFake.rename(documentId, name, `${ROOT}/${name}`);
      fake.set(ROOT, [folder("sub"), file("b.md"), file("b.txt"), file("c.json")]);
      await fake.changed(ROOT);
      return null;
    },
  );
  await fake.attach(page, {
    document_rename: (args) =>
      (
        window as unknown as { __renameDocument: (a: unknown) => Promise<string | null> }
      ).__renameDocument(args),
  });
  await page.goto("/");
  await expect(tree(page)).toBeVisible();
  await row(page, "a.md").click();
  await expect(tab(page, "a.md")).toHaveAttribute("aria-selected", "true");
  await expect(row(page, "a.md")).toHaveAttribute("aria-selected", "true");
  const id = tabsFake.selected();

  await emitEvent(page, "menu-rename", { documentId: id });
  const dialog = page.getByRole("dialog", { name: "名称変更" });
  await expect(dialog).toBeVisible();
  await dialog.getByRole("textbox", { name: "名前" }).fill("b.md");
  await dialog.getByRole("textbox", { name: "名前" }).press("Enter");

  await expect(dialog).toHaveCount(0);
  expect(renamed).toEqual([{ documentId: id, name: "b.md" }]);
  await expect(row(page, "a.md")).toHaveCount(0);
  await expect(row(page, "b.md")).toHaveAttribute("aria-selected", "true");
  await expect(row(page, "b.md")).toHaveCSS("background-color", HIGHLIGHT);
  await expect(row(page, "b.txt")).toHaveAttribute("aria-selected", "false");
  await expect(tab(page, "b.md")).toHaveAttribute("aria-selected", "true");
});
