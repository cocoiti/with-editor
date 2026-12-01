import { expect, type Locator, type Page, test } from "@playwright/test";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent } from "./support/mock-ipc";
import { agentColor, resetAgentColors } from "./support/fake-agent-colors";

// 本体の色の割り当ては起動ごと。テストごとに起動し直したことにする。
test.beforeEach(() => resetAgentColors());

// 検索と置換（docs/spec/editor.md の「検索」）の、文書のウィンドウの側の受け入れテスト。
// 画面を Vite で起動し、入口は e2e/fixtures/document-window.html（ラベル window-1）。本体（タブの並び・文書ごとの
// 正本と同期）は e2e/support/fake-tabs.ts で模し、MCP の `read_document` に当たる内容は FakeTabs.content で読む。
// エージェントの `insert_text` は、正本に入れた変更と本体が送る記録のイベント（FakeTabs.agentEdit）で模す。
// メニューの「編集」の「検索」の項目（Cmd+F・Cmd+Option+F・Cmd+G・Cmd+Shift+G・Cmd+E）は本体のメニューなので、
// 本体が前にある文書のウィンドウに送るイベント `menu-find`・`menu-find-replace`・`menu-find-next`・
// `menu-find-previous`・`menu-use-selection-for-find` で模す。「取り消す」（Cmd+Z）は `menu-undo`、
// 「プレビューだけを表示」は `menu-preview-only`、「表で表示」「テキストで表示」は `menu-view-table`・`menu-view-text`、
// 「エージェントの編集」は `menu-agent-edits` で模す。欄の中のキー（Enter・Shift+Enter・Cmd+Enter・Esc）は押す。
// OS のメニューの並びと押せるか（APP-088）・ウィンドウの題名は docs/manual-tests/app.md で手で確かめる。
// 待ちは要素の状態で待ち、実時間では待たない。

test.use({ viewport: { width: 1000, height: 700 } });

const FIND = "menu-find";
const FIND_REPLACE = "menu-find-replace";
const FIND_NEXT = "menu-find-next";
const FIND_PREVIOUS = "menu-find-previous";
const USE_SELECTION = "menu-use-selection-for-find";

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** 文書のウィンドウを開き、選んでいるタブの文書の内容が出るまで待つ。 */
async function openWindow(page: Page, files: FakeFile[], selected = 0): Promise<FakeTabs> {
  const fake = new FakeTabs(files, selected);
  await fake.attach(page);
  await page.goto("/e2e/fixtures/document-window.html");
  await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
  const first = files[selected].content.split("\n")[0];
  if (!files[selected].name.endsWith(".csv")) {
    await expect(editor(page)).toContainText(first.slice(0, 20));
  }
  return fake;
}

const editor = (page: Page): Locator => page.locator(".cm-content");
const searchInput = (page: Page): Locator => page.getByPlaceholder("検索", { exact: true });
const replaceInput = (page: Page): Locator => page.getByPlaceholder("置換", { exact: true });
const replaceButton = (page: Page): Locator =>
  page.getByRole("button", { name: "置換", exact: true });
const replaceAllButton = (page: Page): Locator =>
  page.getByRole("button", { name: "すべて置換", exact: true });
const matchCount = (page: Page): Locator => page.locator('.cm-panels [aria-live="polite"]');
const matches = (page: Page): Locator => page.locator(".cm-content .cm-searchMatch");

function tab(page: Page, name: string): Locator {
  return page
    .locator(".document-tab-bar")
    .getByRole("tab", { name: new RegExp(`^${escapeRegExp(name)}( |$)`) });
}

async function selectTab(page: Page, name: string, firstLine: string): Promise<void> {
  await tab(page, name).click();
  await expect(tab(page, name)).toHaveAttribute("aria-selected", "true");
  await expect(editor(page)).toContainText(firstLine);
}

/** 本体のメニューの項目を選んだことにする。 */
async function menu(page: Page, event: string): Promise<void> {
  await emitEvent(page, event, null);
}

