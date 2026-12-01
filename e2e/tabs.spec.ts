import { expect, type Locator, type Page, test } from "@playwright/test";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import {
  scrollTop,
  scrollToAbout100,
  visibleLines,
  waitForEditorSettled,
} from "./support/editor-scroll";
import { emitEvent } from "./support/mock-ipc";
import { agentColor, resetAgentColors } from "./support/fake-agent-colors";

// 本体の色の割り当ては起動ごと。テストごとに起動し直したことにする。
test.beforeEach(() => resetAgentColors());

// 文書のウィンドウのタブ（docs/spec/app.md の「タブ」）と、タブで読み替える editor.md・files.md・sync.md・
// agent-edits.md の条件の、画面の側の受け入れテスト。
// 画面を Vite で起動し（入口は本番と同じ `/`、ラベル `window-1`）、本体（タブの並び・文書ごとの正本と同期）は
// e2e/support/fake-tabs.ts で模す。タブの並びを変えるのは本体なので、Cmd+O・メニューの Cmd+W は本体の側で
// タブを変えて `document-tabs` を送ることに読み替える。メニューの「取り消す」（Cmd+Z）は本体がウィンドウに送る
// `menu-undo`、「エージェントの編集」は `menu-agent-edits` で模す。
// 本体の側（並びの規則・閉じる・終了・ファイルへの書き込み）は crates/with-editor-core/tests/acceptance/tabs.rs で、
// OS のウィンドウ・ネイティブのダイアログ・メニュー・ウィンドウの題名は docs/manual-tests/app.md で確かめる。
// 待ちは要素の状態で待ち、実時間では待たない（つなぎ直しの 1 秒は時計を差し替えて進める）。

const WIDTH = 800;
const HEIGHT = 600;
test.use({ viewport: { width: WIDTH, height: HEIGHT } });

const BLUE = "#2563eb";
const RED = "#dc2626";

