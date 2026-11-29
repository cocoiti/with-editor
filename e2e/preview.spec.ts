import { expect, type Locator, type Page, test } from "@playwright/test";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent } from "./support/mock-ipc";

// Markdown のプレビュー（docs/spec/preview.md）の画面の側の受け入れテスト。
// 画面を Vite で起動し（入口は本番と同じ `/`、ラベル `window-1`）、本体（タブの並び・文書ごとの正本と同期）は
// e2e/support/fake-tabs.ts で模す。エージェントの `insert_text` は正本を直に書き換えることに読み替え、
// 「成功の結果が返ってから」は書き換えを画面に送り終えたときとする。
// メニューの「表示」の「プレビューを横に表示」（Cmd+Shift+V）「プレビューだけを表示」は、本体がウィンドウに送る
// イベント `menu-preview-split`・`menu-preview-only` で模す。メニューのチェックと押せるかは、画面が本体に知らせる
// `document_preview_mode` の `mode`（`editor`・`split`・`only`、Markdown でないときは null）で確かめる。
// OS のメニューの並び・ショートカットの表示と macOS の外観の切り替え（PREVIEW-014）は docs/manual-tests/preview.md。
// 「別の場所に保存」で拡張子が変わったことは、本体がタブの名前とパスを変えて `document-tabs` を送ることに読み替える。
// 待ちは要素の状態で待ち、実時間では待たない（「0.5 秒以内」はページの時計を止め、0.5 秒だけ進めて確かめる）。

const WIDTH = 1000;
const HEIGHT = 700;
test.use({ viewport: { width: WIDTH, height: HEIGHT } });

const LINK_BLUE = "rgb(37, 99, 235)";
const EMPTY = "プレビューする内容がありません";
const TOO_BIG = "文書が大きいため、プレビューを止めています（100 万文字まで）";

const editorContent = (page: Page): Locator => page.locator(".cm-content");
const editorBox = (page: Page): Locator => page.locator(".cm-editor");
const preview = (page: Page): Locator =>
  page.getByRole("region", { name: "プレビュー", exact: true });
const divider = (page: Page): Locator =>
  page.getByRole("separator", { name: "エディタとプレビューの境目", exact: true });

const splitMenu = (page: Page) => emitEvent(page, "menu-preview-split", null);
const onlyMenu = (page: Page) => emitEvent(page, "menu-preview-only", null);

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function tab(page: Page, name: string): Locator {
  return page
    .locator(".document-tab-bar")
    .getByRole("tab", { name: new RegExp(`^${escapeRegExp(name)}( |$)`) });
}

/** 文書のウィンドウを開き、選んでいるタブが出るまで待つ。 */
async function openTabs(
  page: Page,
  files: FakeFile[],
  selected?: number,
  before?: (page: Page) => Promise<void>,
): Promise<FakeTabs> {
  const fake = new FakeTabs(files, selected);
  await fake.attach(page);
  if (before) await before(page);
  await page.goto("/");
  await expect(page.getByRole("tablist").first()).toBeVisible();
  const shown = files[selected ?? files.length - 1];
  const first = shown.content.split("\n")[0];
  if (first.trim() !== "") await expect(editorContent(page)).toContainText(first.slice(0, 40));
  else await expect(editorContent(page)).toBeVisible();
  return fake;
}

/** 画面が本体に知らせたプレビューの出し方（`document_preview_mode` の `mode`）の、最後のもの。 */
async function lastPreviewMode(page: Page): Promise<unknown> {
  return page.evaluate(() => {
    const calls = (
      window as unknown as { __IPC_CALLS__: { cmd: string; args: unknown }[] }
    ).__IPC_CALLS__.filter((c) => c.cmd === "document_preview_mode");
    const last = calls[calls.length - 1];
    if (last === undefined) return "<知らせていない>";
    const mode = (last.args as { mode?: unknown } | null)?.mode;
    return mode === undefined ? null : mode;
  });
}

async function width(locator: Locator): Promise<number> {
  const box = await locator.boundingBox();
  if (!box) throw new Error("要素が見えない");
  return box.width;
}

/** エディタの幅の、エディタとプレビューの幅の和に対する割合。 */
async function editorRatio(page: Page): Promise<number> {
  const e = await width(editorBox(page));
  const p = await width(preview(page));
  return e / (e + p);
}

/** プレビューの欄の中で縦にスクロールする要素に `fn` を当てる（欄そのもの、なければ中の要素、なければ祖先）。 */
async function onScroller<T>(page: Page, fn: (el: HTMLElement) => T): Promise<T> {
  return preview(page).evaluate((region, source) => {
    const scrollable = (el: Element) => {
      const o = getComputedStyle(el).overflowY;
      return (o === "auto" || o === "scroll") && el.scrollHeight > el.clientHeight;
    };
    let found: HTMLElement | null = null;
    if (scrollable(region)) found = region as HTMLElement;
    if (!found) {
      found = (Array.from(region.querySelectorAll("*")).find(scrollable) as HTMLElement) ?? null;
    }
    if (!found) {
      let el: HTMLElement | null = region.parentElement;
      while (el && !scrollable(el)) el = el.parentElement;
      found = el;
    }
    return (new Function(`return (${source})`)() as (el: HTMLElement) => T)(
      found ?? (region as HTMLElement),
    );
  }, fn.toString());
}

