import { expect, type Page, test } from "@playwright/test";

// 人間の編集（docs/spec/editor.md）の受け入れテスト。
// IPC を使わない入口 /e2e/fixtures/editor.html?name=...&content=... でエディタを開いて確かめる。

async function openEditor(page: Page, name: string, content: string): Promise<void> {
  const query = new URLSearchParams({ name, content }).toString();
  await page.goto(`/e2e/fixtures/editor.html?${query}`);
  await expect(page.locator("#editor")).toHaveAttribute("data-ready", "true");
}

/** 文書の表示の中で、指定した文字を含む最も内側の要素の文字の大きさ（px）と太さを返す。 */
async function styleOf(page: Page, text: string): Promise<{ size: number; weight: number }> {
  return page.evaluate((needle) => {
    const content = document.querySelector(".cm-content");
    if (!content) throw new Error("エディタの本文が見つからない");
    const walker = document.createTreeWalker(content, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (node.textContent?.includes(needle) && node.parentElement) {
        const style = getComputedStyle(node.parentElement);
        return { size: parseFloat(style.fontSize), weight: Number(style.fontWeight) };
      }
    }
    throw new Error(`表示の中に見つからない: ${needle}`);
  }, text);
}

/** 見えている行番号の並び（番号の入った欄だけ）。 */
async function visibleLineNumbers(page: Page): Promise<string[]> {
  return page.evaluate(() =>
    Array.from(document.querySelectorAll(".cm-lineNumbers .cm-gutterElement"))
      .filter((el) => {
        const style = getComputedStyle(el);
        const rect = el.getBoundingClientRect();
        return style.visibility !== "hidden" && style.display !== "none" && rect.height > 0;
      })
      .map((el) => (el.textContent ?? "").trim())
      // 番号の入っていない欄（末尾の改行の後の空の行など）は、行番号が出ていないものとみなす。
      .filter((label) => label !== ""),
  );
}

const headingDoc = "# 見出し1\n\n## 見出し2\n\n本文\n";

for (const name of ["a.md", "A.MD", "b.markdown"]) {
  test(`EDIT-008: ${name} では見出し1・見出し2 が太字で、本文の 1.6 倍・1.4 倍の大きさになる`, async ({
    page,
  }) => {
    await openEditor(page, name, headingDoc);
    const body = await styleOf(page, "本文");
    const h1 = await styleOf(page, "見出し1");
    const h2 = await styleOf(page, "見出し2");

    expect(h1.weight).toBeGreaterThanOrEqual(600);
    expect(h2.weight).toBeGreaterThanOrEqual(600);
    expect(body.weight).toBeLessThan(600);
    expect(h1.size / body.size).toBeCloseTo(1.6, 2);
    expect(h2.size / body.size).toBeCloseTo(1.4, 2);
  });
}

test("EDIT-008: c.txt では見出しがハイライトされず、本文と同じ書式で出る", async ({ page }) => {
  await openEditor(page, "c.txt", headingDoc);
  const body = await styleOf(page, "本文");
  const h1 = await styleOf(page, "見出し1");
  const h2 = await styleOf(page, "見出し2");

  expect(h1).toEqual(body);
  expect(h2).toEqual(body);
});

test("EDIT-009: 一\\n二\\n三\\n の文書では行番号は 1・2・3 だけで、4 は出ない", async ({
  page,
}) => {
  await openEditor(page, "a.md", "一\n二\n三\n");
  await expect.poll(() => visibleLineNumbers(page)).toEqual(["1", "2", "3"]);
});

test("EDIT-009: 空の文書では行番号 1 だけが出る", async ({ page }) => {
  await openEditor(page, "a.md", "");
  await expect.poll(() => visibleLineNumbers(page)).toEqual(["1"]);
});

test("EDIT-010: Cmd+F で、入力が空の検索の欄に「検索」と出て、置換の欄は出ない", async ({
  page,
}) => {
  await openEditor(page, "a.md", "りんご\n");
  await page.keyboard.press("ControlOrMeta+f");

  const search = page.getByPlaceholder("検索", { exact: true });
  await expect(search).toBeVisible();
  await expect(search).toHaveValue("");
  await expect(search).toBeFocused();

  // 検索の欄に入力できる欄は 1 つだけ（置換の欄がない）。
  const panel = page.locator(".cm-panels");
  await expect(panel.locator("input[type=text], input:not([type]), textarea")).toHaveCount(1);
  await expect(page.getByPlaceholder("置換")).toHaveCount(0);
  await expect(page.getByRole("button", { name: /置換/ })).toHaveCount(0);
});

test("EDIT-011: Enter・Shift+Enter で一致を行き来し、端では反対の端に回り、Esc で欄が閉じる", async ({
  page,
}) => {
  const content = "x りんご\ny りんご\nz りんご\n";
  await openEditor(page, "a.md", content);
  const matches: number[] = [];
  for (let i = content.indexOf("りんご"); i >= 0; i = content.indexOf("りんご", i + 1)) {
    matches.push(i);
  }
  expect(matches).toHaveLength(3);

  /** 選択している一致の番号（0 から）。一致を選んでいなければ -1。 */
  const current = () =>
    page.evaluate((positions) => {
      const sel = window.__editor!.handle.view.state.selection.main;
      const index = positions.indexOf(sel.from);
      return index >= 0 && sel.to - sel.from === "りんご".length ? index : -1;
    }, matches);

  await page.keyboard.press("ControlOrMeta+f");
  const search = page.getByPlaceholder("検索", { exact: true });
  await expect(search).toBeFocused();
  await search.fill("りんご");

  // 2 か所目に移るまで Enter を押す（カーソルは文書の先頭なので 2 回で着く）。
  for (let i = 0; i < 3 && (await current()) !== 1; i++) {
    await search.press("Enter");
  }
  await expect.poll(current).toBe(1);

  await search.press("Shift+Enter");
  await expect.poll(current).toBe(0);

  await search.press("Shift+Enter");
  await expect.poll(current).toBe(2);

  await search.press("Enter");
  await expect.poll(current).toBe(0);

  await search.press("Escape");
  await expect(page.getByPlaceholder("検索", { exact: true })).toHaveCount(0);
});

test("EDIT-012: 0.6 秒あけて打った文字は別々に、間をあけずに打った文字はまとめて取り消す", async ({
  page,
}) => {
  // 実時間で待たないよう、時計を差し替えて止めておき、0.6 秒だけ進める。
  await page.clock.install();
  await openEditor(page, "a.txt", "");
  await page.clock.pauseAt(Date.now() + 60_000);
  const text = () => page.evaluate(() => window.__editor!.text());

  await page.locator(".cm-content").click();
  await page.keyboard.type("a");
  await expect.poll(text).toBe("a");
  await page.clock.fastForward(600);
  await page.keyboard.type("b");
  await expect.poll(text).toBe("ab");

  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(text).toBe("a");

  await page.clock.fastForward(600);
  await page.keyboard.type("abc");
  await expect.poll(text).toBe("aabc");

  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(text).toBe("a");
});