function rgb(hex: string, alpha?: number): string {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  return alpha === undefined ? `rgb(${r}, ${g}, ${b})` : `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** 文書のウィンドウを開き、選んでいるタブの文書の内容が出るまで待つ。 */
async function openTabs(page: Page, files: FakeFile[], selected?: number): Promise<FakeTabs> {
  const fake = new FakeTabs(files, selected);
  await fake.attach(page);
  await page.goto("/");
  await expect(page.getByRole("tablist")).toBeVisible();
  const shown = files[selected ?? files.length - 1];
  await expect(editor(page)).toContainText(shown.content.split("\n")[0]);
  return fake;
}

const editor = (page: Page): Locator => page.locator(".cm-content");
// 右の欄の切り替え（tablist）と分けるため、タブの列の中だけを見る。
const tabs = (page: Page): Locator => page.locator(".document-tab-bar").getByRole("tab");

/** 読み上げの名前が `name` で始まるタブ（`a.md` と `a.md 未保存` の両方）。 */
function tab(page: Page, name: string): Locator {
  return page.getByRole("tab", { name: new RegExp(`^${escapeRegExp(name)}( |$)`) });
}

function closeButton(page: Page, name: string): Locator {
  return page.getByRole("button", { name: `${name} を閉じる`, exact: true });
}

/** 目に見えているか（不透明度 0・visibility: hidden も見えていないとする）。 */
function shown(locator: Locator): Promise<boolean> {
  return locator.evaluate((el) =>
    el.checkVisibility({ opacityProperty: true, visibilityProperty: true }),
  );
}

/** 左から順の、タブの読み上げの名前。 */
function tabNames(page: Page): Promise<string[]> {
  return tabs(page).evaluateAll((els) => els.map((el) => el.getAttribute("aria-label") ?? ""));
}

/** 選んでいるタブ（aria-selected=true）の読み上げの名前。 */
function selectedTabs(page: Page): Promise<string[]> {
  return tabs(page).evaluateAll((els) =>
    els
      .filter((el) => el.getAttribute("aria-selected") === "true")
      .map((el) => el.getAttribute("aria-label") ?? ""),
  );
}

function ipcCalls(page: Page, cmd: string): Promise<unknown[]> {
  return page.evaluate(
    (c) =>
      (window as unknown as { __IPC_CALLS__: { cmd: string; args: unknown }[] }).__IPC_CALLS__
        .filter((call) => call.cmd === c)
        .map((call) => call.args),
    cmd,
  );
}

/** タブを押して、その文書がエディタに出るまで待つ。 */
async function selectTab(page: Page, name: string, firstLine: string): Promise<void> {
  await tab(page, name).click();
  await expect(tab(page, name)).toHaveAttribute("aria-selected", "true");
  await expect(editor(page)).toContainText(firstLine);
}

const lines200 = Array.from({ length: 200 }, (_, i) => `元の${i + 1}行目`).join("\n") + "\n";

function session(sessionId: string, name: string, minute: number) {
  return {
    sessionId,
    name,
    color: agentColor(name),
    startedAt: `2026-11-28T00:${String(minute).padStart(2, "0")}:00.000Z`,
  };
}

const statusBar = (page: Page): Locator => page.locator(".document-status");
function presenceMark(page: Page, name: string): Locator {
  return statusBar(page)
    .locator("span", { has: page.getByText(name, { exact: true }) })
    .getByText("●", { exact: true });
}
function highlight(page: Page, text: string): Locator {
  return editor(page)
    .locator("span")
    .filter({ hasText: new RegExp(`^${text}$`) })
    .first();
}
const side = (page: Page): Locator => page.getByRole("region", { name: "エージェントの編集" });
const agentRecord = (editId: string, agentName = "claude-code") => ({
  editId,
  sessionId: "s1",
  agentName,
  tool: "replace_text",
  at: "2026-11-28T00:05:00.000Z",
});

// ---------------------------------------------------------------------------------------------

test("APP-037: a.md のウィンドウで b.md を開くと、タブの列に a.md・b.md がこの順に並び、b.md のタブが選ばれて b.md が出る", async ({
  page,
}) => {
  const fake = await openTabs(page, [{ name: "a.md", content: "エーの本文\n" }]);
  await expect(tabs(page)).toHaveCount(1);

  await fake.open({ name: "b.md", content: "ビーの本文\n" });

  await expect.poll(() => tabNames(page)).toEqual(["a.md", "b.md"]);
  await expect(tab(page, "b.md")).toHaveAttribute("aria-selected", "true");
  await expect(tab(page, "a.md")).toHaveAttribute("aria-selected", "false");
  await expect(editor(page)).toContainText("ビーの本文");
  await expect(editor(page)).not.toContainText("エーの本文");
});

test("APP-038: a.md の 5 行目にカーソルを置いてスクロールし、b.md を選んでから a.md に戻ると、カーソルとスクロールの位置が元のとおりになる", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: lines200 },
      { name: "b.md", content: "ビーの本文\n" },
    ],
    0,
  );
  await editor(page)
    .locator(".cm-line", { hasText: /^元の5行目$/ })
    .click();
  await page.keyboard.press("Home");
  // エディタの上でホイールを回してスクロールする。
  await page.mouse.move(WIDTH / 2, HEIGHT / 2);
  await page.mouse.wheel(0, 1500);
  await expect.poll(() => scrollTop(page)).toBeGreaterThan(1000);
  // ホイールのスクロールと CodeMirror の測り直しが終わってから位置を控える。
  await waitForEditorSettled(page);
  const before = await scrollTop(page);
  const linesBefore = await visibleLines(page);

  await selectTab(page, "b.md", "ビーの本文");
  await selectTab(page, "a.md", "元の");
  // 選び直したあとの測り直し（控えた位置へのスクロール）が終わってから確かめる。
  await waitForEditorSettled(page);

  await expect.poll(() => scrollTop(page)).toBeCloseTo(before, 0);
  await expect.poll(() => visibleLines(page)).toEqual(linesBefore);
  // カーソルは 5 行目の行頭のまま（エディタに入力を戻して打つと、そこに入る）。
  await editor(page).focus();
  await page.keyboard.insertText("X");
  await expect.poll(() => fake.content("doc-1").split("\n")[4]).toBe("X元の5行目");
});

test("APP-039: タブ a.md・b.md・c.md で b.md を閉じると c.md が選ばれて出る。続けて c.md を閉じると a.md が選ばれて出る", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: "エー\n" },
      { name: "b.md", content: "ビー\n" },
      { name: "c.md", content: "シー\n" },
    ],
    1,
  );
  const [, b, c] = fake.ids();

  await fake.close(b);
  await expect.poll(() => tabNames(page)).toEqual(["a.md", "c.md"]);
  await expect.poll(() => selectedTabs(page)).toEqual(["c.md"]);
  await expect(editor(page)).toContainText("シー");

  await fake.close(c);
  await expect.poll(() => tabNames(page)).toEqual(["a.md"]);
  await expect.poll(() => selectedTabs(page)).toEqual(["a.md"]);
  await expect(editor(page)).toContainText("エー");
});

test("APP-042: Cmd+Shift+] で右へ・Cmd+Shift+[ で左へ移り、Cmd+1 で 1 つ目、Cmd+9 でいちばん右のタブが選ばれ、Cmd+5 では変わらない", async ({
  page,
}) => {
  await openTabs(
    page,
    [
      { name: "a.md", content: "エー\n" },
      { name: "b.md", content: "ビー\n" },
      { name: "c.md", content: "シー\n" },
    ],
    0,
  );
  await editor(page).click();
  const expectSelected = async (name: string, text: string) => {
    await expect.poll(() => selectedTabs(page)).toEqual([name]);
    await expect(editor(page)).toContainText(text);
  };

  await page.keyboard.press("Meta+Shift+BracketRight");
  await expectSelected("b.md", "ビー");
  await page.keyboard.press("Meta+Shift+BracketRight");
  await expectSelected("c.md", "シー");
  await page.keyboard.press("Meta+Shift+BracketRight");
  await expectSelected("a.md", "エー");
  await page.keyboard.press("Meta+Shift+BracketLeft");
  await expectSelected("c.md", "シー");
  await page.keyboard.press("Meta+Shift+BracketLeft");
  await expectSelected("b.md", "ビー");
  await page.keyboard.press("Meta+1");
  await expectSelected("a.md", "エー");
  await page.keyboard.press("Meta+9");
  await expectSelected("c.md", "シー");
  await page.keyboard.press("Meta+5");
  // Cmd+5 を受けた（本体に頼んだか、何もしなかった）あとも c.md のまま。
  await expect.poll(async () => (await ipcCalls(page, "tab_select_number")).length).toBe(3);
  await expectSelected("c.md", "シー");
  // 打った文字としてエディタに入らない。
  await expect(editor(page)).not.toContainText("]");
  await expect(editor(page)).not.toContainText("5");
});

test("APP-043: x/a.md と y/a.md のタブは「a.md — x」「a.md — y」と出て、フォルダの名前は薄い色になる", async ({
  page,
}) => {
  await openTabs(page, [
    { name: "a.md", path: "/Users/u/x/a.md", content: "エックス\n" },
    { name: "a.md", path: "/Users/u/y/a.md", content: "ワイ\n" },
  ]);

  await expect(tabs(page)).toHaveCount(2);
  // タブに出る名前（読み上げの名前も同じ）。
  await expect(tabs(page).nth(0).getByText("a.md — x", { exact: true })).toBeVisible();
  await expect(tabs(page).nth(1).getByText("a.md — y", { exact: true })).toBeVisible();
  await expect.poll(() => tabNames(page)).toEqual(["a.md — x", "a.md — y"]);
  const folder = tabs(page)
    .nth(0)
    .getByText(/^\s*—\s*x$/);
  // 薄い文字の色（docs/spec/editor.md の「色」。システムの色を使えない Chromium のライトの外観では rgba(60, 60, 67, 0.6)）。
  await expect(folder).toHaveCSS("color", "rgba(60, 60, 67, 0.6)");
  const name = tabs(page).nth(0).getByText("a.md", { exact: true });
  await expect(name).not.toHaveCSS("color", "rgba(60, 60, 67, 0.6)");
});

test("APP-061: a.md に打つと a.md のタブの × の位置に ● が出て、3 秒たっても消えず、Cmd+S で本体が書けたと知らせると消える。選んでいない b.md のタブにはポインタを置いたときだけ × が出る", async ({
  page,
}) => {
  // 「3 秒たっても」は時計を進めて確かめる（実時間で待たない）。
  await page.clock.install();
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: "エー\n" },
      { name: "b.md", content: "ビー\n" },
    ],
    0,
  );
  const [a] = fake.ids();
  const mark = (name: string, text: string) => tab(page, name).getByText(text, { exact: true });
  await expect.poll(() => shown(mark("a.md", "×"))).toBe(true);

  await editor(page).click();
  await page.keyboard.insertText("追記");
  await page.mouse.move(WIDTH / 2, HEIGHT / 2);
  await expect.poll(() => shown(mark("a.md", "●"))).toBe(true);
  expect(await shown(mark("a.md", "×"))).toBe(false);
  // ● は × と同じ位置に出る。
  const button = await closeButton(page, "a.md").boundingBox();
  const dot = await mark("a.md", "●").boundingBox();
  expect(dot!.x).toBeGreaterThanOrEqual(button!.x - 1);
  expect(dot!.x + dot!.width).toBeLessThanOrEqual(button!.x + button!.width + 1);
  // 3 秒たっても消えない（画面は時間で印を消さない。印を消すのは本体が書けたと知らせたとき）。
  await page.clock.runFor(3000);
  expect(await shown(mark("a.md", "●"))).toBe(true);

  // Cmd+S で書けた。
  await fake.setDirty(a, false);
  await expect.poll(() => shown(mark("a.md", "●"))).toBe(false);
  await expect.poll(() => shown(mark("a.md", "×"))).toBe(true);

  // 選んでいない b.md: ポインタを置いたときだけ × が出る。
  expect(await shown(mark("b.md", "×"))).toBe(false);
  await tab(page, "b.md").hover();
  await expect.poll(() => shown(mark("b.md", "×"))).toBe(true);
  await page.mouse.move(WIDTH / 2, HEIGHT / 2);
  await expect.poll(() => shown(mark("b.md", "×"))).toBe(false);
});

test("APP-045: b.md を選んでいる間に a.md に入ったエージェントの編集は、a.md を選ぶと強調され、右の欄の編集の一覧に出る", async ({
  page,
}) => {
  const fake = await openTabs(page, [
    { name: "a.md", content: "古い文\n" },
    { name: "b.md", content: "ビー\n" },
  ]);
  const [a] = fake.ids();
  await expect.poll(() => ipcCalls(page, "agent_edits_connect").then((c) => c.length)).toBe(2);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));

  await fake.agentEdit(a, 0, 3, "新しい文", agentRecord("e1"));
  // b.md を選んでいる間は b.md が出たまま。
  await expect(editor(page)).toContainText("ビー");
  await expect(editor(page)).not.toContainText("新しい文");

  await selectTab(page, "a.md", "新しい文");
  await expect(highlight(page, "新しい文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await emitEvent(page, "menu-agent-edits", null);
  await expect(side(page).getByRole("listitem").filter({ hasText: "新しい文" })).toHaveCount(1);
});

test("APP-046: a.md・b.md の両方に打ってから a.md を選んで Cmd+Z を押すと、a.md で打った文字だけが消え、b.md は変わらない", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: "エー\n" },
      { name: "b.md", content: "ビー\n" },
    ],
    0,
  );
  const [a, b] = fake.ids();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("あ");
  await expect.poll(() => fake.content(a)).toBe("エー\nあ");
  await selectTab(page, "b.md", "ビー");
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("い");
  await expect.poll(() => fake.content(b)).toBe("ビー\nい");

  await selectTab(page, "a.md", "エー");
  await emitEvent(page, "menu-undo", null);

  await expect.poll(() => fake.content(a)).toBe("エー\n");
  await expect(editor(page)).not.toContainText("あ");
  expect(fake.content(b)).toBe("ビー\nい");
});

test("EDIT-013: a.md に あいう と打ってから b.md を選んで Cmd+Z を押しても a.md の あいう は消えず、a.md に戻って Cmd+Z を押すと消える", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: "エー\n" },
      { name: "b.md", content: "ビー\n" },
    ],
    0,
  );
  const [a, b] = fake.ids();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("あいう");
  await expect.poll(() => fake.content(a)).toBe("エー\nあいう");

  await selectTab(page, "b.md", "ビー");
  await emitEvent(page, "menu-undo", null);
  // Cmd+Z を受けたあとも、a.md の あいう は残り、b.md も変わらない。
  await expect(editor(page)).toContainText("ビー");
  expect(fake.content(a)).toBe("エー\nあいう");
  expect(fake.content(b)).toBe("ビー\n");

  await selectTab(page, "a.md", "あいう");
  await emitEvent(page, "menu-undo", null);
  await expect.poll(() => fake.content(a)).toBe("エー\n");
  await expect(editor(page)).not.toContainText("あいう");
});

test("APP-029: 選んでいるタブの文書で あいう と打ち、「取り消す」で消え「やり直す」で戻る。エージェントの編集は戻らず、ほかのタブの文書は変わらない", async ({
  page,
}) => {
  const fake = await openTabs(page, [
    { name: "a.md", content: "エー\n" },
    { name: "b.md", content: "\n" },
  ]);
  const [a, b] = fake.ids();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+Home");
  await page.keyboard.insertText("あいう");
  await expect.poll(() => fake.content(b)).toBe("あいう\n");

  await emitEvent(page, "menu-undo", null);
  await expect.poll(() => fake.content(b)).toBe("\n");
  await emitEvent(page, "menu-redo", null);
  await expect.poll(() => fake.content(b)).toBe("あいう\n");

  fake.agentInsert(b, "AGENT");
  await expect(editor(page)).toContainText("AGENT");
  await emitEvent(page, "menu-undo", null);
  await expect.poll(() => fake.content(b)).toBe("\nAGENT");
  await emitEvent(page, "menu-undo", null);
  await expect(editor(page)).toContainText("AGENT");
  expect(fake.content(b)).toBe("\nAGENT");
  expect(fake.content(a)).toBe("エー\n");
});

test("APP-047: 文書のウィンドウを開いたとき、上端の高さ 36px のタブの列に a.md のタブが 1 つ出る", async ({
  page,
}) => {
  await openTabs(page, [{ name: "a.md", content: "エー\n" }]);

  await expect(tabs(page)).toHaveCount(1);
  await expect.poll(() => tabNames(page)).toEqual(["a.md"]);
  // 上端から 36px がタブの列（下の境の線を含む）で、エディタはその直下から始まる。
  const bar = await page.getByRole("tablist").boundingBox();
  expect(bar!.y).toBe(0);
  expect(bar!.height).toBeGreaterThanOrEqual(35);
  expect(bar!.height).toBeLessThanOrEqual(36);
  expect((await page.locator(".cm-editor").boundingBox())!.y).toBe(36);
  // 1 つだけのときも閉じるボタンがある。
  await expect.poll(() => shown(closeButton(page, "a.md"))).toBe(true);
});

test("APP-050: 右の欄を出してから b.md のタブを選ぶと、右の欄は出たままで b.md の編集の一覧が出る", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: "エーの文\n" },
      { name: "b.md", content: "ビーの文\n" },
    ],
    0,
  );
  const [a, b] = fake.ids();
  await expect.poll(() => ipcCalls(page, "agent_edits_connect").then((c) => c.length)).toBe(2);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));
  await fake.agentEdit(a, 0, 0, "エーの編集", agentRecord("ea"));
  await fake.agentEdit(b, 0, 0, "ビーの編集", agentRecord("eb"));
  await emitEvent(page, "menu-agent-edits", null);
  await expect(side(page)).toBeVisible();
  await expect(side(page).getByRole("listitem").filter({ hasText: "エーの編集" })).toHaveCount(1);

  await selectTab(page, "b.md", "ビーの文");

  await expect(side(page)).toBeVisible();
  await expect(side(page).getByRole("listitem").filter({ hasText: "ビーの編集" })).toHaveCount(1);
  await expect(side(page).getByRole("listitem").filter({ hasText: "エーの編集" })).toHaveCount(0);

  // 隠して a.md に戻っても隠れたまま。
  await emitEvent(page, "menu-agent-edits", null);
  await expect(side(page)).toBeHidden();
  await selectTab(page, "a.md", "エーの文");
  await expect(side(page)).toBeHidden();
});

test("APP-052: b.md を選んでいるときに a.md のタブの閉じるボタンを押すと a.md のタブが閉じ、選んでいるタブは b.md のまま", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: "エー\n" },
      { name: "b.md", content: "ビー\n" },
      { name: "c.md", content: "シー\n" },
    ],
    1,
  );
  const [a] = fake.ids();
  await tab(page, "a.md").hover();

  await closeButton(page, "a.md").click();

  await expect.poll(() => ipcCalls(page, "tab_close")).toEqual([{ documentId: a }]);
  await expect.poll(() => tabNames(page)).toEqual(["b.md", "c.md"]);
  await expect.poll(() => selectedTabs(page)).toEqual(["b.md"]);
  await expect(editor(page)).toContainText("ビー");
  // 閉じるボタンを押しても、閉じるタブを選び直さない。
  expect(await ipcCalls(page, "tab_select")).toEqual([]);
});

test("APP-053: a.md で Cmd+F の検索の欄に りんご を入れて b.md を選ぶと検索の欄は出ず、a.md に戻ると りんご の入ったまま出る", async ({
  page,
}) => {
  await openTabs(
    page,
    [
      { name: "a.md", content: "りんご と みかん\n" },
      { name: "b.md", content: "ビー\n" },
    ],
    0,
  );
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+f");
  const search = page.getByPlaceholder("検索", { exact: true });
  await expect(search).toBeVisible();
  await search.fill("りんご");

  await selectTab(page, "b.md", "ビー");
  await expect(search).toHaveCount(0);

  await selectTab(page, "a.md", "りんご");
  await expect(search).toBeVisible();
  await expect(search).toHaveValue("りんご");
});

test("APP-054: タブの列は tablist・タブは tab で選んでいるタブだけ aria-selected=true。未保存のタブの名前に 未保存 が入り、閉じるボタンは a.md を閉じる。ツールチップに絶対パスが出る", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: "エー\n" },
      { name: "b.md", content: "ビー\n" },
    ],
    0,
  );
  const [a] = fake.ids();
  await expect(page.getByRole("tablist")).toHaveCount(1);
  await expect(tabs(page)).toHaveCount(2);
  await expect(tab(page, "a.md")).toHaveAttribute("aria-selected", "true");
  await expect(tab(page, "b.md")).toHaveAttribute("aria-selected", "false");

  await fake.setDirty(a, true);
  await expect(tab(page, "a.md")).toHaveAccessibleName(/a\.md.*未保存/);
  await expect(tab(page, "b.md")).not.toHaveAccessibleName(/未保存/);
  await expect(closeButton(page, "a.md")).toHaveCount(1);
  await tab(page, "b.md").hover();
  await expect(closeButton(page, "b.md")).toHaveCount(1);

  // ツールチップ（ポインタを置くと出る title）に絶対パス。
  await tab(page, "a.md").hover();
  await expect(tab(page, "a.md")).toHaveAttribute("title", "/Users/u/a.md");
  await expect(tab(page, "b.md")).toHaveAttribute("title", "/Users/u/b.md");
});

test("APP-055: 60 文字の名前のタブは幅 240px で末尾が … で切れ、b.md のタブは幅 120px。入りきらないタブの列は横にスクロールでき、選んだタブが見える位置に出る", async ({
  page,
}) => {
  const longName = `${"n".repeat(57)}.md`;
  expect(longName).toHaveLength(60);
  const fake = await openTabs(
    page,
    [
      { name: longName, content: "長い名前\n" },
      { name: "b.md", content: "ビー\n" },
    ],
    1,
  );
  const width = async (name: string) => (await tab(page, name).boundingBox())!.width;
  await expect.poll(() => width(longName)).toBeCloseTo(240, 0);
  await expect.poll(() => width("b.md")).toBeCloseTo(120, 0);
  // 名前の末尾が … で切れている（全部は入っていない）。
  const nameEl = tab(page, longName).getByText(longName, { exact: true });
  // 名前（またはそれを包む要素）が … で切る指定で、名前が入りきっていない。
  const clipped = await nameEl.evaluate((el) => {
    for (let e: Element | null = el; e && e.getAttribute("role") !== "tab"; e = e.parentElement) {
      if (getComputedStyle(e).textOverflow === "ellipsis" && e.scrollWidth > e.clientWidth) {
        return true;
      }
    }
    return false;
  });
  expect(clipped).toBe(true);

  // 入りきらないほど開く（120px 以上のタブが 12 個で 800px を超える）。
  for (let i = 1; i <= 12; i++) {
    await fake.open({ name: `tab-${String(i).padStart(2, "0")}.md`, content: `本文${i}\n` });
  }
  await expect(tabs(page)).toHaveCount(14);
  const bar = page.getByRole("tablist");
  const scroll = () =>
    bar.evaluate((el) => ({
      overflow: getComputedStyle(el).overflowX,
      scrollable: el.scrollWidth > el.clientWidth,
    }));
  await expect.poll(scroll).toMatchObject({ scrollable: true });
  expect(["auto", "scroll"]).toContain((await scroll()).overflow);
  // ページは横にはみ出さない。
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(WIDTH);

  const inView = (name: string) =>
    tab(page, name).evaluate((el) => {
      const list = el.closest("[role=tablist]")!.getBoundingClientRect();
      const r = el.getBoundingClientRect();
      return r.left >= list.left - 1 && r.right <= list.right + 1;
    });
  // いちばん右のタブ（いま選んでいる）が見える。
  await expect.poll(() => inView("tab-12.md")).toBe(true);
  // 左端のタブを選ぶと、列がそこまで戻る。
  await fake.select(fake.ids()[0]);
  await expect(editor(page)).toContainText("長い名前");
  await expect.poll(() => inView(longName)).toBe(true);
  expect(await inView("tab-12.md")).toBe(false);
});

test("AGENT-013: エージェントの編集がある文書のタブを閉じて同じファイルを開き直したとき、強調と編集の一覧は出ない", async ({
  page,
}) => {
  const fake = await openTabs(page, [
    { name: "b.md", content: "ビー\n" },
    { name: "a.md", content: "一\n" },
  ]);
  const [, a] = fake.ids();
  await expect.poll(() => ipcCalls(page, "agent_edits_connect").then((c) => c.length)).toBe(2);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));
  await fake.agentEdit(a, 2, 0, "追加の文", agentRecord("e1"));
  await expect(highlight(page, "追加の文")).toBeVisible();

  // a.md のタブを閉じ、同じファイルを開き直す（本体の記録は文書を閉じたときに消える）。
  await fake.close(a);
  await expect.poll(() => tabNames(page)).toEqual(["b.md"]);
  const content = fake.content(a);
  await fake.open({ name: "a.md", content });

  await expect(editor(page)).toContainText("追加の文");
  await expect(highlight(page, "追加の文")).toHaveCount(0);
  await emitEvent(page, "menu-agent-edits", null);
  await expect(
    side(page).getByText("エージェントの編集はまだありません", { exact: true }),
  ).toBeVisible();
});

test("AGENT-029・AGENT-056: タブ a.md・b.md を開いた後にセッション A・B を始めると、どちらのタブでも A に #2563eb、B に #dc2626 が付く。B が終わって同じ名前の C を始めると、どちらのタブでも C には B と同じ #dc2626 が付く", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: "エー\n" },
      { name: "b.md", content: "ビー\n" },
    ],
    0,
  );
  const [a, b] = fake.ids();
  await expect.poll(() => ipcCalls(page, "agent_edits_connect").then((c) => c.length)).toBe(2);
  await emitEvent(page, "agent-session-started", session("sa", "agent-a", 1));
  await emitEvent(page, "agent-session-started", session("sb", "agent-b", 2));
  await fake.agentEdit(a, 0, 0, "エーの文", { ...agentRecord("ea", "agent-a"), sessionId: "sa" });
  await fake.agentEdit(b, 0, 0, "ビーの文", { ...agentRecord("eb", "agent-b"), sessionId: "sb" });

  await expect(presenceMark(page, "agent-a")).toHaveCSS("color", rgb(BLUE));
  await expect(presenceMark(page, "agent-b")).toHaveCSS("color", rgb(RED));
  await expect(highlight(page, "エーの文")).toHaveCSS("background-color", rgb(BLUE, 0.18));

  await selectTab(page, "b.md", "ビー");
  await expect(presenceMark(page, "agent-a")).toHaveCSS("color", rgb(BLUE));
  await expect(presenceMark(page, "agent-b")).toHaveCSS("color", rgb(RED));
  await expect(highlight(page, "ビーの文")).toHaveCSS("background-color", rgb(RED, 0.18));

  // AGENT-056: 同じ名前のもとで接続し直したセッションには、前と同じ色を付ける。
  await emitEvent(page, "agent-session-ended", session("sb", "agent-b", 2));
  await expect(statusBar(page).getByText("agent-b", { exact: true })).toHaveCount(0);
  await emitEvent(page, "agent-session-started", session("sc", "agent-b", 3));
  await expect(presenceMark(page, "agent-b")).toHaveCSS("color", rgb(RED));
  await selectTab(page, "a.md", "エー");
  await expect(presenceMark(page, "agent-b")).toHaveCSS("color", rgb(RED));
  await expect(presenceMark(page, "agent-a")).toHaveCSS("color", rgb(BLUE));
});

test("SYNC-012: a.md の 100 行目あたりを見てから b.md を選び、a.md の先頭に 30 行が入ったあとに a.md に戻ると、見えている行が b.md を選ぶ前と同じになる", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: lines200 },
      { name: "b.md", content: "ビー\n" },
    ],
    0,
  );
  const [a] = fake.ids();
  await scrollToAbout100(page, "元の105行目");
  const before = await visibleLines(page);

  await selectTab(page, "b.md", "ビー");
  fake.agentInsert(a, Array.from({ length: 30 }, (_, i) => `挿入${i + 1}`).join("\n") + "\n", 0);
  await expect.poll(() => fake.content(a).startsWith("挿入1\n")).toBe(true);
  await selectTab(page, "a.md", "元の");
  await waitForEditorSettled(page);

  await expect.poll(() => visibleLines(page)).toEqual(before);
});

test("SYNC-007: タブのウィンドウで 100 行目あたりを見ているときに先頭に 30 行が入っても、見えている行の内容が変わらない", async ({
  page,
}) => {
  const fake = await openTabs(page, [
    { name: "b.md", content: "ビー\n" },
    { name: "a.md", content: lines200 },
  ]);
  const [, a] = fake.ids();
  await scrollToAbout100(page, "元の105行目");
  const before = await visibleLines(page);
  const scrollHeight = () =>
    page.evaluate(() => document.querySelector(".cm-scroller")!.scrollHeight);
  const heightBefore = await scrollHeight();

  fake.agentInsert(a, Array.from({ length: 30 }, (_, i) => `挿入${i + 1}`).join("\n") + "\n", 0);
  await expect.poll(scrollHeight).toBeGreaterThan(heightBefore);
  await waitForEditorSettled(page);

  await expect.poll(() => visibleLines(page)).toEqual(before);
});

test("SYNC-013: a.md の同期だけが続けて失敗して帯が出ているとき、b.md を選ぶと帯は出ず b.md に打った文字は正本に入る。a.md に戻ると帯が出る", async ({
  page,
}) => {
  const SYNC_TROUBLE = "本体と同期できません。つなぎ直しています";
  await page.clock.install();
  const fake = new FakeTabs(
    [
      { name: "a.md", content: "エー\n" },
      { name: "b.md", content: "ビー\n" },
    ],
    0,
  );
  await fake.attach(page);
  await page.goto("/");
  await expect(editor(page)).toContainText("エー");
  await page.clock.pauseAt(Date.now() + 60_000);
  const [a, b] = fake.ids();
  const banner = page.getByText(SYNC_TROUBLE);
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  fake.doc(a).failing = true;

  // a.md の送信を続けて 3 回まで失敗させる（打って、つなぎ直しの 1 秒を進める）。
  for (const ch of ["か", "き", "く", "け", "こ"]) {
    if (fake.doc(a).failures >= 3) break;
    const before = fake.doc(a).failures;
    await page.keyboard.insertText(ch);
    await page.clock.runFor(1000);
    await expect.poll(() => fake.doc(a).failures).toBeGreaterThan(before);
  }
  await expect(banner).toBeVisible();

  await selectTab(page, "b.md", "ビー");
  await expect(banner).toBeHidden();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("び");
  await expect.poll(() => fake.content(b)).toBe("ビー\nび");
  await expect(banner).toBeHidden();

  await selectTab(page, "a.md", "エー");
  await expect(banner).toBeVisible();
  expect(fake.content(a)).toBe("エー\n");
});

test("FILE-060: b.md を選んでいるときにエージェントが a.md を編集した直後、a.md のタブに ● が出て、b.md のタブには出ない", async ({
  page,
}) => {
  const fake = await openTabs(page, [
    { name: "a.md", content: "エー\n" },
    { name: "b.md", content: "ビー\n" },
  ]);
  const [a] = fake.ids();
  await page.mouse.move(WIDTH / 2, HEIGHT / 2);

  fake.agentInsert(a, "追加");
  await fake.setDirty(a, true);

  const mark = (name: string) => tab(page, name).getByText("●", { exact: true });
  await expect.poll(() => shown(mark("a.md"))).toBe(true);
  expect(await shown(mark("b.md"))).toBe(false);
  await expect(tab(page, "b.md")).toHaveAttribute("aria-selected", "true");
  await expect(editor(page)).toContainText("ビー");
});

// ---- 保存のあとの取り消しの履歴・エージェントの編集の記録（editor.md の EDIT-014・EDIT-015、agent-edits.md の AGENT-030・AGENT-031） ----
// Cmd+S で書くのは本体で、画面は書けたあとの保存の状態（タブの ● が消える）を受け取るだけなので、「Cmd+S で保存する」は本体が
// 未保存の印を消したこと（FakeTabs.setDirty）に、「Cmd+W で「保存しない」を押して閉じる」は本体がタブを閉じたことに読み替える。

test("EDIT-014: a.md に x と打って Cmd+S で保存したあとに Cmd+Z を押すと x が消え、本体が未保存にするとタブに ● が出る", async ({
  page,
}) => {
  const fake = await openTabs(page, [{ name: "a.md", content: "一\n" }]);
  const [a] = fake.ids();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("x");
  await expect.poll(() => fake.content(a)).toBe("一\nx");
  await fake.setDirty(a, false);
  await expect(tab(page, "a.md")).toHaveAttribute("aria-label", "a.md");

  await emitEvent(page, "menu-undo", null);

  await expect.poll(() => fake.content(a)).toBe("一\n");
  await expect(editor(page)).not.toContainText("x");
  await fake.setDirty(a, true);
  await expect(tab(page, "a.md")).toHaveAttribute("aria-label", /未保存/);
});

test("EDIT-015: 保存してもう一度打ってから「保存しない」で閉じ、開き直して Cmd+Z を押しても文書は変わらない", async ({
  page,
}) => {
  const fake = await openTabs(page, [
    { name: "b.md", content: "ビー\n" },
    { name: "a.md", content: "一\n" },
  ]);
  const [, a] = fake.ids();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("x");
  await expect.poll(() => fake.content(a)).toBe("一\nx");
  await fake.setDirty(a, false);
  await page.keyboard.insertText("y");
  await expect.poll(() => fake.content(a)).toBe("一\nxy");

  await fake.close(a);
  await expect.poll(() => tabNames(page)).toEqual(["b.md"]);
  // ファイルは保存した内容のまま。
  const reopened = await fake.open({ name: "a.md", content: "一\nx" });
  await expect(editor(page)).toContainText("x");
  await editor(page).click();
  await emitEvent(page, "menu-undo", null);

  await expect(editor(page)).toContainText("x");
  expect(fake.content(reopened)).toBe("一\nx");
});

test("AGENT-030: エージェントの 新しい文 と人間の x を Cmd+S で保存したあとも、強調と一覧が残り、「取り消す」で 新しい文 が消える", async ({
  page,
}) => {
  const fake = await openTabs(page, [{ name: "a.md", content: "一\n" }]);
  const [a] = fake.ids();
  await expect.poll(() => ipcCalls(page, "agent_edits_connect").then((c) => c.length)).toBe(1);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));
  await fake.agentEdit(a, 2, 0, "新しい文", agentRecord("e1"));
  await expect(highlight(page, "新しい文")).toBeVisible();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("x");
  await expect.poll(() => fake.content(a)).toBe("一\n新しい文x");

  await fake.setDirty(a, false);

  await expect(highlight(page, "新しい文")).toBeVisible();
  await emitEvent(page, "menu-agent-edits", null);
  const item = side(page).getByRole("listitem").filter({ hasText: "新しい文" });
  await expect(item).toHaveCount(1);
  await item.getByRole("button", { name: "取り消す", exact: true }).click();
  await expect.poll(() => fake.content(a)).toBe("一\nx");
  await fake.setDirty(a, true);
  await expect(tab(page, "a.md")).toHaveAttribute("aria-label", /未保存/);
});

test("AGENT-031: 保存のあとに「保存しない」で閉じて開き直すと、エージェントの編集の一覧は空で、強調も出ない", async ({
  page,
}) => {
  const fake = await openTabs(page, [
    { name: "b.md", content: "ビー\n" },
    { name: "a.md", content: "一\n" },
  ]);
  const [, a] = fake.ids();
  await expect.poll(() => ipcCalls(page, "agent_edits_connect").then((c) => c.length)).toBe(2);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));
  await fake.agentEdit(a, 2, 0, "新しい文", agentRecord("e1"));
  await expect(highlight(page, "新しい文")).toBeVisible();
  await fake.setDirty(a, false);

  await fake.close(a);
  await expect.poll(() => tabNames(page)).toEqual(["b.md"]);
  await fake.open({ name: "a.md", content: "一\n新しい文" });

  await expect(editor(page)).toContainText("新しい文");
  await expect(highlight(page, "新しい文")).toHaveCount(0);
  await emitEvent(page, "menu-agent-edits", null);
  await expect(
    side(page).getByText("エージェントの編集はまだありません", { exact: true }),
  ).toBeVisible();
});

// ---- 選んでいないタブの印（docs/spec/agent-edits.md の「選んでいないタブの印」。AGENT-039〜AGENT-043 の画面の側） ----
// エージェントの編集は本体が送る記録のイベント `agent-edit-added`（`documentId` 付き。FakeTabs.agentEdit）で、
// アプリの外の編集は名前 アプリの外・ツール名 ファイルの変更・セッションなし・external の記録で模す。
// 読み取りのツール・エラーになった呼び出しで本体が記録のイベントを送らないことは
// crates/with-editor-core/tests/acceptance/agent_edits.rs（AGENT-040）で確かめる。
// 「ウィンドウが前面にない」は、本体がウィンドウに送る `tauri://blur` と、ページの blur で模す。

const GRAY = "#4b5563";

/**
 * タブ `name` の名前の左に出ている丸（目に見えていて、直径 8px で角が丸いもの）。なければ null。
 * 位置は名前の左端と比べる。
 */
function tabMark(page: Page, name: string) {
  return tab(page, name).evaluate((tabEl, tabName) => {
    const nameEl = Array.from(tabEl.querySelectorAll("*")).find(
      (e) => e.children.length === 0 && e.textContent === tabName,
    ) as HTMLElement | undefined;
    const nameLeft = nameEl ? nameEl.getBoundingClientRect().left : Infinity;
    for (const el of Array.from(tabEl.querySelectorAll("*")) as HTMLElement[]) {
      if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      const r = el.getBoundingClientRect();
      if (Math.abs(r.width - 8) > 0.5 || Math.abs(r.height - 8) > 0.5) continue;
      const style = getComputedStyle(el);
      const radius = style.borderTopLeftRadius;
      const round = radius === "50%" || parseFloat(radius) >= 4;
      if (!round) continue;
      return {
        color: style.backgroundColor,
        title: el.getAttribute("title") ?? "",
        leftOfName: r.right <= nameLeft + 0.5,
        gap: nameLeft - r.right,
      };
    }
    return null;
  }, name);
}

/** タブ `name` の丸にポインタを置き、ツールチップ（title）の文を返す。 */
async function hoverTabMark(page: Page, name: string): Promise<string> {
  const box = await tab(page, name).evaluate((tabEl) => {
    for (const el of Array.from(tabEl.querySelectorAll("*")) as HTMLElement[]) {
      if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      const r = el.getBoundingClientRect();
      if (Math.abs(r.width - 8) <= 0.5 && Math.abs(r.height - 8) <= 0.5) {
        return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
      }
    }
    return null;
  });
  expect(box).not.toBeNull();
  await page.mouse.move(box!.x, box!.y);
  // ポインタの下の要素から、いちばん近い title（ツールチップの文）。
  return page.evaluate(({ x, y }) => {
    for (let e = document.elementFromPoint(x, y); e; e = e.parentElement) {
      const t = e.getAttribute("title");
      if (t) return t;
    }
    return "";
  }, box!);
}

async function twoTabsWithB(page: Page): Promise<{ fake: FakeTabs; a: string; b: string }> {
  const fake = await openTabs(page, [
    { name: "a.md", content: "エー\n" },
    { name: "b.md", content: "ビー\n" },
  ]);
  const [a, b] = fake.ids();
  await expect.poll(() => ipcCalls(page, "agent_edits_connect").then((c) => c.length)).toBe(2);
  await expect(tab(page, "b.md")).toHaveAttribute("aria-selected", "true");
  return { fake, a, b };
}

const editRecord = (editId: string, sessionId: string, agentName: string) => ({
  editId,
  sessionId,
  agentName,
  tool: "insert_text",
  at: "2026-11-28T00:05:00.000Z",
});

test("AGENT-039: b.md を選んでいる間に claude-code が a.md を編集すると、a.md のタブの名前の左に claude-code の色の 8px の丸と読み上げの エージェントの編集あり が出て、丸に claude-code が編集しました と出る。a.md を押すと消える", async ({
  page,
}) => {
  const { fake, a } = await twoTabsWithB(page);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));
  expect(await tabMark(page, "a.md")).toBeNull();
  await expect(tab(page, "a.md")).not.toHaveAccessibleName(/エージェントの編集あり/);

  await fake.agentEdit(a, 0, 0, "追加", editRecord("e1", "s1", "claude-code"));

  await expect(tab(page, "a.md")).toHaveAccessibleName(/^a\.md.*エージェントの編集あり/);
  await expect.poll(() => tabMark(page, "a.md")).not.toBeNull();
  const mark = (await tabMark(page, "a.md"))!;
  // claude-code はこの文書で 1 番目に始まったセッションなので #2563eb。
  expect(mark.color).toBe(rgb(BLUE));
  expect(mark.leftOfName).toBe(true);
  expect(mark.gap).toBeCloseTo(6, 0);
  // 選んでいるタブはそのまま。
  await expect(tab(page, "b.md")).toHaveAttribute("aria-selected", "true");
  expect(await tabMark(page, "b.md")).toBeNull();

  expect(await hoverTabMark(page, "a.md")).toBe("claude-code が編集しました");

  await selectTab(page, "a.md", "追加");
  await expect.poll(() => tabMark(page, "a.md")).toBeNull();
  await expect(tab(page, "a.md")).not.toHaveAccessibleName(/エージェントの編集あり/);
  await expect(tab(page, "a.md")).toHaveAccessibleName(/^a\.md/);
});