/** 選んでいるタブのエディタの選択範囲。 */
function selection(page: Page): Promise<{ from: number; to: number }> {
  return page.evaluate(() => {
    const { from, to } = window.__documentWindow!.editor.view.state.selection.main;
    return { from, to };
  });
}

/** 選んでいるタブのエディタの選択範囲を置き、エディタにフォーカスを移す。 */
async function select(page: Page, anchor: number, head = anchor): Promise<void> {
  await page.evaluate(
    ([a, h]) => {
      const view = window.__documentWindow!.editor.view;
      view.dispatch({ selection: { anchor: a, head: h } });
      view.focus();
    },
    [anchor, head] as const,
  );
  await expect
    .poll(() => selection(page))
    .toEqual({
      from: Math.min(anchor, head),
      to: Math.max(anchor, head),
    });
}

/** 欄の入力欄に `text` を入れる（キーを離したときに検索する欄でも検索が始まるよう、最後に End を押して離す）。 */
async function typeInto(input: Locator, text: string): Promise<void> {
  await input.fill(text);
  await input.press("End");
}

/** `content` の中の `needle` の位置（UTF-16）を先頭から順に返す。 */
function positions(content: string, needle: string): number[] {
  const found: number[] = [];
  for (let i = content.indexOf(needle); i >= 0; i = content.indexOf(needle, i + 1)) found.push(i);
  return found;
}

function range(from: number, length: number): { from: number; to: number } {
  return { from, to: from + length };
}

const APPLES = "りんご a りんご b りんご\n";

// ---------------------------------------------------------------------------------------------

test("EDIT-023: Cmd+Option+F で 検索 の欄の下に 置換 の欄と「置換」「すべて置換」が出て、検索の入力欄にフォーカスがある。別のタブで Cmd+F だけなら置換の欄は出ない", async ({
  page,
}) => {
  await openWindow(page, [
    { name: "a.md", content: "エーのりんご\n" },
    { name: "b.md", content: "ビーのりんご\n" },
  ]);
  await select(page, 0);

  await menu(page, FIND_REPLACE);
  await expect(searchInput(page)).toBeVisible();
  await expect(searchInput(page)).toHaveValue("");
  await expect(searchInput(page)).toBeFocused();
  await expect(replaceInput(page)).toBeVisible();
  await expect(replaceInput(page)).toHaveValue("");
  await expect(replaceButton(page)).toBeVisible();
  await expect(replaceAllButton(page)).toBeVisible();
  // 置換の欄は検索の欄の下に出る。
  const searchBox = (await searchInput(page).boundingBox())!;
  const replaceBox = (await replaceInput(page).boundingBox())!;
  expect(replaceBox.y).toBeGreaterThanOrEqual(searchBox.y + searchBox.height - 1);

  await selectTab(page, "b.md", "ビーのりんご");
  await expect(searchInput(page)).toHaveCount(0);
  await select(page, 0);
  await menu(page, FIND);
  await expect(searchInput(page)).toBeVisible();
  await expect(searchInput(page)).toHaveValue("");
  await expect(searchInput(page)).toBeFocused();
  await expect(replaceInput(page)).toHaveCount(0);
  await expect(replaceButton(page)).toHaveCount(0);
  await expect(replaceAllButton(page)).toHaveCount(0);
});

