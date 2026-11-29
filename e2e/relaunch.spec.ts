import { expect, type Locator, type Page, test } from "@playwright/test";
import { FakeFolder, file, folder } from "./support/fake-folder";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent, type IpcHandlers } from "./support/mock-ipc";
import { waitForEditorSettled } from "./support/editor-scroll";

// ウィンドウの復元（docs/spec/app.md の「ウィンドウの復元」）の画面の側の受け入れテスト。
// 画面を Vite で起動し（入口は本番と同じ `/`、ラベル `window-1`）、本体は e2e/support/fake-tabs.ts（タブ）と
// e2e/support/fake-folder.ts（フォルダ）で模す。
// - 「起動し直して開き直したウィンドウ」: 本体が `window_restore_state` で、記録から戻す表示の状態（タブごとの
//   カーソル・スクロール・出し方、右の欄、サイドバーの幅と開いた行）を返すウィンドウ
// - 「終了する」の前の記録: 画面が本体に知らせる表示の状態（`window_session_state`。window.__IPC_CALLS__ に残る）
// 記録のファイル・開き直すかどうか・開けないタブ・ウィンドウの位置は本体が決めるので
// crates/with-editor-core/tests/acceptance/relaunch.rs で、OS のウィンドウとシステム設定は docs/manual-tests/app.md で
// 確かめる。待ちは要素の状態で待ち、実時間では待たない。

interface TabRestore {
  documentId: string;
  cursorLine: number;
  cursorColumn: number;
  topLine: number;
  view: "editor" | "split" | "preview" | "table" | "text";
}

interface WindowRestore {
  tabs: TabRestore[];
  rightPane: "agentEdits" | "comments" | null;
  sidebarWidth: number | null;
  expanded: string[];
}

interface TabState {
  documentId: string;
  cursorLine?: number;
  cursorColumn?: number;
  topLine?: number;
  view?: string;
}

interface SessionState {
  tabs: TabState[];
  rightPane: string | null;
  sidebarWidth: number | null;
}

/** 本体が `window_restore_state` で `restore` を返す（開き直したウィンドウにする）コマンド。 */
function restoring(restore: WindowRestore | null): IpcHandlers {
  return {
    window_restore_state: new Function(
      `return () => (${JSON.stringify(restore)})`,
    )() as () => unknown,
  };
}

const editor = (page: Page): Locator => page.locator(".cm-content");
const preview = (page: Page): Locator =>
  page.getByRole("region", { name: "プレビュー", exact: true });
const grid = (page: Page): Locator => page.getByRole("grid");
const switcher = (page: Page, name: "エージェントの編集" | "コメント"): Locator =>
  page.getByRole("tab", { name, exact: true });

function tab(page: Page, name: string): Locator {
  return page
    .locator(".document-tab-bar")
    .getByRole("tab", { name: new RegExp(`^${name.replace(/\./g, "\\.")}( |$)`) });
}

/**
 * エディタの見えている範囲の一番上の行の内容（上端から収まっている最初の行）。行の内容は `行{n}` で一意なので、
 * 内容で何行目かが分かる。
 */
function topLineText(page: Page): Promise<string> {
  return page.evaluate(() => {
    const scroller = document.querySelector(".cm-scroller");
    if (!scroller) throw new Error("エディタが見つからない");
    const top = scroller.getBoundingClientRect().top;
    const line = Array.from(document.querySelectorAll(".cm-content .cm-line")).find(
      (el) => el.getBoundingClientRect().top >= top - 1,
    );
    return line?.textContent ?? "";
  });
}

/**
 * カーソルの位置を、人間がそこに `X` を打つことで確かめる（打った文字は正本に届く）。エディタにフォーカスを
 * 移しても選択範囲は変わらない。
 */
async function typeAtCursor(page: Page): Promise<void> {
  await editor(page).focus();
  await page.keyboard.type("X");
}