test("AGENT-040: 選んでいる b.md への編集では b.md のタブに丸が出ず、文書のウィンドウが前面にないときに選んでいる b.md を編集しても出ない", async ({
  page,
}) => {
  const { fake, b } = await twoTabsWithB(page);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));

  await fake.agentEdit(b, 0, 0, "前面の編集", editRecord("e1", "s1", "claude-code"));
  await expect(editor(page)).toContainText("前面の編集");
  await expect(highlight(page, "前面の編集")).toBeVisible();
  expect(await tabMark(page, "b.md")).toBeNull();
  await expect(tab(page, "b.md")).not.toHaveAccessibleName(/エージェントの編集あり/);
  expect(await tabMark(page, "a.md")).toBeNull();

  // ほかのウィンドウが前面に来た（このウィンドウは前面でなくなった）。
  await emitEvent(page, "tauri://blur", null);
  await page.evaluate(() => {
    window.dispatchEvent(new Event("blur"));
    (document.activeElement as HTMLElement | null)?.blur();
  });
  await fake.agentEdit(b, 0, 0, "背面の編集", editRecord("e2", "s1", "claude-code"));
  await expect(editor(page)).toContainText("背面の編集");
  await expect(highlight(page, "背面の編集")).toBeVisible();
  expect(await tabMark(page, "b.md")).toBeNull();
  await expect(tab(page, "b.md")).not.toHaveAccessibleName(/エージェントの編集あり/);

  // 前面に戻っても出ない。
  await emitEvent(page, "tauri://focus", null);
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(tab(page, "b.md")).toHaveAttribute("aria-selected", "true");
  expect(await tabMark(page, "b.md")).toBeNull();
  await expect(tab(page, "b.md")).not.toHaveAccessibleName(/エージェントの編集あり/);
  expect(await tabMark(page, "a.md")).toBeNull();
});