test("EDIT-024: 3 か所の りんご を「すべて置換」で みかん にすると 3 か所が変わり ● と 一致なし が出て、Cmd+Z 1 回で 3 か所とも戻る。置換の入力欄の Cmd+Enter でも同じ", async ({
  page,
}) => {
  const fake = await openWindow(page, [{ name: "a.md", content: APPLES }]);
  const [id] = fake.ids();
  await select(page, 0);

  await menu(page, FIND_REPLACE);
  await typeInto(searchInput(page), "りんご");
  await typeInto(replaceInput(page), "みかん");
  await expect(matches(page)).toHaveCount(3);
  await replaceAllButton(page).click();

  await expect.poll(() => fake.content(id)).toBe("みかん a みかん b みかん\n");
  await expect(editor(page)).toContainText("みかん a みかん b みかん");
  await expect(tab(page, "a.md").getByText("●", { exact: true })).toBeVisible();
  await expect(tab(page, "a.md")).toHaveAccessibleName(/未保存/);
  await expect(matchCount(page)).toHaveText("一致なし");

  await menu(page, "menu-undo");
  await expect.poll(() => fake.content(id)).toBe(APPLES);
  await expect(editor(page)).toContainText("りんご a りんご b りんご");

  // 置換の入力欄の Cmd+Enter でも、すべての一致を置き換える。
  await replaceInput(page).focus();
  await replaceInput(page).press("ControlOrMeta+Enter");
  await expect.poll(() => fake.content(id)).toBe("みかん a みかん b みかん\n");
  await expect(matchCount(page)).toHaveText("一致なし");
});

test("EDIT-025: 「置換」は 1 か所目を置き換えて 2 か所目を選び、置換の入力欄の Enter で 2 か所目を置き換え、Cmd+Z 1 回で 2 か所目だけ戻る。正規表現の (り)んご を $1-$& にすると り-りんご になる", async ({
  page,
}) => {
  const fake = await openWindow(page, [{ name: "a.md", content: APPLES }]);
  const [id] = fake.ids();
  await select(page, 0);

  await menu(page, FIND_REPLACE);
  await typeInto(searchInput(page), "りんご");
  await typeInto(replaceInput(page), "みかん");
  await replaceButton(page).click();

  const afterFirst = "みかん a りんご b りんご\n";
  await expect.poll(() => fake.content(id)).toBe(afterFirst);
  await expect
    .poll(() => selection(page))
    .toEqual(range(positions(afterFirst, "りんご")[0], "りんご".length));

  await replaceInput(page).press("Enter");
  const afterSecond = "みかん a みかん b りんご\n";
  await expect.poll(() => fake.content(id)).toBe(afterSecond);
  await expect
    .poll(() => selection(page))
    .toEqual(range(positions(afterSecond, "りんご")[0], "りんご".length));

  await menu(page, "menu-undo");
  await expect.poll(() => fake.content(id)).toBe(afterFirst);

  await page.getByRole("checkbox", { name: "正規表現" }).check();
  await typeInto(searchInput(page), "(り)んご");
  await typeInto(replaceInput(page), "$1-$&");
  await replaceAllButton(page).click();
  await expect.poll(() => fake.content(id)).toBe("みかん a り-りんご b り-りんご\n");
});

test("EDIT-026: 12 か所の りんご で ?/12、Enter 3 回で 3/12、ぶどう で 一致なし、空で何も出ず、数の要素は aria-live=polite", async ({
  page,
}) => {
  const content = Array.from({ length: 12 }, (_, i) => `${i + 1} りんご`).join("\n") + "\n";
  await openWindow(page, [{ name: "a.md", content }]);
  await select(page, 0);

  await menu(page, FIND);
  await typeInto(searchInput(page), "りんご");
  await expect(matchCount(page)).toHaveText("?/12");
  await expect(matchCount(page)).toHaveAttribute("aria-live", "polite");
  // 一致の数は検索の入力欄の右に出る。
  const inputBox = (await searchInput(page).boundingBox())!;
  const countBox = (await matchCount(page).boundingBox())!;
  expect(countBox.x).toBeGreaterThanOrEqual(inputBox.x + inputBox.width - 1);

  for (let i = 0; i < 3; i++) await searchInput(page).press("Enter");
  await expect(matchCount(page)).toHaveText("3/12");

  await typeInto(searchInput(page), "ぶどう");
  await expect(matchCount(page)).toHaveText("一致なし");

  await typeInto(searchInput(page), "");
  await expect(matchCount(page)).toHaveText("");
});