/** 画面が本体に知らせた表示の状態（`window_session_state`）の、最後のもの。 */
function lastSessionState(page: Page): Promise<SessionState | null> {
  return page.evaluate(() => {
    const calls = (
      window as unknown as { __IPC_CALLS__: { cmd: string; args: unknown }[] }
    ).__IPC_CALLS__.filter((c) => c.cmd === "window_session_state");
    const last = calls[calls.length - 1];
    return last === undefined ? null : (last.args as SessionState);
  });
}

async function lastTabState(page: Page, documentId: string): Promise<TabState | null> {
  const state = await lastSessionState(page);
  return state?.tabs.find((t) => t.documentId === documentId) ?? null;
}

/**
 * 打った文字で本体が a.md を未保存にし、その `document-tabs` が画面に届いたのを待つ（送りの途中でテストを終えない。#128）。
 */
async function expectSent(page: Page): Promise<void> {
  await expect(tab(page, "a.md")).toHaveAccessibleName(/未保存/);
}

/** 文書のウィンドウを開き、選んでいるタブが出るまで待つ。 */
async function openTabs(
  page: Page,
  files: FakeFile[],
  selected: number,
  restore: WindowRestore | null,
): Promise<FakeTabs> {
  const fake = new FakeTabs(files, selected);
  await fake.attach(page, restoring(restore));
  await page.goto("/");
  await expect(page.getByRole("tablist").first()).toBeVisible();
  await expect(editor(page).or(grid(page)).first()).toBeVisible();
  return fake;
}

const hundredLines = Array.from({ length: 100 }, (_, i) => `行${i + 1}`).join("\n") + "\n";

test("APP-076: 50 行目の 3 列目にカーソルを置き 40 行目を一番上にすると、その位置を本体に知らせる", async ({
  page,
}) => {
  await page.setViewportSize({ width: 960, height: 720 });
  const fake = await openTabs(page, [{ name: "a.md", content: hundredLines }], 0, null);
  const id = fake.ids()[0];
  await waitForEditorSettled(page);
  // 40 行目が一番上に来るまでスクロールする（行の高さの見積もりが変わったら書き直す）。
  await expect(async () => {
    await page.evaluate(() => {
      const scroller = document.querySelector(".cm-scroller")!;
      const line = document.querySelector(".cm-content .cm-line")!;
      const height = line.getBoundingClientRect().height;
      const lines = Array.from(document.querySelectorAll(".cm-content .cm-line"));
      const target = lines.find((el) => el.textContent === "行40");
      // 行の高さは小数なので、39 行目が少しも見えないよう切り上げる。
      scroller.scrollTop = target
        ? scroller.scrollTop +
          Math.ceil(target.getBoundingClientRect().top - scroller.getBoundingClientRect().top)
        : 39 * height;
    });
    await waitForEditorSettled(page);
    expect(await topLineText(page)).toBe("行40");
  }).toPass();
  // 50 行目を押して行の先頭に移り、右へ 2 文字（3 列目）。
  await editor(page)
    .locator(".cm-line", { hasText: /^行50$/ })
    .click();
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await waitForEditorSettled(page);
  expect(await topLineText(page)).toBe("行40");
  await expect
    .poll(async () => {
      const t = await lastTabState(page, id);
      return t && [t.cursorLine, t.cursorColumn, t.topLine];
    })
    .toEqual([50, 3, 40]);
});

