import { expect, type Page, test } from "@playwright/test";
import { FakeTabs } from "./support/fake-tabs";
import { FakeCanonical } from "./support/fake-canonical";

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
      // 番号の入っていない欄は、行番号が出ていないものとみなす。
      .filter((label) => label !== ""),
  );
}

const emphasisDoc = "# 見出し\n\n**強調** と本文\n";

test("EDIT-001: a.md では見出しと強調が本文と違う書式で出る", async ({ page }) => {
  await openEditor(page, "a.md", emphasisDoc);
  const body = await styleOf(page, "と本文");
  const heading = await styleOf(page, "見出し");
  const strong = await styleOf(page, "強調");

  expect(heading).not.toEqual(body);
  expect(strong).not.toEqual(body);
  expect(heading.weight).toBeGreaterThanOrEqual(600);
  expect(strong.weight).toBeGreaterThanOrEqual(600);
  expect(body.weight).toBeLessThan(600);
});

test("EDIT-001: 同じ内容の a.txt では見出しと強調が本文と同じ書式で出る", async ({ page }) => {
  await openEditor(page, "a.txt", emphasisDoc);
  const body = await styleOf(page, "と本文");
  expect(await styleOf(page, "見出し")).toEqual(body);
  expect(await styleOf(page, "強調")).toEqual(body);
});

test("EDIT-002: 一\\n二\\n三 の 3 行の文書では左に 1・2・3 の行番号が出る", async ({ page }) => {
  await openEditor(page, "a.md", "一\n二\n三");
  await expect.poll(() => visibleLineNumbers(page)).toEqual(["1", "2", "3"]);
  // 行番号は本文の左に出る。
  const [gutter, text] = await Promise.all([
    page.locator(".cm-lineNumbers").boundingBox(),
    page.locator(".cm-content").boundingBox(),
  ]);
  expect(gutter!.x + gutter!.width).toBeLessThanOrEqual(text!.x + 1);
});

test("EDIT-003: あいう と打って Cmd+Z で消え、Cmd+Shift+Z で戻る", async ({ page }) => {
  await openEditor(page, "a.txt", "");
  const text = () => page.evaluate(() => window.__editor!.text());

  await page.locator(".cm-content").click();
  await page.keyboard.insertText("あいう");
  await expect.poll(text).toBe("あいう");

  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(text).toBe("");

  // Shift を押した文字は KeyZ で送る。"Shift+z" だと key が小文字の z のまま届き、実際のキーボードと違って
  // Linux（Ctrl）では CodeMirror が Ctrl-z（取り消し）と読む。KeyZ なら key は Z になり、mac でも Linux でもやり直しになる。
  await page.keyboard.press("ControlOrMeta+Shift+KeyZ");
  await expect.poll(text).toBe("あいう");
});

test("EDIT-007: りんご を 3 か所含む文書で Cmd+F に りんご を入れると 3 か所が強調され、Enter で次の一致に移る", async ({
  page,
}) => {
  const content = "りんご a りんご b りんご\n";
  await openEditor(page, "a.md", content);

  await page.keyboard.press("ControlOrMeta+f");
  const search = page.getByPlaceholder("検索", { exact: true });
  await expect(search).toBeFocused();
  await search.fill("りんご");
  // 欄は（CodeMirror の既定の欄と同じく）キーを離したときに検索を始める。fill はキーを押さないので、
  // 打ち終えたときと同じくキーを 1 つ押して離す（End は欄の内容を変えない）。
  await search.press("End");

  await expect(page.locator(".cm-content .cm-searchMatch")).toHaveCount(3);

  const selectionFrom = () =>
    page.evaluate(() => window.__editor!.handle.view.state.selection.main.from);
  const before = await selectionFrom();
  await search.press("Enter");
  const first = content.indexOf("りんご", before);
  await expect.poll(selectionFrom).toBe(first);
  await search.press("Enter");
  await expect.poll(selectionFrom).toBe(content.indexOf("りんご", first + 1));
});

const headingDoc = "# 見出し1\n\n## 見出し2\n\n本文\n";