test("AGENT-040: 本体が記録のイベントを送らない a.md への変化（読み取り・エラーの呼び出し）では a.md のタブに丸が出ない", async ({
  page,
}) => {
  const { fake, a, b } = await twoTabsWithB(page);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));
  // 読み取り・エラーになった呼び出しでは本体は記録のイベントを送らない（agent_edits.rs の AGENT-040）。
  // 区切りとして、そのあとに b.md への編集を入れ、画面に届いたのを待ってから a.md を見る。
  await fake.agentEdit(b, 0, 0, "区切り", editRecord("e1", "s1", "claude-code"));
  await expect(editor(page)).toContainText("区切り");
  expect(await tabMark(page, "a.md")).toBeNull();
  await expect(tab(page, "a.md")).not.toHaveAccessibleName(/エージェントの編集あり/);
  expect(fake.content(a)).toBe("エー\n");
});

test("AGENT-041: b.md を選んでいる間にセッション A・B がこの順に a.md を編集すると、a.md のタブの丸が B の色になり、丸に B が編集しました と出る", async ({
  page,
}) => {
  const { fake, a } = await twoTabsWithB(page);
  await emitEvent(page, "agent-session-started", session("sa", "agent-a", 1));
  await emitEvent(page, "agent-session-started", session("sb", "agent-b", 2));

  await fake.agentEdit(a, 0, 0, "エーの文", editRecord("ea", "sa", "agent-a"));
  await expect.poll(() => tabMark(page, "a.md").then((m) => m?.color)).toBe(rgb(BLUE));
  expect(await hoverTabMark(page, "a.md")).toBe("agent-a が編集しました");
  await page.mouse.move(WIDTH / 2, HEIGHT / 2);

  await fake.agentEdit(a, 0, 0, "ビーの文", editRecord("eb", "sb", "agent-b"));
  // B は 2 番目に色を割り当てた名前のもとなので #dc2626。
  await expect.poll(() => tabMark(page, "a.md").then((m) => m?.color)).toBe(rgb(RED));
  expect(await hoverTabMark(page, "a.md")).toBe("agent-b が編集しました");
  await expect(tab(page, "a.md")).toHaveAccessibleName(/エージェントの編集あり/);
});

