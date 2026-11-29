import { expect, type Locator, type Page, test } from "@playwright/test";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent } from "./support/mock-ipc";

// アプリの外での名前の変更・移動を追いかける（docs/spec/files.md の「名前の変更・移動を追いかける」）の、文書のウィンドウの側。
// 文書のウィンドウ（入口は本番と同じ `/`、ラベル `window-1`）を開き、タブと文書は e2e/support/fake-tabs.ts で模す。
// 本体が追いかけたことは、付け替えたタブの並び（`document-tabs` の名前・パス）と知らせ `document-followed`
// （`{ documentId, name }`）に、追いかけなかったこと（ゴミ箱・別のボリューム・ほかの開いている文書のパス）は保存の状態の
// `missing` に読み替える。いつ追いかけるか・パスの変わり方・list_documents・控え・最近使った項目は本体の側
// crates/with-editor-core/tests/acceptance/follow.rs で、Finder とゴミ箱・別のボリュームは docs/manual-tests/files.md で
// 確かめる。知らせが消える 3 秒は実時間で待たず、止めた時計を進める。

const FOLLOWED_B = "ファイルの名前または場所が変わりました: b.md";
const MISSING = "ファイルが見つかりません";

const editor = (page: Page): Locator => page.locator(".cm-content");

/** 読み上げの名前が `name` で始まるタブ（`a.md` と `a.md 未保存` の両方）。 */
function documentTab(page: Page, name: string): Locator {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return page
    .locator(".document-tab-bar")
    .getByRole("tab", { name: new RegExp(`^${escaped}( |$)`) });
}

/** 目に見えているか（不透明度 0・visibility: hidden も見えていないとする）。 */
function shown(locator: Locator): Promise<boolean> {
  return locator.evaluate((el) =>
    el.checkVisibility({ opacityProperty: true, visibilityProperty: true }),
  );
}

async function openWindow(page: Page, files: FakeFile[]): Promise<FakeTabs> {
  await page.clock.install();
  const tabs = new FakeTabs(files);
  await tabs.attach(page);
  await page.goto("/");
  await expect(page.getByRole("tablist").first()).toBeVisible();
  await expect(editor(page)).toContainText(files[files.length - 1].content.split("\n")[0]);
  await page.clock.pauseAt(Date.now() + 60_000);
  return tabs;
}

/** 本体が文書 `id` を `name` に追いかけたことにする（タブを付け替えてから知らせる）。 */
async function followTo(page: Page, tabs: FakeTabs, id: string, name: string): Promise<void> {
  await tabs.rename(id, name, `/Users/u/${name}`);
  await emitEvent(page, "document-followed", { documentId: id, name });
}

function saveStatus(documentId: string, status: Record<string, unknown>): Record<string, unknown> {
  return {
    documentId,
    dirty: false,
    error: null,
    missing: false,
    invalidEncoding: null,
    externalChange: false,
    ...status,
  };
}

test("FILE-217: mv a.md b.md を追いかけると、タブの名前が b.md になり、右下に名前の変更の知らせが出て 3 秒で消え、ファイルが見つかりません の帯は出ない", async ({
  page,
}) => {
  const tabs = await openWindow(page, [{ name: "a.md", content: "一\n" }]);
  const id = tabs.selected()!;
  await tabs.sent();

  await followTo(page, tabs, id, "b.md");

  await expect(documentTab(page, "b.md")).toBeVisible();
  await expect(documentTab(page, "a.md")).toHaveCount(0);
  const toast = page.getByText(FOLLOWED_B, { exact: true });
  await expect(toast).toBeVisible();
  const viewport = page.viewportSize()!;
  const box = (await toast.boundingBox())!;
  expect(box.x).toBeGreaterThan(viewport.width / 2);
  expect(box.y).toBeGreaterThan(viewport.height / 2);
  await expect(page.getByText(MISSING, { exact: true })).toHaveCount(0);
  await expect(editor(page)).toContainText("一");

  await page.clock.runFor(2_900);
  await expect(toast).toBeVisible();
  await page.clock.runFor(200);
  await expect(toast).toBeHidden();
});

test("FILE-219: ゴミ箱に動かされて本体が追いかけなかったとき、ファイルが見つかりません の帯が出て、タブの名前は a.md のまま、名前の変更の知らせは出ない", async ({
  page,
}) => {
  const tabs = await openWindow(page, [{ name: "a.md", content: "一\n" }]);
  const id = tabs.selected()!;
  await tabs.sent();

  await emitEvent(page, "document-save-status", saveStatus(id, { missing: true }));

  await expect(page.getByText(MISSING, { exact: true })).toBeVisible();
  await expect(documentTab(page, "a.md")).toBeVisible();
  await expect(page.getByText(/ファイルの名前または場所が変わりました/)).toHaveCount(0);
});

test("FILE-222: 追記 と打って保存していないまま追いかけると、タブが b.md ● になり、追記 が本文に残る", async ({
  page,
}) => {
  const tabs = await openWindow(page, [{ name: "a.md", content: "一\n" }]);
  const id = tabs.selected()!;
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("追記");
  await expect.poll(() => tabs.content(id)).toBe("一\n追記");
  await tabs.setDirty(id, true);

  await followTo(page, tabs, id, "b.md");

  await expect(documentTab(page, "b.md")).toBeVisible();
  await expect
    .poll(() => shown(documentTab(page, "b.md").getByText("●", { exact: true })))
    .toBe(true);
  await expect(editor(page)).toContainText("追記");
  expect(tabs.content(id)).toBe("一\n追記");
});

test("FILE-228: エージェントが足し人間が打ったあとに追いかけても、Cmd+Z で 人間 だけが消え、エージェント の変更は残る", async ({
  page,
}) => {
  const tabs = await openWindow(page, [{ name: "a.md", content: "一\n" }]);
  const id = tabs.selected()!;
  tabs.agentInsert(id, "エージェント");
  await expect(editor(page)).toContainText("エージェント");
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("人間");
  await expect.poll(() => tabs.content(id)).toBe("一\nエージェント人間");

  await followTo(page, tabs, id, "b.md");
  await expect(documentTab(page, "b.md")).toBeVisible();

  await emitEvent(page, "menu-undo", null);

  await expect.poll(() => tabs.content(id)).toBe("一\nエージェント");
  await expect(editor(page)).not.toContainText("人間");
  await expect(editor(page)).toContainText("エージェント");
});
