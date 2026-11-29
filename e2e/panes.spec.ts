import { expect, type Locator, type Page, test } from "@playwright/test";
import { FakeCanonical } from "./support/fake-canonical";
import { FakeFolder, file, folder } from "./support/fake-folder";
import { FakeTabs } from "./support/fake-tabs";
import { emitEvent } from "./support/mock-ipc";

// 欄を移る（F6）（docs/spec/app.md の「欄を移る（F6）」。APP-097〜APP-099）の、文書のウィンドウの側の受け入れテスト。
// 画面を Vite で起動する。ファイルだけの文書のウィンドウは e2e/fixtures/document-window.html（本体は
// e2e/support/fake-canonical.ts）、フォルダのウィンドウは本番と同じ `/`（本体は e2e/support/fake-folder.ts）で模す。
// 帯は本体が知らせる `document-save-status` の `missing`（ファイルが見つかりません）、右の欄はメニューの
// 「表示」の「エージェントの編集」（本体がウィンドウに送る `menu-agent-edits`）、プレビューは「プレビューを横に表示」
// （`menu-preview-split`）、サイドバーを隠すのは `folder-sidebar` で模す。VoiceOver が F6 で移った欄を読むことは
// docs/manual-tests/agent-edits.md で手で確かめる。待ちは要素の状態で待ち、実時間では待たない。

test.use({ viewport: { width: 1200, height: 800 } });

const FOCUS_RING = "rgb(37, 99, 235)";

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** タブの列の `name` のタブ（右の欄の切り替えの tab とは分ける）。 */
function documentTab(page: Page, name: string): Locator {
  return page
    .getByRole("tablist")
    .first()
    .getByRole("tab", { name: new RegExp(`^${escapeRegExp(name)}( |$)`) });
}

/** 右の欄の上端の切り替えの、`name` の tab。 */
const switcher = (page: Page, name: string): Locator =>
  page.getByRole("tablist", { name: "右の欄" }).getByRole("tab", { name, exact: true });

/** 下端の欄の文字コードの要素。 */
const encoding = (page: Page): Locator => page.getByRole("button", { name: /^文字コード: / });

const editorContent = (page: Page): Locator => page.locator(".cm-content");

const editorFocused = (page: Page): Promise<boolean> =>
  editorContent(page).evaluate(
    (el) => el === document.activeElement || el.contains(document.activeElement),
  );

/** フォーカスのある要素の、幅と色と線の種類の outline。 */
function focusedOutline(page: Page): Promise<{ width: string; style: string; color: string }> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement;
    const s = getComputedStyle(el);
    return { width: s.outlineWidth, style: s.outlineStyle, color: s.outlineColor };
  });
}

/** サイドバーのフォーカスの行の title（絶対パス）。サイドバーにフォーカスがなければ null。 */
function sidebarFocusedRow(page: Page): Promise<string | null> {
  return page.evaluate(() => {
    const active = document.activeElement;
    if (!active) return null;
    if (active.getAttribute("role") === "treeitem") return active.getAttribute("title");
    if (active.getAttribute("role") === "tree") {
      const id = active.getAttribute("aria-activedescendant");
      const row = id ? document.getElementById(id) : null;
      return row?.getAttribute("title") ?? null;
    }
    return null;
  });
}

function saveStatus(status: Record<string, unknown>): Record<string, unknown> {
  return {
    dirty: false,
    error: null,
    missing: false,
    invalidEncoding: null,
    externalChange: false,
    ...status,
  };
}

/**
 * タブ `a.md` が 1 つで、帯（ファイルが見つかりません）が 1 つあり、右の欄を出している文書のウィンドウを開き、
 * エディタにフォーカスを置く（APP-097 の前提）。
 */
async function openWindowWithPanes(page: Page): Promise<FakeCanonical> {
  const canonical = new FakeCanonical("一\n二\n");
  await canonical.attach(page, "window-1", {
    document_save_in_place: () => null,
    document_save_as: () => null,
  });
  await page.goto("/e2e/fixtures/document-window.html");
  await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
  await expect(editorContent(page)).toContainText("一");
  await expect(documentTab(page, "a.md")).toBeVisible();

  await emitEvent(page, "document-save-status", saveStatus({ missing: true }));
  await expect(page.getByText("ファイルが見つかりません", { exact: true })).toBeVisible();
  await emitEvent(page, "menu-agent-edits", null);
  await expect(switcher(page, "エージェントの編集")).toHaveAttribute("aria-selected", "true");

  await editorContent(page).click();
  await expect.poll(() => editorFocused(page)).toBe(true);
  return canonical;
}