test("AGENT-058: claude-code が a.md・b.md の両方を編集すると、両タブの強調とカーソル、a.md のタブの丸、どちらのタブを選んでいるときの下端の印の色も同じになる", async ({
  page,
}) => {
  const { fake, a, b } = await twoTabsWithB(page);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));
  await fake.agentEdit(a, 0, 0, "エーの文", editRecord("e1", "s1", "claude-code"));
  await fake.agentEdit(b, 0, 0, "ビーの文", editRecord("e2", "s1", "claude-code"));

  // b.md を選んでいる間。
  await expect.poll(() => tabMark(page, "a.md").then((m) => m?.color)).toBe(rgb(BLUE));
  await expect(presenceMark(page, "claude-code")).toHaveCSS("color", rgb(BLUE));
  await expect(highlight(page, "ビーの文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(editor(page).getByText("claude-code", { exact: true })).toHaveCSS(
    "background-color",
    rgb(BLUE),
  );

  await selectTab(page, "a.md", "エーの文");
  await expect(presenceMark(page, "claude-code")).toHaveCSS("color", rgb(BLUE));
  await expect(highlight(page, "エーの文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(editor(page).getByText("claude-code", { exact: true })).toHaveCSS(
    "background-color",
    rgb(BLUE),
  );
});

test("AGENT-042: 丸が出ている状態で claude-code のセッションが終わっても丸は残り、a.md を選ぶと消える", async ({
  page,
}) => {
  const { fake, a } = await twoTabsWithB(page);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));
  await fake.agentEdit(a, 0, 0, "追加", editRecord("e1", "s1", "claude-code"));
  await expect.poll(() => tabMark(page, "a.md")).not.toBeNull();

  await emitEvent(page, "agent-session-ended", session("s1", "claude-code", 1));
  await expect(statusBar(page).getByText("claude-code", { exact: true })).toHaveCount(0);
  expect((await tabMark(page, "a.md"))?.color).toBe(rgb(BLUE));
  await expect(tab(page, "a.md")).toHaveAccessibleName(/エージェントの編集あり/);

  await selectTab(page, "a.md", "追加");
  await expect.poll(() => tabMark(page, "a.md")).toBeNull();
  await expect(tab(page, "a.md")).not.toHaveAccessibleName(/エージェントの編集あり/);
});