test("EDIT-027: Esc で閉じたあと Cmd+G で 2 か所目、Cmd+Shift+G で 1 か所目、もう一度で 3 か所目に移り、検索していないタブの Cmd+G では選択範囲が変わらない", async ({
  page,
}) => {
  const content = "x りんご\ny りんご\nz りんご\n";
  await openWindow(page, [
    { name: "a.md", content },
    { name: "b.md", content: "りんご ビー\nりんご\n" },
  ]);
  const at = positions(content, "りんご").map((p) => range(p, "りんご".length));
  await select(page, 0);

  await menu(page, FIND);
  await typeInto(searchInput(page), "りんご");
  await searchInput(page).press("Enter");
  await expect.poll(() => selection(page)).toEqual(at[0]);
  await searchInput(page).press("Escape");
  await expect(searchInput(page)).toHaveCount(0);

  await menu(page, FIND_NEXT);
  await expect.poll(() => selection(page)).toEqual(at[1]);
  await expect(searchInput(page)).toHaveCount(0);

  await menu(page, FIND_PREVIOUS);
  await expect.poll(() => selection(page)).toEqual(at[0]);
  await menu(page, FIND_PREVIOUS);
  await expect.poll(() => selection(page)).toEqual(at[2]);
  await expect(searchInput(page)).toHaveCount(0);

  // 検索していない b.md では、Cmd+G で選択範囲が変わらない。
  await selectTab(page, "b.md", "りんご ビー");
  await select(page, 4);
  await menu(page, FIND_NEXT);
  await menu(page, FIND_PREVIOUS);
  // 届いたイベントを処理し終えたことを、次の操作（Cmd+F で欄が出る）で確かめてから見る。
  await menu(page, FIND);
  await expect(searchInput(page)).toBeVisible();
  await expect(searchInput(page)).toHaveValue("");
  expect(await selection(page)).toEqual({ from: 4, to: 4 });
});

test("EDIT-028: ばなな を選んで Cmd+E を押すと欄は出ず、Cmd+G で 2 か所目の ばなな が選ばれ、Cmd+F の入力に ばなな が入っている。空の選択の Cmd+E では入力は変わらない", async ({
  page,
}) => {
  const content = "ばなな と りんご と ばなな\n";
  await openWindow(page, [{ name: "a.md", content }]);
  const [first, second] = positions(content, "ばなな");

  await select(page, first, first + "ばなな".length);
  await menu(page, USE_SELECTION);
  await expect(searchInput(page)).toHaveCount(0);
  // フォーカスはエディタに残る。
  await expect(editor(page)).toBeFocused();

  await menu(page, FIND_NEXT);
  await expect.poll(() => selection(page)).toEqual(range(second, "ばなな".length));

  await menu(page, FIND);
  await expect(searchInput(page)).toHaveValue("ばなな");

  // カーソルだけ（空の選択）で Cmd+E を押しても入力は変わらない。
  await select(page, content.indexOf("りんご"));
  await menu(page, USE_SELECTION);
  await expect(searchInput(page)).toHaveValue("ばなな");
  await searchInput(page).press("Escape");
  await expect(searchInput(page)).toHaveCount(0);
  await select(page, content.indexOf("りんご"));
  await menu(page, USE_SELECTION);
  await menu(page, FIND);
  await expect(searchInput(page)).toHaveValue("ばなな");
});

test("EDIT-029: 1 行目の みかん を選んで Cmd+F を押すと入力に みかん が入って全体が選ばれ、2 行にまたがる選択では入力は前のまま", async ({
  page,
}) => {
  const content = "みかん と ぶどう\n二行目\n";
  await openWindow(page, [{ name: "a.md", content }]);
  const inputSelection = () =>
    searchInput(page).evaluate((el) => {
      const input = el as HTMLInputElement;
      return { start: input.selectionStart, end: input.selectionEnd, length: input.value.length };
    });

  await select(page, 0, "みかん".length);
  await menu(page, FIND);
  await expect(searchInput(page)).toHaveValue("みかん");
  await expect(searchInput(page)).toBeFocused();
  await expect.poll(inputSelection).toEqual({ start: 0, end: 3, length: 3 });

  await searchInput(page).press("Escape");
  await expect(searchInput(page)).toHaveCount(0);
  await select(page, content.indexOf("ぶどう"), content.indexOf("二行目") + 2);
  await menu(page, FIND);
  await expect(searchInput(page)).toBeVisible();
  await expect(searchInput(page)).toHaveValue("みかん");
  await expect.poll(inputSelection).toEqual({ start: 0, end: 3, length: 3 });
});