/** 見出し（`level` の要素）`text` の上端の、欄のスクロールする要素の上端からの距離（px）。 */
async function headingOffset(page: Page, level: string, text: string): Promise<number> {
  return preview(page).evaluate(
    (region, [level, text]) => {
      const scrollable = (el: Element) => {
        const o = getComputedStyle(el).overflowY;
        return (o === "auto" || o === "scroll") && el.scrollHeight > el.clientHeight;
      };
      let scroller: Element | null = scrollable(region)
        ? region
        : (Array.from(region.querySelectorAll("*")).find(scrollable) ?? null);
      if (!scroller) {
        let el: Element | null = region.parentElement;
        while (el && !scrollable(el)) el = el.parentElement;
        scroller = el ?? region;
      }
      const h = Array.from(region.querySelectorAll(level)).find(
        (e) => (e.textContent ?? "").trim() === text,
      );
      if (!h) return Number.NaN;
      return h.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
    },
    [level, text] as const,
  );
}

/** ページの外（Vite の開発サーバ以外）へのリクエストと、すべてのリクエストの URL を控える。 */
function recordRequests(page: Page): string[] {
  const urls: string[] = [];
  page.on("request", (r) => urls.push(r.url()));
  return urls;
}

function outside(urls: string[], baseURL: string): string[] {
  const origin = new URL(baseURL).origin;
  return urls.filter((u) => !u.startsWith(origin) && !u.startsWith("data:"));
}

test("PREVIEW-001: a.md で「プレビューを横に表示」を選ぶと、右に同じ幅のプレビューが出て h1・太字・#2563eb のリンクで描かれチェックが付く。もう一度押すと消えてエディタが幅をすべて使う", async ({
  page,
}) => {
  await openTabs(page, [
    { name: "a.md", content: "# 見出し\n\n**強調** と [リンク](https://example.com)\n" },
  ]);
  await expect.poll(() => lastPreviewMode(page)).toBe("editor");
  await expect(preview(page)).toHaveCount(0);
  const fullWidth = await width(editorBox(page));

  await splitMenu(page);
  await expect(preview(page)).toBeVisible();
  await expect(preview(page).locator("h1")).toHaveText("見出し");
  const strong = preview(page).getByText("強調", { exact: true });
  await expect(strong).toBeVisible();
  const weight = await strong.evaluate((el) => Number(getComputedStyle(el).fontWeight));
  expect(weight).toBeGreaterThanOrEqual(600);
  const link = preview(page).getByRole("link", { name: "リンク", exact: true });
  await expect(link).toBeVisible();
  await expect(link).toHaveCSS("color", LINK_BLUE);
  await expect.poll(() => lastPreviewMode(page)).toBe("split");

  // プレビューはエディタの右に並び、幅はエディタと同じ。
  const e = (await editorBox(page).boundingBox())!;
  const p = (await preview(page).boundingBox())!;
  expect(p.x).toBeGreaterThanOrEqual(e.x + e.width - 1);
  expect(Math.abs(e.width - p.width)).toBeLessThanOrEqual(3);

  await splitMenu(page);
  await expect(preview(page)).toBeHidden();
  await expect.poll(() => width(editorBox(page))).toBeCloseTo(fullWidth, 0);
  await expect.poll(() => lastPreviewMode(page)).toBe("editor");
});

test("PREVIEW-002: A.MD・b.markdown のタブではプレビューの 2 つの項目を押せ、c.txt・d.csv のタブでは押せない", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "A.MD", content: "# エー\n" },
      { name: "c.txt", content: "シー\n" },
      { name: "b.markdown", content: "# ビー\n" },
      { name: "d.csv", content: "名前,数\nりんご,3\n" },
    ],
    0,
  );
  const [a, c, b, d] = fake.ids();
  await expect.poll(() => lastPreviewMode(page)).toBe("editor");

  await fake.select(c);
  await expect(editorContent(page)).toContainText("シー");
  await expect.poll(() => lastPreviewMode(page)).toBe(null);

  await fake.select(b);
  await expect(editorContent(page)).toContainText("# ビー");
  await expect.poll(() => lastPreviewMode(page)).toBe("editor");

  await fake.select(d);
  await expect(page.getByRole("grid")).toBeVisible();
  await expect.poll(() => lastPreviewMode(page)).toBe(null);

  await fake.select(a);
  await expect(editorContent(page)).toContainText("# エー");
  await expect.poll(() => lastPreviewMode(page)).toBe("editor");
  // 押せる文書では、実際にプレビューが出る。
  await splitMenu(page);
  await expect(preview(page).locator("h1")).toHaveText("エー");
});