test("APP-076: 開き直した a.md のカーソルは 50 行目の 3 列目にあり、40 行目がエディタの一番上にある", async ({
  page,
}) => {
  await page.setViewportSize({ width: 960, height: 720 });
  const fake = await openTabs(page, [{ name: "a.md", content: hundredLines }], 0, {
    tabs: [{ documentId: "doc-1", cursorLine: 50, cursorColumn: 3, topLine: 40, view: "editor" }],
    rightPane: null,
    sidebarWidth: null,
    expanded: [],
  });
  await expect(editor(page)).toContainText("行40");
  // 画面が開き直しを終えた（記録のカーソルとスクロールを当て、その位置を本体に知らせた）のを待つ。
  await expect
    .poll(async () => {
      const t = await lastTabState(page, "doc-1");
      return t && [t.cursorLine, t.cursorColumn, t.topLine];
    })
    .toEqual([50, 3, 40]);
  await waitForEditorSettled(page);
  await expect.poll(() => topLineText(page)).toBe("行40");
  await typeAtCursor(page);
  await expect.poll(() => fake.content(fake.ids()[0]).split("\n")[49]).toBe("行5X0");
  await expectSent(page);
});

test("APP-076: 終了のあとに a.md を 10 行に書き換えてから開き直すと、カーソルは 10 行目にある", async ({
  page,
}) => {
  const tenLines = Array.from({ length: 10 }, (_, i) => `行${i + 1}`).join("\n");
  const fake = await openTabs(page, [{ name: "a.md", content: tenLines }], 0, {
    tabs: [{ documentId: "doc-1", cursorLine: 50, cursorColumn: 3, topLine: 40, view: "editor" }],
    rightPane: null,
    sidebarWidth: null,
    expanded: [],
  });
  await expect(editor(page)).toContainText("行1");
  // 画面が開き直しを終えた（10 行目に切り詰めたカーソルを当て、本体に知らせた）のを待つ。
  await expect.poll(async () => (await lastTabState(page, "doc-1"))?.cursorLine).toBe(10);
  await typeAtCursor(page);
  await expect
    .poll(() => {
      const lines = fake.content(fake.ids()[0]).split("\n");
      return {
        count: lines.length,
        line10: lines[9].includes("X"),
        others: lines.slice(0, 9).join(""),
      };
    })
    .toEqual({ count: 10, line10: true, others: "行1行2行3行4行5行6行7行8行9" });
  await expectSent(page);
});

test("APP-081: a.md を「エディタとプレビュー」、t.csv を「テキストで表示」、右の欄を「コメント」にすると、本体に知らせる", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: "# 見出し\n" },
      { name: "t.csv", content: "名前,数\nりんご,3\n" },
    ],
    0,
    null,
  );
  const [docA, docT] = fake.ids();
  await emitEvent(page, "menu-preview-split", null);
  await expect(preview(page)).toBeVisible();
  await tab(page, "t.csv").click();
  await expect(grid(page)).toBeVisible();
  await emitEvent(page, "menu-view-text", null);
  await expect(grid(page)).toBeHidden();
  await emitEvent(page, "menu-comments", null);
  await expect(switcher(page, "コメント")).toHaveAttribute("aria-selected", "true");
  await expect.poll(async () => (await lastTabState(page, docA))?.view).toBe("split");
  await expect.poll(async () => (await lastTabState(page, docT))?.view).toBe("text");
  await expect.poll(async () => (await lastSessionState(page))?.rightPane).toBe("comments");
});

test("APP-081: 開き直すと、a.md のタブはプレビューを横に出し、t.csv のタブはテキストで表示し、右の欄に「コメント」が出ている", async ({
  page,
}) => {
  await openTabs(
    page,
    [
      { name: "a.md", content: "# 見出し\n" },
      { name: "t.csv", content: "名前,数\nりんご,3\n" },
    ],
    0,
    {
      tabs: [
        { documentId: "doc-1", cursorLine: 1, cursorColumn: 1, topLine: 1, view: "split" },
        { documentId: "doc-2", cursorLine: 1, cursorColumn: 1, topLine: 1, view: "text" },
      ],
      rightPane: "comments",
      sidebarWidth: null,
      expanded: [],
    },
  );
  await expect(preview(page)).toBeVisible();
  await expect(editor(page)).toContainText("# 見出し");
  await expect(switcher(page, "コメント")).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("tabpanel", { name: "コメント", exact: true })).toBeVisible();

  await tab(page, "t.csv").click();
  await expect(editor(page)).toContainText("名前,数");
  await expect(grid(page)).toBeHidden();
  await expect(switcher(page, "コメント")).toHaveAttribute("aria-selected", "true");
});