for (const name of ["a.md", "A.MD", "b.markdown"]) {
  test(`EDIT-008: ${name} では見出し1・見出し2 が太字で、本文の 1.6 倍・1.4 倍の大きさになる`, async ({
    page,
  }) => {
    await openEditor(page, name, headingDoc);
    // 遅い CI では構文の解析が表示の後に終わることがあるので、1 回読んで決めず、書式が付くまで条件で待つ。
    await expect
      .poll(async () => {
        const body = await styleOf(page, "本文");
        const h1 = await styleOf(page, "見出し1");
        const h2 = await styleOf(page, "見出し2");
        return {
          h1Bold: h1.weight >= 600,
          h2Bold: h2.weight >= 600,
          bodyBold: body.weight >= 600,
          h1Ratio: Math.round((h1.size / body.size) * 100) / 100,
          h2Ratio: Math.round((h2.size / body.size) * 100) / 100,
        };
      })
      .toEqual({ h1Bold: true, h2Bold: true, bodyBold: false, h1Ratio: 1.6, h2Ratio: 1.4 });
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

test("FILE-120: a.json はその内容がハイライトなしで出る（Markdown の書式も付かない）", async ({
  page,
}) => {
  await openEditor(page, "a.json", '{"a": 1}\n');
  await expect(page.locator(".cm-content")).toContainText('{"a": 1}');
  // 文字はどれも行の要素の直下にあり、書式の付いた要素で包まれていない。
  const wrapped = await page.evaluate(() => {
    const content = document.querySelector(".cm-content");
    if (!content) throw new Error("エディタの本文が見つからない");
    const walker = document.createTreeWalker(content, NodeFilter.SHOW_TEXT);
    const found: string[] = [];
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (node.textContent && !node.parentElement?.classList.contains("cm-line")) {
        found.push(node.textContent);
      }
    }
    return found;
  });
  expect(wrapped).toEqual([]);

  // Markdown の見出しと同じ並びの内容でも、a.json では見出しにならない。
  await openEditor(page, "a.json", headingDoc);
  const body = await styleOf(page, "本文");
  expect(await styleOf(page, "見出し1")).toEqual(body);
  expect(await styleOf(page, "見出し2")).toEqual(body);
});

test("EDIT-048: 一\\n二\\n三\\n の文書では行番号 1・2・3・4 が出て、末尾（4 行目の空の行）にカーソルを置くと下端の欄が 行 4、列 1 になる", async ({
  page,
}) => {
  const tabs = new FakeTabs([{ name: "a.md", content: "一\n二\n三\n" }]);
  await tabs.attach(page);
  await page.goto("/");
  await expect(page.locator(".cm-content")).toContainText("三");
  await expect.poll(() => visibleLineNumbers(page)).toEqual(["1", "2", "3", "4"]);

  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await expect(
    page.locator(".document-status").getByText("行 4、列 1", { exact: true }),
  ).toBeVisible();
  // MCP の `read_document` の `lineCount` が 3 になることは crates/with-editor-core/tests/acceptance/line_endings.rs で確かめる。
});

test("EDIT-048: 一\\n二\\n三 の文書では行番号は 1・2・3 だけが出る", async ({ page }) => {
  await openEditor(page, "a.md", "一\n二\n三");
  await expect.poll(() => visibleLineNumbers(page)).toEqual(["1", "2", "3"]);
});

test("EDIT-048: 空の文書では行番号 1 だけが出る", async ({ page }) => {
  await openEditor(page, "a.md", "");
  await expect.poll(() => visibleLineNumbers(page)).toEqual(["1"]);
});

test("EDIT-023: Cmd+F だけを押したときは、入力が空の検索の欄に「検索」と出て、置換の欄は出ない", async ({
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

// 名称未設定の文書（docs/spec/files.md の「新しく作る」）。名前に拡張子がないので IPC を使わない入口では開けず、
// 入口は本番と同じ `/`（ラベル `window-1`）にして、本体（タブの並び・正本）は e2e/support/fake-tabs.ts で模す。
// 「Cmd+N」は本体が `path: null`・`name: "名称未設定"` のタブを足すこと、最初の保存で n.txt にしたことは本体がタブの
// 名前とパスを変えて `document-tabs` を送ることに読み替える。

test("EDIT-034: Cmd+N で開いた 名称未設定 に # 見出し と打つと a.md の見出しと同じく太字で大きく出て、最初の保存で n.txt にするとハイライトされなくなる", async ({
  page,
}) => {
  const tabs = new FakeTabs([{ name: "a.md", content: "# 見出し\n本文\n" }]);
  await tabs.attach(page);
  await page.goto("/");
  await expect(page.locator(".cm-content")).toContainText("# 見出し");
  const markdownHeading = await styleOf(page, "見出し");
  const plain = await styleOf(page, "本文");
  expect(markdownHeading.weight).toBeGreaterThanOrEqual(600);
  expect(markdownHeading.size).toBeGreaterThan(plain.size);

  const id = await tabs.open({ name: "名称未設定", path: null, content: "" });
  await expect(
    page.locator(".document-tab-bar").getByRole("tab", { name: /^名称未設定( |$)/ }),
  ).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".cm-content")).not.toContainText("見出し");
  await page.locator(".cm-content").click();
  await page.keyboard.insertText("# 見出し");
  await expect.poll(() => tabs.content(id)).toBe("# 見出し");

  await expect.poll(() => styleOf(page, "見出し")).toEqual(markdownHeading);

  await tabs.firstSave(id, "n.txt");
  await expect(
    page.locator(".document-tab-bar").getByRole("tab", { name: /^n\.txt( |$)/ }),
  ).toBeVisible();
  await expect.poll(() => styleOf(page, "見出し")).toEqual(plain);
  expect((await styleOf(page, "見出し")).weight).toBeLessThan(600);
  await expect(page.locator(".cm-content")).toContainText("# 見出し");
});

// EDIT-035 は Tab でフォーカスがエディタの外へ出ないことも確かめるので、ほかの欄のある文書のウィンドウ
// （e2e/fixtures/document-window.html。本体は e2e/support/fake-canonical.ts で模す）で確かめる。
async function openDocumentWindow(page: Page, content: string): Promise<FakeCanonical> {
  const canonical = new FakeCanonical(content);
  await canonical.attach(page, "window-1");
  await page.goto("/e2e/fixtures/document-window.html");
  await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
  await expect(page.locator(".cm-content")).toContainText(content.split("\n")[0]);
  return canonical;
}

async function placeCaret(page: Page, anchor: number, head = anchor): Promise<void> {
  await page.locator(".cm-content").click();
  await page.evaluate(
    ([anchor, head]) => {
      const view = window.__documentWindow!.editor.view;
      view.dispatch({ selection: { anchor, head } });
      view.focus();
    },
    [anchor, head] as const,
  );
}

const editorHasFocus = (page: Page): Promise<boolean> =>
  page.evaluate(() => window.__documentWindow!.editor.view.hasFocus);

test("EDIT-035: ab\\n の a の後ろで Tab を押すと a\\tb\\n になりフォーカスはエディタに残る。ab を選んで Tab を押すと \\t\\n になる", async ({
  page,
}) => {
  const canonical = await openDocumentWindow(page, "ab\n");

  await placeCaret(page, 1);
  await page.keyboard.press("Tab");
  await expect.poll(() => canonical.content()).toBe("a\tb\n");
  expect(await editorHasFocus(page)).toBe(true);
  await expect(page.locator(".cm-content")).toBeFocused();

  // 元に戻して、ab を選んでから Tab。
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => canonical.content()).toBe("ab\n");
  await placeCaret(page, 0, 2);
  await page.keyboard.press("Tab");
  await expect.poll(() => canonical.content()).toBe("\t\n");
  expect(await editorHasFocus(page)).toBe(true);
});

// 色（docs/spec/editor.md の「色」）。Chromium は CSS のシステムの色（`-apple-system-*`）を受け付けないので、
// 「システムの色を使えないとき」の色で出る。入口は本番と同じ `/`（ラベル `window-1`）にして、画面全体の色の
// 決まりのもとで確かめる。macOS の外観は prefers-color-scheme（page.emulateMedia）で模す。
// エディタの背景は、エディタ（`.cm-editor`）から外側へたどって最初に透明でない背景とする。

interface EditorColors {
  background: string;
  text: string;
  link: string;
  linkUnderline: boolean;
}

async function editorColors(page: Page): Promise<EditorColors> {
  return page.evaluate(() => {
    const transparent = (c: string) => c === "transparent" || c === "rgba(0, 0, 0, 0)";
    let background = "<背景がない>";
    for (let el: Element | null = document.querySelector(".cm-editor"); el; el = el.parentElement) {
      const bg = getComputedStyle(el).backgroundColor;
      if (!transparent(bg)) {
        background = bg;
        break;
      }
    }
    const content = document.querySelector(".cm-content");
    if (!content) throw new Error("エディタの本文が見つからない");
    const innermost = (needle: string): Element => {
      const walker = document.createTreeWalker(content, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        if (node.textContent?.includes(needle) && node.parentElement) return node.parentElement;
      }
      throw new Error(`表示の中に見つからない: ${needle}`);
    };
    const body = innermost("本文の行");
    const link = innermost("リンク");
    let linkUnderline = false;
    for (let el: Element | null = link; el && el !== content; el = el.parentElement) {
      if (getComputedStyle(el).textDecorationLine.includes("underline")) linkUnderline = true;
    }
    return {
      background,
      text: getComputedStyle(body).color,
      link: getComputedStyle(link).color,
      linkUnderline,
    };
  });
}

test("EDIT-036: Chromium で [リンク](https://example.com) を含む a.md を開くと、リンクは #2563eb で下線付き、背景 #ffffff・本文 #1f2328。ダークにすると開き直さずに背景 #0d1117・本文 #e6edf3 になり、リンクは #2563eb のまま", async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: "light" });
  const tabs = new FakeTabs([
    { name: "a.md", content: "本文の行\n\n[リンク](https://example.com)\n" },
  ]);
  await tabs.attach(page);
  await page.goto("/");
  await expect(page.locator(".cm-content")).toContainText("[リンク](https://example.com)");

  await expect
    .poll(() => editorColors(page))
    .toEqual({
      background: "rgb(255, 255, 255)",
      text: "rgb(31, 35, 40)",
      link: "rgb(37, 99, 235)",
      linkUnderline: true,
    });

  await page.emulateMedia({ colorScheme: "dark" });
  await expect
    .poll(() => editorColors(page))
    .toEqual({
      background: "rgb(13, 17, 23)",
      text: "rgb(230, 237, 243)",
      link: "rgb(37, 99, 235)",
      linkUnderline: true,
    });
  // 開き直していない（文書は同じまま出ている）。
  await expect(page.locator(".cm-content")).toContainText("本文の行");
});