test("PREVIEW-003: a.md のプレビューを横に出して b.md を選ぶと欄は出ずチェックもない。a.md に戻ると欄が出てチェックが付く", async ({
  page,
}) => {
  await openTabs(
    page,
    [
      { name: "a.md", content: "# エー\n" },
      { name: "b.md", content: "# ビー\n" },
    ],
    0,
  );
  await splitMenu(page);
  await expect(preview(page).locator("h1")).toHaveText("エー");
  await expect.poll(() => lastPreviewMode(page)).toBe("split");

  await tab(page, "b.md").click();
  await expect(tab(page, "b.md")).toHaveAttribute("aria-selected", "true");
  await expect(editorContent(page)).toContainText("# ビー");
  await expect(preview(page)).toBeHidden();
  await expect.poll(() => lastPreviewMode(page)).toBe("editor");

  await tab(page, "a.md").click();
  await expect(tab(page, "a.md")).toHaveAttribute("aria-selected", "true");
  await expect(preview(page)).toBeVisible();
  await expect(preview(page).locator("h1")).toHaveText("エー");
  await expect.poll(() => lastPreviewMode(page)).toBe("split");
});

test("PREVIEW-004: プレビューを横に出している a.md にエージェントが insert_text の at:end で ## 追加 を入れると、0.5 秒以内にプレビューに h2 の 追加 が出る", async ({
  page,
}) => {
  await page.clock.install();
  const fake = await openTabs(page, [{ name: "a.md", content: "# 見出し\n\n本文\n" }]);
  await splitMenu(page);
  await expect(preview(page).locator("h1")).toHaveText("見出し");
  await page.clock.pauseAt(Date.now() + 60_000);

  fake.agentInsert(fake.ids()[0], "\n## 追加\n");
  await fake.sent();
  await expect(editorContent(page)).toContainText("## 追加");
  await page.clock.runFor(500);
  await expect(preview(page).locator("h2")).toHaveText("追加");
});