// ---------------------------------------------------------------------------------------------
// フォルダのウィンドウ（FOLDER-029）

const ROOT = "/Users/u/notes";
const HIGHLIGHT = "rgba(37, 99, 235, 0.15)";
const PLACEHOLDER = "サイドバーからファイルを選んでください";
const DEEP: FakeFile = { name: "deep.md", path: `${ROOT}/sub/deep.md`, content: "深い\n" };

async function openFolder(
  page: Page,
  files: FakeFile[],
  restore: WindowRestore | null,
): Promise<FakeFolder> {
  await page.setViewportSize({ width: 1200, height: 800 });
  const tabs = new FakeTabs(files, files.length - 1);
  const fake = new FakeFolder(tabs, ROOT, "notes", {
    [ROOT]: [folder("sub"), file("a.md")],
    [`${ROOT}/sub`]: [file("deep.md")],
  });
  await fake.attach(page, restoring(restore));
  await page.goto("/");
  await expect(tree(page)).toBeVisible();
  return fake;
}

const tree = (page: Page): Locator => page.getByRole("tree", { name: "notes" });
const separator = (page: Page): Locator => page.getByRole("separator");
function row(page: Page, name: string): Locator {
  return tree(page)
    .getByRole("treeitem")
    .filter({ has: page.getByText(name, { exact: true }) });
}

test("FOLDER-029: サイドバーの幅を 300px にすると、本体に知らせる", async ({ page }) => {
  await openFolder(page, [], null);
  const box = await separator(page).boundingBox();
  if (!box) throw new Error("境目が見えない");
  const y = box.y + box.height / 2;
  const startX = box.x + box.width / 2;
  await page.mouse.move(startX, y);
  await page.mouse.down();
  for (const step of [0.25, 0.5, 0.75, 1]) {
    await page.mouse.move(startX + (300 - startX) * step, y);
  }
  await page.mouse.up();
  await expect(separator(page)).toHaveAttribute("aria-valuenow", "300");
  await expect.poll(async () => (await lastSessionState(page))?.sidebarWidth).toBe(300);
});

test("FOLDER-029: 開き直した notes のフォルダのウィンドウは、サイドバーの幅が 300px で sub の行が開いて deep.md の行が強調され、deep.md のタブが選ばれている", async ({
  page,
}) => {
  await openFolder(page, [DEEP], {
    tabs: [{ documentId: "doc-1", cursorLine: 1, cursorColumn: 1, topLine: 1, view: "editor" }],
    rightPane: null,
    sidebarWidth: 300,
    expanded: [`${ROOT}/sub`],
  });
  await expect(separator(page)).toHaveAttribute("aria-valuenow", "300");
  await expect(row(page, "sub")).toHaveAttribute("aria-expanded", "true");
  await expect(row(page, "deep.md")).toHaveCSS("background-color", HIGHLIGHT);
  await expect(tab(page, "deep.md")).toHaveAttribute("aria-selected", "true");
  await expect(editor(page)).toContainText("深い");
});

test("FOLDER-029: タブが 0 個のフォルダのウィンドウも、タブ 0 個のまま幅と開いた行を戻して開く", async ({
  page,
}) => {
  await openFolder(page, [], {
    tabs: [],
    rightPane: null,
    sidebarWidth: 300,
    expanded: [`${ROOT}/sub`],
  });
  await expect(separator(page)).toHaveAttribute("aria-valuenow", "300");
  await expect(row(page, "sub")).toHaveAttribute("aria-expanded", "true");
  await expect(row(page, "deep.md")).toBeVisible();
  await expect(page.locator(".document-tab-bar").getByRole("tab")).toHaveCount(0);
  await expect(page.getByText(PLACEHOLDER)).toBeVisible();
});