test("AGENT-042: 丸が出ている状態で a.md のタブを閉じ、同じファイルを開き直したときは丸は出ない", async ({
  page,
}) => {
  const { fake, a, b } = await twoTabsWithB(page);
  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));
  await fake.agentEdit(a, 0, 0, "追加", editRecord("e1", "s1", "claude-code"));
  await expect.poll(() => tabMark(page, "a.md")).not.toBeNull();

  await fake.close(a);
  await expect.poll(() => tabNames(page)).toEqual(["b.md"]);
  const content = fake.content(a);
  await fake.open({ name: "a.md", content });
  await expect(tab(page, "a.md")).toHaveAttribute("aria-selected", "true");
  await expect(editor(page)).toContainText("追加");
  expect(await tabMark(page, "a.md")).toBeNull();

  // 開き直した a.md を選んでいない状態にしても出ない。
  await fake.select(b);
  await expect(tab(page, "b.md")).toHaveAttribute("aria-selected", "true");
  await expect(editor(page)).toContainText("ビー");
  expect(await tabMark(page, "a.md")).toBeNull();
  await expect(tab(page, "a.md")).not.toHaveAccessibleName(/エージェントの編集あり/);
});

const externalRecord = (editId: string) => {
  const record = {
    editId,
    sessionId: null,
    agentName: "アプリの外",
    tool: "ファイルの変更",
    at: "2026-11-28T00:05:00.000Z",
    external: true,
  };
  return record;
};