test("PREVIEW-005: プレビューを横に出している a.md の末尾の空の行で - 項目 と打つと、0.5 秒以内にプレビューにリストの項目 項目 が出る", async ({
  page,
}) => {
  await page.clock.install();
  await openTabs(page, [{ name: "a.md", content: "# 見出し\n" }]);
  await splitMenu(page);
  await expect(preview(page).locator("h1")).toHaveText("見出し");
  await editorContent(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.clock.pauseAt(Date.now() + 60_000);

  await page.keyboard.type("- 項目");
  await page.clock.runFor(500);
  await expect(preview(page).locator("li")).toHaveText("項目");
});

test("PREVIEW-006: script と img onerror のタグは文字のまま見え、実行されず、欄に script・img の要素がなく、外へのリクエストもない", async ({
  page,
  baseURL,
}) => {
  const urls = recordRequests(page);
  await openTabs(page, [
    {
      name: "a.md",
      content: '<script>window.__x = 1</script>\n\n<img src=x onerror="window.__y = 1">\n',
    },
  ]);
  await splitMenu(page);
  await expect(preview(page)).toContainText("<script>window.__x = 1</script>");
  await expect(preview(page)).toContainText('<img src=x onerror="window.__y = 1">');
  await expect(preview(page).locator("script")).toHaveCount(0);
  await expect(preview(page).locator("img")).toHaveCount(0);
  expect(await page.evaluate(() => "__x" in window || "__y" in window)).toBe(false);
  expect(outside(urls, baseURL!)).toEqual([]);
  // `src=x` を読みに行かない。
  expect(urls.filter((u) => new URL(u).pathname.endsWith("/x"))).toEqual([]);
});

test("PREVIEW-007: 2 行目の行頭にカーソルを置いて「プレビューだけを表示」を選ぶとエディタが隠れ、チェックが付き、Cmd+F で検索の欄は出ない。戻すとカーソルは 2 行目の行頭にある", async ({
  page,
}) => {
  const fake = await openTabs(page, [{ name: "a.md", content: "一行目\n二行目\n三行目\n" }]);
  const fullWidth = await width(editorBox(page));
  await editorContent(page)
    .locator(".cm-line", { hasText: /^二行目$/ })
    .click();
  await page.keyboard.press("Home");

  await onlyMenu(page);
  await expect(preview(page)).toBeVisible();
  await expect(preview(page)).toContainText("二行目");
  await expect(editorBox(page)).toBeHidden();
  await expect.poll(() => lastPreviewMode(page)).toBe("only");
  expect(await width(preview(page))).toBeGreaterThanOrEqual(fullWidth - 3);

  await page.keyboard.press("ControlOrMeta+f");
  await expect(page.getByPlaceholder("検索", { exact: true })).toHaveCount(0);

  await onlyMenu(page);
  await expect(editorBox(page)).toBeVisible();
  await expect(preview(page)).toBeHidden();
  await expect.poll(() => lastPreviewMode(page)).toBe("editor");
  // カーソルは 2 行目の行頭のまま（エディタに入力を戻して打つと、そこに入る）。
  await editorContent(page).focus();
  await page.keyboard.insertText("X");
  await expect.poll(() => fake.content(fake.ids()[0]).split("\n")[1]).toBe("X二行目");
});

test("PREVIEW-008: #目的 のリンクを押すと 目的 の見出しが欄の上端に来て URL は変わらない。外へ を押しても URL もスクロールの位置も変わらない", async ({
  page,
}) => {
  const body = Array.from(
    { length: 200 },
    (_, i) => `これは本文の${i + 1}行目で、見出しまでの距離を作るための文です。`,
  ).join("\n");
  await openTabs(page, [
    {
      name: "a.md",
      // 見出しのあとにも本文を置き、見出しを欄の上端までスクロールできるようにする。
      content: `[目的へ](#目的) と [外へ](https://example.com)\n\n${body}\n\n## 目的\n\n${body}\n`,
    },
  ]);
  await splitMenu(page);
  await expect(preview(page).locator("h2")).toHaveText("目的");
  const url = page.url();
  expect(await headingOffset(page, "h2", "目的")).toBeGreaterThan(HEIGHT);

  await preview(page).getByRole("link", { name: "目的へ", exact: true }).click();
  await expect.poll(async () => Math.abs(await headingOffset(page, "h2", "目的"))).toBeLessThan(32);
  expect(page.url()).toBe(url);

  await onScroller(page, (el) => {
    el.scrollTop = 0;
  });
  await expect.poll(() => onScroller(page, (el) => el.scrollTop)).toBe(0);
  await preview(page).getByRole("link", { name: "外へ", exact: true }).click();
  expect(page.url()).toBe(url);
  expect(await onScroller(page, (el) => el.scrollTop)).toBe(0);
  expect(page.context().pages()).toHaveLength(1);
});

test("PREVIEW-009: GFM の表（見出しの行と 1 行のデータの行の 2 列）、取り消し線の 消す、チェック済みで押せないチェックボックスの 済み が出る", async ({
  page,
}) => {
  await openTabs(page, [
    {
      name: "a.md",
      content: "| a | b |\n|---|---|\n| 1 | 2 |\n\n~~消す~~\n\n- [x] 済み\n",
    },
  ]);
  await splitMenu(page);
  const table = preview(page).getByRole("table");
  await expect(table).toBeVisible();
  await expect(table.getByRole("columnheader")).toHaveText(["a", "b"]);
  await expect(table.getByRole("row")).toHaveCount(2);
  await expect(table.getByRole("cell")).toHaveText(["1", "2"]);

  const struck = preview(page).getByText("消す", { exact: true });
  await expect(struck).toBeVisible();
  expect(
    await struck.evaluate((el) => {
      for (let e: Element | null = el; e; e = e.parentElement) {
        if (getComputedStyle(e).textDecorationLine.includes("line-through")) return true;
      }
      return false;
    }),
  ).toBe(true);
  await expect(preview(page).getByText("~~消す~~")).toHaveCount(0);

  const item = preview(page).locator("li", { hasText: "済み" });
  await expect(item).toHaveText(/済み/);
  const box = item.getByRole("checkbox");
  await expect(box).toHaveCount(1);
  await expect(box).toBeChecked();
  await expect(box).toBeDisabled();
  await expect(preview(page).getByText("[x]")).toHaveCount(0);
});

test("PREVIEW-010: ## Hello, 世界! が 2 つある a.md のプレビューで、見出しの id が hello-世界 と hello-世界-1 になる", async ({
  page,
}) => {
  await openTabs(page, [
    { name: "a.md", content: "## Hello, 世界!\n\n一つ目\n\n## Hello, 世界!\n\n二つ目\n" },
  ]);
  await splitMenu(page);
  const headings = preview(page).locator("h2");
  await expect(headings).toHaveCount(2);
  await expect(headings.nth(0)).toHaveAttribute("id", "hello-世界");
  await expect(headings.nth(1)).toHaveAttribute("id", "hello-世界-1");
});

test("PREVIEW-011: 境目を左端までドラッグするとエディタの幅が 20% で止まり、ダブルクリックで 1:1 に戻り、→ を 2 回押すと 60%（値も 60）になる", async ({
  page,
}) => {
  await openTabs(page, [{ name: "a.md", content: "# 見出し\n\n本文\n" }]);
  await splitMenu(page);
  const sep = divider(page);
  await expect(sep).toBeVisible();
  await expect(sep).toHaveAttribute("aria-orientation", "vertical");
  await expect(sep).toHaveAttribute("aria-valuemin", "20");
  await expect(sep).toHaveAttribute("aria-valuemax", "80");
  await expect(sep).toHaveAttribute("aria-valuenow", "50");
  expect(await editorRatio(page)).toBeCloseTo(0.5, 1);

  const box = (await sep.boundingBox())!;
  const editorLeft = (await editorBox(page).boundingBox())!.x;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(editorLeft + 40, box.y + box.height / 2, { steps: 5 });
  await page.mouse.move(Math.max(0, editorLeft - 50), box.y + box.height / 2, { steps: 5 });
  await page.mouse.up();
  await expect(sep).toHaveAttribute("aria-valuenow", "20");
  await expect.poll(() => editorRatio(page)).toBeGreaterThan(0.18);
  expect(await editorRatio(page)).toBeLessThan(0.22);

  const box2 = (await sep.boundingBox())!;
  await page.mouse.dblclick(box2.x + box2.width / 2, box2.y + box2.height / 2);
  await expect(sep).toHaveAttribute("aria-valuenow", "50");
  await expect.poll(async () => Math.abs((await editorRatio(page)) - 0.5)).toBeLessThan(0.02);

  await sep.focus();
  await expect(sep).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(sep).toHaveAttribute("aria-valuenow", "60");
  await expect.poll(async () => Math.abs((await editorRatio(page)) - 0.6)).toBeLessThan(0.02);
});

test("PREVIEW-012: 空の a.md のプレビューに プレビューする内容がありません が出る", async ({
  page,
}) => {
  await openTabs(page, [{ name: "a.md", content: "" }]);
  await splitMenu(page);
  await expect(preview(page).getByText(EMPTY, { exact: true })).toBeVisible();
});

test("PREVIEW-012: 中身が空白と改行だけの a.md のプレビューに プレビューする内容がありません が出る", async ({
  page,
}) => {
  await openTabs(page, [{ name: "a.md", content: " \n\n\t\n" }]);
  await splitMenu(page);
  await expect(preview(page).getByText(EMPTY, { exact: true })).toBeVisible();
});

test("PREVIEW-013: 見出し100 を上端にした「プレビューだけ」の a.md で、エージェントが先頭に 30 行の段落を入れても、描き直したあとも上端に 見出し100 がある", async ({
  page,
}) => {
  const content =
    Array.from({ length: 200 }, (_, i) => `## 見出し${i + 1}\n\n見出し${i + 1}の本文です。\n`).join(
      "\n",
    ) + "\n";
  const fake = await openTabs(page, [{ name: "a.md", content }]);
  await onlyMenu(page);
  await expect(preview(page).locator("h2")).toHaveCount(200);

  await onScroller(page, (el) => {
    const h = Array.from(el.querySelectorAll("h2")).find(
      (e) => (e.textContent ?? "").trim() === "見出し100",
    )!;
    el.scrollTop += h.getBoundingClientRect().top - el.getBoundingClientRect().top;
  });
  await expect
    .poll(async () => Math.abs(await headingOffset(page, "h2", "見出し100")))
    .toBeLessThan(2);

  const lines = Array.from({ length: 30 }, (_, i) => `前に入れた行${i + 1}`).join("\n") + "\n\n";
  fake.agentInsert(fake.ids()[0], lines, 0);
  await fake.sent();
  await expect(preview(page).locator("p", { hasText: "前に入れた行30" })).toHaveCount(1);
  await expect
    .poll(async () => Math.abs(await headingOffset(page, "h2", "見出し100")))
    .toBeLessThan(10);
  // 描き直しが落ち着いたあとも上端にある。
  await page.evaluate(
    () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(null)))),
  );
  expect(Math.abs(await headingOffset(page, "h2", "見出し100"))).toBeLessThan(10);
});

