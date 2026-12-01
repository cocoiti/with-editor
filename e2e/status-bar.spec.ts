import { expect, type Locator, type Page, test } from "@playwright/test";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent } from "./support/mock-ipc";
import { agentColor, resetAgentColors } from "./support/fake-agent-colors";

// 本体の色の割り当ては起動ごと。テストごとに起動し直したことにする。
test.beforeEach(() => resetAgentColors());

// 文書のウィンドウの下端の欄（docs/spec/app.md の「ウィンドウ」）の、行と列・改行コードの要素の受け入れテスト
// （APP-089〜APP-095）。文字コードの要素（APP-070）は e2e/files.spec.ts で確かめる。
// 画面を Vite で起動し（入口は本番と同じ `/`、ラベル `window-1`）、本体（タブの並び・文書ごとの正本と同期）は
// e2e/support/fake-tabs.ts で模す。本体が読んだファイルの文字コード・BOM・改行コードは、つないだとき
// （`document_sync_connect`）に画面に渡すものとする。エージェントの `insert_text` は正本を直に書き換えることに読み替える。
// メニューの「表で表示」「テキストで表示」「プレビューだけを表示」は、本体が送るイベント `menu-view-table`・
// `menu-view-text`・`menu-preview-only` で模す。待ちは要素の状態で待ち、実時間では待たない。

test.use({ viewport: { width: 1000, height: 700 } });

const statusBar = (page: Page): Locator => page.locator(".document-status");
const editor = (page: Page): Locator => page.locator(".cm-content");
const grid = (page: Page): Locator => page.getByRole("grid");
const encodingButton = (page: Page, display: string): Locator =>
  page.getByRole("button", {
    name: `文字コード: ${display}。押すと文字コードを指定して開き直せます`,
    exact: true,
  });
const exactText = (page: Page, text: string): Locator =>
  statusBar(page).getByText(text, { exact: true });
/** 下端の欄の行と列の要素（`行` で始まるもの）。 */
const lineColumn = (page: Page): Locator => statusBar(page).getByText(/^行 \d+、列 \d+/);

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function tab(page: Page, name: string): Locator {
  return page
    .locator(".document-tab-bar")
    .getByRole("tab", { name: new RegExp(`^${escapeRegExp(name)}( |$)`) });
}

/** 文書のウィンドウを開き、下端の欄が出るまで待つ。 */
async function openTabs(
  page: Page,
  files: FakeFile[],
  selected?: number,
  before?: (fake: FakeTabs) => void,
): Promise<FakeTabs> {
  const fake = new FakeTabs(files, selected);
  before?.(fake);
  await fake.attach(page);
  await page.goto("/");
  await expect(page.getByRole("tablist").first()).toBeVisible();
  await expect(statusBar(page)).toBeVisible();
  return fake;
}

/** 文書の `line` 行目（1 から）を押し、行末（`end`）か行頭にカーソルを置く。 */
async function placeCursor(page: Page, line: number, at: "Home" | "End"): Promise<void> {
  await editor(page)
    .locator(".cm-line")
    .nth(line - 1)
    .click();
  await page.keyboard.press(at);
}

/** 要素も祖先も、ボタンでも `role="status"` でもない。 */
async function expectPlainText(locator: Locator): Promise<void> {
  const roles = await locator.evaluate((el) => {
    const found: string[] = [];
    for (let e: Element | null = el; e; e = e.parentElement) {
      if (e.tagName === "BUTTON") found.push("button");
      const role = e.getAttribute("role");
      if (role === "button" || role === "status") found.push(role);
      if (e.getAttribute("aria-live")) found.push(`aria-live=${e.getAttribute("aria-live")}`);
    }
    return found;
  });
  expect(roles).toEqual([]);
}

/** 文字が切られずに出ている（幅を縮めていない・ウィンドウの中に収まっている）。 */
async function expectNotClipped(page: Page, locator: Locator): Promise<void> {
  await expect(locator).toBeVisible();
  const clipped = await locator.evaluate((el) => el.scrollWidth > el.clientWidth + 1);
  expect(clipped).toBe(false);
  const box = (await locator.boundingBox())!;
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width).toBeLessThanOrEqual(page.viewportSize()!.width + 0.5);
}