test("APP-097: タブ・帯・右の欄のあるウィンドウで、エディタから F6 で 右の欄の tab → 文字コード → a.md のタブ → 帯のボタン → エディタ と移り、Shift+F6 で逆に移る。エディタの Tab はタブの文字を入れる", async ({
  page,
}) => {
  const canonical = await openWindowWithPanes(page);
  const bannerButton = page.getByRole("button", { name: "元の場所に保存", exact: true });

  await page.keyboard.press("F6");
  await expect(switcher(page, "エージェントの編集")).toBeFocused();
  await page.keyboard.press("F6");
  await expect(encoding(page)).toBeFocused();
  await page.keyboard.press("F6");
  await expect(documentTab(page, "a.md")).toBeFocused();
  await page.keyboard.press("F6");
  await expect(bannerButton).toBeFocused();
  await page.keyboard.press("F6");
  await expect.poll(() => editorFocused(page)).toBe(true);

  // 逆の順。
  await page.keyboard.press("Shift+F6");
  await expect(bannerButton).toBeFocused();
  await page.keyboard.press("Shift+F6");
  await expect(documentTab(page, "a.md")).toBeFocused();
  await page.keyboard.press("Shift+F6");
  await expect(encoding(page)).toBeFocused();
  await page.keyboard.press("Shift+F6");
  await expect(switcher(page, "エージェントの編集")).toBeFocused();
  await page.keyboard.press("Shift+F6");
  await expect.poll(() => editorFocused(page)).toBe(true);

  // エディタの中の Tab は、タブの文字を入れてフォーカスはエディタに残る。
  await page.evaluate(() => {
    const view = window.__documentWindow!.editor.view;
    view.dispatch({ selection: { anchor: 1 } });
  });
  await page.keyboard.press("Tab");
  await expect.poll(() => canonical.content()).toBe("一\t\n二\n");
  expect(await editorFocused(page)).toBe(true);
});

test("APP-098: サイドバーとプレビューを出したフォルダのウィンドウで、エディタから F6 で プレビュー → 文字コード → サイドバーの行 → a.md のタブ → エディタ と移る。サイドバーを隠すと 文字コード の次は a.md のタブ", async ({
  page,
}) => {
  const root = "/Users/u/notes";
  const tabs = new FakeTabs([{ name: "a.md", path: `${root}/a.md`, content: "# 見出し\n" }]);
  const fake = new FakeFolder(tabs, root, "notes", {
    [root]: [folder("sub"), file("a.md"), file("b.txt")],
  });
  await fake.attach(page);
  await page.goto("/");
  const tree = page.getByRole("tree", { name: "notes" });
  await expect(tree).toBeVisible();
  await expect(editorContent(page)).toContainText("見出し");

  await emitEvent(page, "menu-preview-split", null);
  const preview = page.getByRole("region", { name: "プレビュー", exact: true });
  await expect(preview).toBeVisible();
  // 右の欄は隠れていて、帯はない。
  await expect(page.getByRole("tablist", { name: "右の欄" })).toBeHidden();

  await editorContent(page).click();
  await expect.poll(() => editorFocused(page)).toBe(true);

  await page.keyboard.press("F6");
  await expect(preview).toBeFocused();
  await page.keyboard.press("F6");
  await expect(encoding(page)).toBeFocused();
  await page.keyboard.press("F6");
  // サイドバーのフォーカスの行（前のフォーカスの行がないので、今の文書 a.md の行）。
  // フォーカスの行は、行そのものにフォーカスを置くか、tree にフォーカスを置いて aria-activedescendant で指す。
  await expect.poll(() => sidebarFocusedRow(page)).toBe("/Users/u/notes/a.md");
  await page.keyboard.press("F6");
  await expect(documentTab(page, "a.md")).toBeFocused();
  await page.keyboard.press("F6");
  await expect.poll(() => editorFocused(page)).toBe(true);

  // サイドバーを隠すと、文字コードの次は a.md のタブ。
  await fake.toggleSidebar(false);
  await expect(tree).toBeHidden();
  await editorContent(page).click();
  await page.keyboard.press("F6");
  await expect(preview).toBeFocused();
  await page.keyboard.press("F6");
  await expect(encoding(page)).toBeFocused();
  await page.keyboard.press("F6");
  await expect(documentTab(page, "a.md")).toBeFocused();
});

test("APP-099: F6 で a.md のタブに移ると幅 2px の #2563eb の outline が出て、エディタに戻ったときはエディタに outline は出ない", async ({
  page,
}) => {
  await openWindowWithPanes(page);

  for (let i = 0; i < 3; i++) await page.keyboard.press("F6");
  await expect(documentTab(page, "a.md")).toBeFocused();
  const ring = await focusedOutline(page);
  expect(ring.width).toBe("2px");
  expect(ring.style).not.toBe("none");
  expect(ring.color).toBe(FOCUS_RING);

  await page.keyboard.press("F6");
  await page.keyboard.press("F6");
  await expect.poll(() => editorFocused(page)).toBe(true);
  const editorRing = await focusedOutline(page);
  expect(editorRing.style === "none" || editorRing.width === "0px").toBe(true);
  // エディタの外枠（.cm-editor）にも輪は出ない。
  const outer = await page.locator(".cm-editor").evaluate((el) => {
    const s = getComputedStyle(el);
    return { width: s.outlineWidth, style: s.outlineStyle };
  });
  expect(outer.style === "none" || outer.width === "0px").toBe(true);
});