test("PREVIEW-015: 1,000,001 文字の a.md では描かずに知らせを出し、エディタで 2 文字を消して 999,999 文字にすると 0.5 秒以内に描く @heavy", async ({
  page,
}) => {
  // 模した本体から画面へ中身を運ぶ時間（Node とページの間の受け渡し）は本体の側の時間なので、上限を決めずに
  // 届くまで待つ（テスト全体の時間の上限だけがかかる。CI の負荷で 5 秒を超えて落ちた: #116）。届いたら
  // エディタが文書を受け取り終えたこと（末尾の行が出ること）を確かめてから、ページの時計で 0.5 秒を測る。
  test.slow();
  // 10 文字の行 100,000 行（1,000,000 文字）と `b` の 1 文字。
  const content = "aaaaaaaaa\n".repeat(100_000) + "b";
  expect(content.length).toBe(1_000_001);
  const fake = new FakeTabs([{ name: "a.md", content }]);
  await fake.attach(page);
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    const deliver = w.__deliverToTab as (id: string, bytes: ArrayLike<number>) => void;
    w.__deliverToTab = (id: string, bytes: ArrayLike<number>) => {
      // 画面は届いた更新をその場で文書とエディタに入れるので、返ってきたら受け取り終えている。
      deliver(id, bytes);
      if (bytes.length > 1_000_000) w.__bigDelivered = true;
    };
  });
  await page.clock.install();
  await page.goto("/");
  await page.waitForFunction(
    () => (window as unknown as { __bigDelivered?: boolean }).__bigDelivered === true,
    null,
    { timeout: 0 },
  );
  await expect(editorContent(page)).toContainText("aaaaaaaaa");
  await splitMenu(page);
  await expect(preview(page).getByText(TOO_BIG, { exact: true })).toBeVisible();

  // エディタで末尾へ動くと、文書の最後の行（`b`）が出る（エディタが文書をすべて持っている）。
  const lastLine = editorContent(page).locator(".cm-line").last();
  await editorContent(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await expect(lastLine).toHaveText("b");

  // ページの時計を止めてから 2 文字を消し、エディタに消したことが出てから時計を 0.5 秒だけ進める。
  await page.clock.pauseAt(Date.now() + 60_000);
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Backspace");
  await expect(lastLine).toHaveText("aaaaaaaaa");
  await expect(preview(page).getByText(TOO_BIG, { exact: true })).toBeVisible();
  await page.clock.runFor(500);
  await expect(preview(page).getByText(TOO_BIG, { exact: true })).toHaveCount(0);
  await expect(preview(page)).toContainText("aaaaaaaaa");
  await page.clock.resume();
  // エディタでの編集は正本にも届いている。
  await expect.poll(() => fake.content(fake.ids()[0]).length, { timeout: 0 }).toBe(999_999);
});