test("APP-089: 一\\n二三\\n の a.md で 2 行目の 三 の後ろにカーソルを置くと、下端の欄に左から 行 2、列 3・LF・UTF-8 が出て、行と列と改行コードはボタンでも status でもない。3 行目に動かすと 行 3、列 1 になる", async ({
  page,
}) => {
  await openTabs(page, [{ name: "a.md", content: "一\n二三\n" }]);
  await expect(editor(page)).toContainText("二三");

  await placeCursor(page, 2, "End");

  const position = exactText(page, "行 2、列 3");
  const lineEnding = exactText(page, "LF");
  const encoding = encodingButton(page, "UTF-8");
  await expect(position).toBeVisible();
  await expect(lineEnding).toBeVisible();
  await expect(encoding).toHaveText("UTF-8");
  const [p, l, e] = await Promise.all(
    [position, lineEnding, encoding].map(async (x) => (await x.boundingBox())!),
  );
  expect(p.x + p.width).toBeLessThanOrEqual(l.x);
  expect(l.x + l.width).toBeLessThanOrEqual(e.x);
  await expectPlainText(position);
  await expectPlainText(lineEnding);
  await expect(page.getByRole("button", { name: /行 2、列 3/ })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "LF", exact: true })).toHaveCount(0);
  await expect(page.getByRole("status").filter({ hasText: /行 2、列 3|^LF$/ })).toHaveCount(0);

  await page.keyboard.press("ControlOrMeta+End");

  await expect(exactText(page, "行 3、列 1")).toBeVisible();
  await expect(exactText(page, "行 2、列 3")).toHaveCount(0);
});

test("APP-090: CRLF で BOM 付きの crlf.md では下端の欄に CRLF と UTF-8（BOM 付き）が出て、改行のない n.txt のタブに切り替えると LF と UTF-8 になる", async ({
  page,
}) => {
  await openTabs(
    page,
    [
      { name: "crlf.md", content: "a\nb\n", encoding: "UTF-8", bom: true, lineEnding: "CRLF" },
      { name: "n.txt", content: "abc", encoding: "UTF-8", bom: false, lineEnding: "LF" },
    ],
    0,
  );
  await expect(editor(page)).toContainText("a");

  await expect(exactText(page, "CRLF")).toBeVisible();
  await expect(encodingButton(page, "UTF-8（BOM 付き）")).toHaveText("UTF-8（BOM 付き）");
  await expect(exactText(page, "LF")).toHaveCount(0);

  await tab(page, "n.txt").click();

  await expect(editor(page)).toContainText("abc");
  await expect(exactText(page, "LF")).toBeVisible();
  await expect(encodingButton(page, "UTF-8")).toHaveText("UTF-8");
  await expect(exactText(page, "CRLF")).toHaveCount(0);
  await expect(encodingButton(page, "UTF-8（BOM 付き）")).toHaveCount(0);
});

test("APP-091: あいう\\nえお の a.txt を Cmd+A で全体を選ぶと 行 2、列 3（6 文字を選択）が出て、\\t😀x の t.txt の末尾では 行 1、列 4 が出る", async ({
  page,
}) => {
  await openTabs(
    page,
    [
      { name: "a.txt", content: "あいう\nえお" },
      { name: "t.txt", content: "\t😀x" },
    ],
    0,
  );
  await expect(editor(page)).toContainText("えお");
  await editor(page).click();

  await page.keyboard.press("ControlOrMeta+a");

  await expect(exactText(page, "行 2、列 3（6 文字を選択）")).toBeVisible();

  await tab(page, "t.txt").click();
  await expect(editor(page)).toContainText("😀x");
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");

  await expect(exactText(page, "行 1、列 4")).toBeVisible();
});

test("APP-092: カーソルが 5 行目の行頭にあるときにエージェントが先頭に 3 行を挿入すると、下端の欄が 行 5、列 1 から 行 8、列 1 になる", async ({
  page,
}) => {
  const fake = await openTabs(page, [
    { name: "a.md", content: "一行目\n二行目\n三行目\n四行目\n五行目\n六行目\n" },
  ]);
  await expect(editor(page)).toContainText("五行目");
  await editor(page).locator(".cm-line", { hasText: "五行目" }).click();
  await page.keyboard.press("Home");
  await expect(exactText(page, "行 5、列 1")).toBeVisible();

  fake.agentInsert(fake.ids()[0], "挿入1\n挿入2\n挿入3\n", 0);

  await expect(editor(page)).toContainText("挿入3");
  await expect(exactText(page, "行 8、列 1")).toBeVisible();
  await expect(exactText(page, "行 5、列 1")).toHaveCount(0);
});