test("AGENT-043: b.md を選んでいる間に未保存の変更がない a.md を別のプログラムが書き換えて取り込まれると、a.md のタブの名前の左に #4b5563 の丸が出て、丸に アプリの外で変更されました と出る", async ({
  page,
}) => {
  const { fake, a } = await twoTabsWithB(page);

  await fake.agentEdit(a, 0, 2, "外の変更", externalRecord("ext-1"));

  await expect.poll(() => tabMark(page, "a.md")).not.toBeNull();
  const mark = (await tabMark(page, "a.md"))!;
  expect(mark.color).toBe(rgb(GRAY));
  expect(mark.leftOfName).toBe(true);
  await expect(tab(page, "a.md")).toHaveAccessibleName(/エージェントの編集あり/);
  expect(await hoverTabMark(page, "a.md")).toBe("アプリの外で変更されました");
  // 未保存にはならない。
  await page.mouse.move(WIDTH / 2, HEIGHT / 2);
  expect(await shown(tab(page, "a.md").getByText("●", { exact: true }))).toBe(false);
});

test("AGENT-043: a.md の 1 行目に打って未保存にしてから b.md を選び、別のプログラムが重ならない行を書き換えて取り込まれると、a.md のタブに名前の左の丸と右端の ● が両方出る", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: "一\n二\n三\n" },
      { name: "b.md", content: "ビー\n" },
    ],
    0,
  );
  const [a] = fake.ids();
  await expect.poll(() => ipcCalls(page, "agent_edits_connect").then((c) => c.length)).toBe(2);

  // 人間が a.md の 1 行目に打つ（本体が未保存にする）。
  await editor(page).locator(".cm-line").first().click();
  await page.keyboard.press("End");
  await page.keyboard.insertText("人間");
  await expect.poll(() => fake.content(a)).toBe("一人間\n二\n三\n");
  await expect(tab(page, "a.md")).toHaveAccessibleName(/未保存/);

  await selectTab(page, "b.md", "ビー");

  // 別のプログラムが 3 行目を書き換え、未保存の変更と重ならないので取り込まれる（未保存のまま）。
  const index = fake.content(a).indexOf("三");
  await fake.agentEdit(a, index, 1, "外の変更", externalRecord("ext-1"));
  await page.mouse.move(WIDTH / 2, HEIGHT / 2);

  await expect.poll(() => tabMark(page, "a.md").then((m) => m?.color)).toBe(rgb(GRAY));
  expect((await tabMark(page, "a.md"))!.leftOfName).toBe(true);
  await expect.poll(() => shown(tab(page, "a.md").getByText("●", { exact: true }))).toBe(true);
  await expect(tab(page, "a.md")).toHaveAccessibleName(/未保存/);
  await expect(tab(page, "a.md")).toHaveAccessibleName(/エージェントの編集あり/);
  // 丸は名前の左、● は右端（閉じるボタンの位置）で、重ならない。
  const dot = await tab(page, "a.md").getByText("●", { exact: true }).boundingBox();
  const tabBox = await tab(page, "a.md").boundingBox();
  const nameBox = await tab(page, "a.md").getByText("a.md", { exact: true }).boundingBox();
  expect(dot!.x).toBeGreaterThanOrEqual(nameBox!.x + nameBox!.width - 1);
  expect(dot!.x + dot!.width).toBeLessThanOrEqual(tabBox!.x + tabBox!.width + 1);
});