test("PREVIEW-016: 画像は破線の枠の中の 画像: 図の説明 になり img も外へのリクエストもない。javascript: のリンクはリンクにならず文字のまま出る", async ({
  page,
  baseURL,
}) => {
  const urls = recordRequests(page);
  await openTabs(page, [
    {
      name: "a.md",
      content: "![図の説明](https://example.com/a.png)\n\n[危ない](javascript:alert(1))\n",
    },
  ]);
  await splitMenu(page);
  const placeholder = preview(page).getByText("画像: 図の説明", { exact: true });
  await expect(placeholder).toBeVisible();
  expect(
    await placeholder.evaluate((el) => {
      for (
        let e: Element | null = el;
        e && e.getAttribute("role") !== "region";
        e = e.parentElement
      ) {
        if (getComputedStyle(e).borderTopStyle === "dashed") return true;
      }
      return false;
    }),
  ).toBe(true);
  await expect(preview(page).locator("img")).toHaveCount(0);

  await expect(preview(page)).toContainText("[危ない](javascript:alert(1))");
  await expect(preview(page).getByRole("link")).toHaveCount(0);
  await expect(preview(page).locator("a")).toHaveCount(0);
  expect(outside(urls, baseURL!)).toEqual([]);
  expect(urls.filter((u) => u.includes("a.png"))).toEqual([]);
});

test("PREVIEW-017: プレビューを出していない a.md のタブでは、プレビューの 2 つの項目のどちらにもチェックがない（押せる）", async ({
  page,
}) => {
  // メニューの「表示」の並びとショートカットの表示は OS のメニューなので docs/manual-tests/preview.md で確かめる。
  await openTabs(page, [{ name: "a.md", content: "# 見出し\n" }]);
  await expect(preview(page)).toHaveCount(0);
  await expect.poll(() => lastPreviewMode(page)).toBe("editor");
});

test("PREVIEW-018: プレビューを横に出している a.md を別の場所に保存で a.txt にすると、プレビューの欄が消えてエディタが幅をすべて使い、2 つの項目は押せない", async ({
  page,
}) => {
  const fake = await openTabs(page, [{ name: "a.md", content: "# 見出し\n" }]);
  const fullWidth = await width(editorBox(page));
  await splitMenu(page);
  await expect(preview(page).locator("h1")).toHaveText("見出し");
  await expect.poll(() => lastPreviewMode(page)).toBe("split");

  await fake.rename(fake.ids()[0], "a.txt");
  await expect(tab(page, "a.txt")).toBeVisible();
  await expect(preview(page)).toBeHidden();
  await expect.poll(() => width(editorBox(page))).toBeCloseTo(fullWidth, 0);
  await expect.poll(() => lastPreviewMode(page)).toBe(null);
});

// 図（docs/spec/preview.md の「図」）。macOS の外観は prefers-color-scheme（page.emulateMedia）で模す。
// WKWebView での見え方と CSP は docs/manual-tests/preview.md の PREVIEW-019・PREVIEW-024。

const DIAGRAM = "Mermaid の図";
const CANNOT_DRAW = "図を描けません";
const NO_PLANTUML = "PlantUML のプレビューには対応していません";
const TOO_MANY = "図が多いため描きません（50 個まで）";
/** 図を描く仕組みを初めて読み込むのを待つ時間（遅い CI の Vite の開発サーバでの初回の読み込みを含む）。 */
const DIAGRAM_LOAD = 30_000;

const diagrams = (page: Page): Locator =>
  preview(page).getByRole("img", { name: DIAGRAM, exact: true });

/** 図（読み上げで img）の中の文字（箱のラベル）の一覧。 */
async function diagramLabels(diagram: Locator): Promise<string[]> {
  return diagram.evaluate((el) => {
    const svg = el.tagName.toLowerCase() === "svg" ? el : el.querySelector("svg");
    if (!svg) return [];
    return Array.from(svg.querySelectorAll(".node"))
      .map((n) => (n.textContent ?? "").trim())
      .filter((t) => t !== "");
  });
}

/** 図の最初の箱（`.node` の rect などの形）の塗りの色（計算後の値）。 */
async function firstNodeFill(diagram: Locator): Promise<string> {
  return diagram.evaluate((el) => {
    const svg = el.tagName.toLowerCase() === "svg" ? el : el.querySelector("svg");
    const shape = svg?.querySelector(".node rect, .node polygon, .node path, .node circle");
    return shape ? getComputedStyle(shape).fill : "<箱がない>";
  });
}