test("EDIT-030: ?/3 が出ている間にエージェントが insert_text で りんご を足すと ?/4 になり、足された箇所も強調される", async ({
  page,
}) => {
  const fake = await openWindow(page, [{ name: "a.md", content: APPLES }]);
  const [id] = fake.ids();
  await select(page, 0);

  await menu(page, FIND);
  await typeInto(searchInput(page), "りんご");
  await expect(matchCount(page)).toHaveText("?/3");
  await expect(matches(page)).toHaveCount(3);

  await emitEvent(page, "agent-session-started", {
    sessionId: "s1",
    name: "claude-code",
    color: agentColor("claude-code"),
    startedAt: "2026-11-28T00:01:00.000Z",
  });
  const index = APPLES.length - 1;
  await fake.agentEdit(id, index, 0, " c りんご", {
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
    tool: "insert_text",
    at: "2026-11-28T00:05:00.000Z",
  });
  await expect.poll(() => fake.content(id)).toBe("りんご a りんご b りんご c りんご\n");

  await expect(matchCount(page)).toHaveText("?/4");
  await expect(matches(page)).toHaveCount(4);
  // 足された 4 か所目（行の最後の りんご）も強調される。
  await expect(matches(page)).toHaveText(["りんご", "りんご", "りんご", "りんご"]);
  const lastMatchEnd = await matches(page)
    .last()
    .evaluate((el) => {
      const line = el.closest(".cm-line")!;
      const after = document.createRange();
      after.setStartAfter(el);
      after.setEnd(line, line.childNodes.length);
      // エージェントのカーソルの札（contenteditable=false）の文字は数えない。
      const rest = document.createElement("div");
      rest.append(after.cloneContents());
      rest.querySelectorAll("[contenteditable=false]").forEach((e) => e.remove());
      return rest.textContent ?? "";
    });
  expect(lastMatchEnd).toBe("");
});

test("EDIT-031: エージェントが insert_text で入れた りんご を「すべて置換」で みかん にすると、その編集は 変更済み になり、一覧に置換の行は増えない", async ({
  page,
}) => {
  const fake = await openWindow(page, [{ name: "a.md", content: "りんご a りんご b\n" }]);
  const [id] = fake.ids();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as unknown as { __IPC_CALLS__: { cmd: string }[] }).__IPC_CALLS__.filter(
            (c) => c.cmd === "agent_edits_connect",
          ).length,
      ),
    )
    .toBeGreaterThan(0);
  await emitEvent(page, "agent-session-started", {
    sessionId: "s1",
    name: "claude-code",
    color: agentColor("claude-code"),
    startedAt: "2026-11-28T00:01:00.000Z",
  });
  const index = "りんご a りんご b".length;
  await fake.agentEdit(id, index, 0, " りんご", {
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
    tool: "insert_text",
    at: "2026-11-28T00:05:00.000Z",
  });
  await expect(editor(page)).toContainText("りんご a りんご b りんご");

  await menu(page, "menu-agent-edits");
  const side = page.getByRole("region", { name: "エージェントの編集" });
  const items = side.getByRole("listitem");
  await expect(items).toHaveCount(1);
  await expect(items.first().getByText("未確認", { exact: true })).toBeVisible();

  await select(page, 0);
  await menu(page, FIND_REPLACE);
  await typeInto(searchInput(page), "りんご");
  await typeInto(replaceInput(page), "みかん");
  await expect(matches(page)).toHaveCount(3);
  await replaceAllButton(page).click();
  await expect.poll(() => fake.content(id)).toBe("みかん a みかん b みかん\n");

  await expect(items.first().getByText("変更済み", { exact: true })).toBeVisible();
  await expect(items).toHaveCount(1);
});