// ---- 読み上げ（docs/spec/agent-edits.md の「キーボードと読み上げ」の「読み上げ」。AGENT-050 の画面の側） ----
// 読み上げの要素（見えない aria-live="polite" の status）に入った文は、要素の変化を見張って控える。
// 2 秒の待ちはページの時計を止めて進め、実時間では待たない。

test("AGENT-050: b.md を選んでいる間に a.md に入った編集は 2 秒たっても読まない。b.md の 2 行目のアプリの外の編集は 2 秒後に アプリの外 が 2 行目を編集しました を入れる", async ({
  page,
}) => {
  const fake = new FakeTabs([
    { name: "a.md", content: "エー\n" },
    { name: "b.md", content: "一\n二\n三\n" },
  ]);
  await fake.attach(page);
  await page.clock.install();
  await page.goto("/");
  await expect(page.getByRole("tablist").first()).toBeVisible();
  await expect(editor(page)).toContainText("一");
  const [a, b] = fake.ids();
  await expect.poll(() => ipcCalls(page, "agent_edits_connect").then((c) => c.length)).toBe(2);
  await expect(tab(page, "b.md")).toHaveAttribute("aria-selected", "true");
  await page.clock.pauseAt(Date.now() + 60_000);

  const live = page.locator('[role="status"][aria-live="polite"]');
  await expect(live).toHaveCount(1);
  await live.evaluate((el) => {
    const w = window as unknown as { __LIVE_LOG__: string[] };
    w.__LIVE_LOG__ = [];
    new MutationObserver(() => {
      const now = el.textContent ?? "";
      if (now !== "") w.__LIVE_LOG__.push(now);
    }).observe(el, { childList: true, characterData: true, subtree: true });
  });
  const log = () =>
    page.evaluate(() => (window as unknown as { __LIVE_LOG__: string[] }).__LIVE_LOG__);

  await emitEvent(page, "agent-session-started", session("s1", "claude-code", 1));
  await fake.agentEdit(a, 0, 0, "追加", editRecord("e1", "s1", "claude-code"));
  await expect(tab(page, "a.md")).toHaveAccessibleName(/エージェントの編集あり/);
  await page.clock.runFor(5_000);
  expect(await log()).toEqual([]);
  await expect(live).toHaveText("");

  await fake.agentEdit(b, "一\n".length, 1, "変更済み", externalRecord("ext-1"));
  await expect(editor(page)).toContainText("変更済み");
  await page.clock.runFor(1_999);
  expect(await log()).toEqual([]);
  await page.clock.runFor(1);
  await expect.poll(log).toEqual(["アプリの外 が 2 行目を編集しました"]);
  await expect(live).toHaveText("アプリの外 が 2 行目を編集しました");
});