test("PREVIEW-019: mermaid のコードブロックの位置に A と B の箱を含む SVG の図が img・名前 Mermaid の図 で出て、外へのリクエストはない", async ({
  page,
  baseURL,
}) => {
  const urls = recordRequests(page);
  await openTabs(page, [
    { name: "a.md", content: "前の段落\n\n```mermaid\ngraph TD\n  A-->B\n```\n\n後の段落\n" },
  ]);
  await splitMenu(page);
  const diagram = diagrams(page);
  await expect(diagram).toHaveCount(1, { timeout: DIAGRAM_LOAD });
  await expect(diagram).toBeVisible();
  // SVG の図である。
  expect(
    await diagram.evaluate(
      (el) => el.tagName.toLowerCase() === "svg" || el.querySelector("svg") !== null,
    ),
  ).toBe(true);
  await expect.poll(() => diagramLabels(diagram)).toEqual(expect.arrayContaining(["A", "B"]));
  // コードブロックの位置（前の段落と後の段落の間）に出る。
  const before = (await preview(page).getByText("前の段落", { exact: true }).boundingBox())!;
  const after = (await preview(page).getByText("後の段落", { exact: true }).boundingBox())!;
  const box = (await diagram.boundingBox())!;
  expect(box.y).toBeGreaterThanOrEqual(before.y + before.height - 1);
  expect(box.y + box.height).toBeLessThanOrEqual(after.y + 1);
  // コードのままのブロックは残らない。
  await expect(preview(page).locator("pre", { hasText: "A-->B" })).toHaveCount(0);
  expect(outside(urls, baseURL!)).toEqual([]);
});

test("PREVIEW-020: 文法の誤りの mermaid では図の代わりに 図を描けません と理由の文と graph TD を含むコードのブロックが出て、後の段落 も段落として出る", async ({
  page,
}) => {
  await openTabs(page, [
    { name: "a.md", content: "```mermaid\ngraph TD\n  A-->\n```\n\n後の段落\n" },
  ]);
  await splitMenu(page);
  const title = preview(page).getByText(CANNOT_DRAW, { exact: true });
  await expect(title).toBeVisible({ timeout: DIAGRAM_LOAD });
  await expect(diagrams(page)).toHaveCount(0);
  await expect(preview(page).locator("svg")).toHaveCount(0);
  const code = preview(page).locator("pre", { hasText: "graph TD" });
  await expect(code).toHaveCount(1);
  await expect(code).toContainText("A-->");
  // 失敗の理由の文: 図を描けません とコードの間に、空でない文がある。
  const reason = await preview(page).evaluate((region) => {
    const text = (region.textContent ?? "").replace(/\s+/g, " ");
    const start = text.indexOf("図を描けません");
    const end = text.indexOf("graph TD", start);
    if (start < 0 || end < 0) return "";
    return text.slice(start + "図を描けません".length, end).trim();
  });
  expect(reason.length).toBeGreaterThan(0);
  await expect(preview(page).locator("p", { hasText: /^後の段落$/ })).toHaveCount(1);
});

for (const lang of ["plantuml", "PUML"]) {
  test(`PREVIEW-021: 言語が ${lang} のコードブロックは @startuml から @enduml までがコードのまま出て、下に 対応していません が出て、図は出ない`, async ({
    page,
    baseURL,
  }) => {
    const urls = recordRequests(page);
    await openTabs(page, [
      { name: "a.md", content: `\`\`\`${lang}\n@startuml\nA -> B\n@enduml\n\`\`\`\n` },
    ]);
    await splitMenu(page);
    const code = preview(page).locator("pre", { hasText: "@startuml" });
    await expect(code).toHaveCount(1);
    expect((await code.innerText()).trim()).toBe("@startuml\nA -> B\n@enduml");
    const note = preview(page).getByText(NO_PLANTUML, { exact: true });
    await expect(note).toBeVisible();
    const c = (await code.boundingBox())!;
    const n = (await note.boundingBox())!;
    expect(n.y).toBeGreaterThanOrEqual(c.y + c.height - 1);
    await expect(preview(page).getByRole("img")).toHaveCount(0);
    await expect(preview(page).locator("svg")).toHaveCount(0);
    expect(outside(urls, baseURL!)).toEqual([]);
  });
}

test("PREVIEW-022: replace_text で A-->B を A-->C にすると、1 秒以内に図が A と C の箱の図に変わり、その間に図がなくなる時点はない", async ({
  page,
}) => {
  await page.clock.install();
  const fake = await openTabs(page, [
    { name: "a.md", content: "```mermaid\ngraph TD\n  A-->B\n```\n" },
  ]);
  await splitMenu(page);
  await expect(diagrams(page)).toHaveCount(1, { timeout: DIAGRAM_LOAD });
  await expect
    .poll(() => diagramLabels(diagrams(page)))
    .toEqual(expect.arrayContaining(["A", "B"]));

  // 欄の中身が変わるたびに、図（読み上げで img の名前 Mermaid の図 の SVG）があるかを控える。
  await preview(page).evaluate((region) => {
    const w = window as unknown as { __noDiagram: number; __checks: number };
    w.__noDiagram = 0;
    w.__checks = 0;
    const check = () => {
      w.__checks += 1;
      const has = region.querySelector("svg") !== null;
      if (!has) w.__noDiagram += 1;
    };
    new MutationObserver(check).observe(region, {
      childList: true,
      subtree: true,
      attributes: true,
      characterData: true,
    });
  });
  await page.clock.pauseAt(Date.now() + 60_000);

  const id = fake.ids()[0];
  const d = fake.doc(id);
  const at = d.content().indexOf("A-->B");
  d.doc.transact(() => {
    d.text.delete(at, "A-->B".length);
    d.text.insert(at, "A-->C");
  }, "agent");
  await fake.sent();
  await expect(editorContent(page)).toContainText("A-->C");
  await page.clock.runFor(1000);
  await expect
    .poll(() => diagramLabels(diagrams(page)))
    .toEqual(expect.arrayContaining(["A", "C"]));
  expect(await diagramLabels(diagrams(page))).not.toContain("B");
  await expect(diagrams(page)).toHaveCount(1);
  const seen = await page.evaluate(() => {
    const w = window as unknown as { __noDiagram: number; __checks: number };
    return { noDiagram: w.__noDiagram, checks: w.__checks };
  });
  expect(seen.checks).toBeGreaterThan(0);
  expect(seen.noDiagram).toBe(0);
});