test.describe("幅 600px のウィンドウ", () => {
  test.use({ viewport: { width: 600, height: 500 } });

  test("APP-093: 接続中のエージェントが 10 個で名前の並びが入りきらないとき、名前の並びが右端で … で切られ、行 1、列 1・LF・UTF-8 は切られずに出る", async ({
    page,
  }) => {
    const sessions = Array.from({ length: 10 }, (_, i) => ({
      sessionId: `s${i + 1}`,
      name: `agent-name-${i + 1}`,
      color: agentColor(`agent-name-${i + 1}`),
      startedAt: `2026-11-28T00:${String(i + 1).padStart(2, "0")}:00.000Z`,
    }));
    await openTabs(page, [{ name: "a.md", content: "abc\n" }], 0, (fake) => {
      fake.doc(fake.ids()[0]).snapshot = { sessions, edits: [] };
    });
    await expect(editor(page)).toContainText("abc");
    await expect(statusBar(page).getByText("agent-name-1", { exact: true })).toBeAttached();

    // 名前の並びは右端で切られ、`…` が出る（text-overflow: ellipsis で、中身が幅を超えている）。
    const presence = statusBar(page).locator(".agent-presence");
    const truncated = await presence.evaluate((root) => {
      for (const e of [root, ...Array.from(root.querySelectorAll("*"))]) {
        const style = getComputedStyle(e);
        if (style.textOverflow === "ellipsis" && e.scrollWidth > e.clientWidth) return true;
      }
      return false;
    });
    expect(truncated).toBe(true);
    // 最後の名前は見えるところにない（右端で切られている）。
    const last = statusBar(page).getByText("agent-name-10", { exact: true });
    const presenceBox = (await presence.boundingBox())!;
    const lastBox = await last.boundingBox();
    if (lastBox) expect(lastBox.x).toBeGreaterThanOrEqual(presenceBox.x + presenceBox.width - 1);

    await expectNotClipped(page, exactText(page, "行 1、列 1"));
    await expectNotClipped(page, exactText(page, "LF"));
    await expectNotClipped(page, encodingButton(page, "UTF-8"));
    // 右側の要素は名前の並びの右にある。
    const position = (await exactText(page, "行 1、列 1").boundingBox())!;
    expect(presenceBox.x + presenceBox.width).toBeLessThanOrEqual(position.x + 0.5);
  });
});

test("APP-094: 表で表示した t.csv で B2 を選ぶと セル B2・LF・UTF-8 が出て、A1 を押すと セル A1 になり、テキストで表示に切り替えると 行と列の形に戻る", async ({
  page,
}) => {
  await openTabs(page, [{ name: "t.csv", content: "a,b\n1,2\n" }]);
  await expect(grid(page)).toBeVisible();
  const cell = (addr: string) =>
    grid(page).getByRole("gridcell", { name: new RegExp(`^${escapeRegExp(addr)}( |$)`) });

  await cell("B2").click();

  await expect(exactText(page, "セル B2")).toBeVisible();
  await expect(exactText(page, "LF")).toBeVisible();
  await expect(encodingButton(page, "UTF-8")).toHaveText("UTF-8");
  await expect(lineColumn(page)).toHaveCount(0);

  await cell("A1").click();

  await expect(exactText(page, "セル A1")).toBeVisible();
  await expect(exactText(page, "セル B2")).toHaveCount(0);

  await emitEvent(page, "menu-view-text", null);

  await expect(editor(page)).toContainText("a,b");
  await expect(lineColumn(page)).toHaveCount(1);
  await expect(lineColumn(page)).toHaveText(/^行 \d+、列 \d+$/);
  await expect(statusBar(page).getByText(/^セル /)).toHaveCount(0);
});

test("APP-095: # 見出し\\n の a.md を「プレビューだけを表示」にすると、下端の欄に LF と UTF-8 が出て行と列の要素は出ず、「エディタだけ」に戻すとまた出る", async ({
  page,
}) => {
  await openTabs(page, [{ name: "a.md", content: "# 見出し\n" }]);
  await expect(editor(page)).toContainText("見出し");
  await expect(lineColumn(page)).toHaveCount(1);
  const preview = page.getByRole("region", { name: "プレビュー", exact: true });

  await emitEvent(page, "menu-preview-only", null);

  await expect(preview).toBeVisible();
  await expect(page.locator(".cm-editor")).toBeHidden();
  await expect(exactText(page, "LF")).toBeVisible();
  await expect(encodingButton(page, "UTF-8")).toHaveText("UTF-8");
  await expect(statusBar(page).getByText(/^行/)).toHaveCount(0);

  // もう一度選ぶと「エディタだけ」に戻る（docs/spec/preview.md の「配置と切り替え」）。
  await emitEvent(page, "menu-preview-only", null);

  await expect(page.locator(".cm-editor")).toBeVisible();
  await expect(preview).toBeHidden();
  await expect(lineColumn(page)).toHaveCount(1);
  await expect(lineColumn(page)).toBeVisible();
});