test("EDIT-032: a を 10,000 文字続けた 1 行で a を検索すると ?/9999+ が出て、Enter 1 回で 1/9999+ になる", async ({
  page,
}) => {
  const content = "a".repeat(10_000) + "\n";
  await openWindow(page, [{ name: "a.md", content }]);
  await select(page, 0);

  await menu(page, FIND);
  await typeInto(searchInput(page), "a");
  await expect(matchCount(page)).toHaveText("?/9999+");

  await searchInput(page).press("Enter");
  await expect(matchCount(page)).toHaveText("1/9999+");
});

test("EDIT-033: 「プレビューだけ」の a.md で Cmd+Option+F・Cmd+G・Cmd+E を押しても検索の欄は出ず、検索の入力は変わらない", async ({
  page,
}) => {
  const content = "りんご と みかん\n";
  await openWindow(page, [{ name: "a.md", content }]);
  await select(page, 0);
  await menu(page, FIND);
  await typeInto(searchInput(page), "りんご");
  await searchInput(page).press("Escape");
  await expect(searchInput(page)).toHaveCount(0);
  const mikan = content.indexOf("みかん");
  await select(page, mikan, mikan + "みかん".length);

  await menu(page, "menu-preview-only");
  await expect(page.locator(".cm-editor")).toBeHidden();
  await menu(page, FIND_REPLACE);
  await menu(page, FIND_NEXT);
  await menu(page, FIND_PREVIOUS);
  await menu(page, USE_SELECTION);
  await expect(searchInput(page)).toHaveCount(0);
  await expect(replaceInput(page)).toHaveCount(0);

  await menu(page, "menu-preview-only");
  await expect(page.locator(".cm-editor")).toBeVisible();
  await expect(searchInput(page)).toHaveCount(0);
  // Cmd+G・Cmd+Shift+G で選択範囲は動いていない。
  expect(await selection(page)).toEqual(range(mikan, "みかん".length));
  await select(page, 0);
  await menu(page, FIND);
  await expect(searchInput(page)).toHaveValue("りんご");
  await expect(replaceInput(page)).toHaveCount(0);
});

test("EDIT-033: 表で表示している t.csv で Cmd+Option+F・Cmd+G・Cmd+E を押しても検索の欄は出ず、検索の入力は変わらない", async ({
  page,
}) => {
  const content = "名前,数\nりんご,3\nみかん,2\n";
  await openWindow(page, [{ name: "t.csv", content }]);
  await expect(page.getByRole("grid")).toBeVisible();

  await menu(page, "menu-view-text");
  await expect(editor(page)).toContainText("名前,数");
  await select(page, 0);
  await menu(page, FIND);
  await typeInto(searchInput(page), "りんご");
  await searchInput(page).press("Escape");
  await expect(searchInput(page)).toHaveCount(0);
  const mikan = content.indexOf("みかん");
  await select(page, mikan, mikan + "みかん".length);

  await menu(page, "menu-view-table");
  await expect(page.getByRole("grid")).toBeVisible();
  await menu(page, FIND_REPLACE);
  await menu(page, FIND_NEXT);
  await menu(page, FIND_PREVIOUS);
  await menu(page, USE_SELECTION);
  await expect(searchInput(page)).toHaveCount(0);
  await expect(replaceInput(page)).toHaveCount(0);

  await menu(page, "menu-view-text");
  await expect(editor(page)).toContainText("名前,数");
  await expect(searchInput(page)).toHaveCount(0);
  await select(page, 0);
  await menu(page, FIND);
  await expect(searchInput(page)).toHaveValue("りんご");
  await expect(replaceInput(page)).toHaveCount(0);
});