test("PREVIEW-023: 51 個の mermaid のコードブロックでは上から 50 個が図になり、51 個目はコードのまま出て下に 図が多いため描きません（50 個まで） が出る @heavy", async ({
  page,
}) => {
  const blocks = Array.from(
    { length: 51 },
    (_, i) => `\`\`\`mermaid\ngraph TD\n  A${i + 1}-->B${i + 1}\n\`\`\`\n`,
  ).join("\n");
  await openTabs(page, [{ name: "a.md", content: blocks }]);
  await splitMenu(page);
  const all = diagrams(page);
  await expect(all).toHaveCount(50, { timeout: 60_000 });
  // 上から 50 個（A1〜A50）が図。
  await expect.poll(() => diagramLabels(all.nth(0)), { timeout: 60_000 }).toContain("A1");
  await expect.poll(() => diagramLabels(all.nth(49)), { timeout: 60_000 }).toContain("A50");
  // 51 個目はコードのまま。
  const code = preview(page).locator("pre", { hasText: "A51-->B51" });
  await expect(code).toHaveCount(1);
  await expect(code).toContainText("graph TD");
  await expect(preview(page).locator("pre", { hasText: "A50-->B50" })).toHaveCount(0);
  const note = preview(page).getByText(TOO_MANY, { exact: true });
  await expect(note).toHaveCount(1);
  const c = (await code.boundingBox())!;
  const n = (await note.boundingBox())!;
  expect(n.y).toBeGreaterThanOrEqual(c.y + c.height - 1);
  // 注記は 51 個目の下にあり、50 個目の図より下。
  const last = (await all.nth(49).boundingBox())!;
  expect(c.y).toBeGreaterThanOrEqual(last.y + last.height - 1);
});

test("PREVIEW-024: 外観をライトからダークに切り替えると、開き直さずに図が描き直され、箱の塗りが #ECECFF から dark のテーマの色に変わる", async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: "light" });
  await openTabs(page, [{ name: "a.md", content: "```mermaid\ngraph TD\n  A-->B\n```\n" }]);
  await splitMenu(page);
  await expect(diagrams(page)).toHaveCount(1, { timeout: DIAGRAM_LOAD });
  await expect.poll(() => firstNodeFill(diagrams(page))).toBe("rgb(236, 236, 255)");

  await page.emulateMedia({ colorScheme: "dark" });
  await expect
    .poll(() => firstNodeFill(diagrams(page)), { timeout: DIAGRAM_LOAD })
    .not.toBe("rgb(236, 236, 255)");
  const dark = await firstNodeFill(diagrams(page));
  expect(dark).not.toBe("<箱がない>");
  // dark のテーマの箱の塗りは暗い色（各成分の平均が 128 未満）。
  const rgb = dark
    .match(/\d+(\.\d+)?/g)!
    .slice(0, 3)
    .map(Number);
  expect(rgb.reduce((a, b) => a + b, 0) / 3).toBeLessThan(128);
  // 開き直していない（欄はそのまま出ていて、図も 1 つ）。
  await expect(preview(page)).toBeVisible();
  await expect(diagrams(page)).toHaveCount(1);
  await expect
    .poll(() => diagramLabels(diagrams(page)))
    .toEqual(expect.arrayContaining(["A", "B"]));
});

test("PREVIEW-004: 図のある a.md にエージェントが insert_text の at:end で ## 追加 を入れても、0.5 秒以内にプレビューに h2 の 追加 が出る", async ({
  page,
}) => {
  await page.clock.install();
  const fake = await openTabs(page, [
    { name: "a.md", content: "# 見出し\n\n```mermaid\ngraph TD\n  A-->B\n```\n\n本文\n" },
  ]);
  await splitMenu(page);
  await expect(preview(page).locator("h1")).toHaveText("見出し");
  await expect(diagrams(page)).toHaveCount(1, { timeout: DIAGRAM_LOAD });
  await page.clock.pauseAt(Date.now() + 60_000);

  fake.agentInsert(fake.ids()[0], "\n## 追加\n");
  await fake.sent();
  await expect(editorContent(page)).toContainText("## 追加");
  await page.clock.runFor(500);
  await expect(preview(page).locator("h2")).toHaveText("追加");
  await expect(diagrams(page)).toHaveCount(1);
});
