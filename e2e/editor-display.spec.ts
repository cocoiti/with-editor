import { type BrowserContext, expect, type Locator, type Page, test } from "@playwright/test";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent, mockIpc } from "./support/mock-ipc";

// エディタの表示の設定（docs/spec/editor.md の「文字の種類と大きさ」「折り返し」「拡大と縮小」と、
// docs/spec/app.md の「設定」「設定のウィンドウ」）の、画面の側の受け入れテスト（EDIT-040〜EDIT-047・APP-111〜APP-115）。
// 画面を Vite で起動し（入口は本番と同じ `/`）、文書のウィンドウ（ラベル `window-1`）の本体は e2e/support/fake-tabs.ts、
// エディタの表示の設定と接続情報の本体は下の FakeSettings で模す。FakeSettings はページをまたいで 1 つの値を持ち、
// SPEC の「設定」のとおりに値を確かめて変え、変えたら開いているすべてのページに `editor-settings-changed` を送る。
// 「設定ファイル」は FakeSettings が保存した値（`file`）に読み替える。設定ファイルの読み書きそのものは
// crates/with-editor-core/tests/acceptance/app.rs で確かめる。
// メニューの「拡大」（Cmd+=）「縮小」（Cmd+-）「実際のサイズ」（Cmd+0）「行を折り返す」（Option+Z）は macOS のメニューが
// 受けて本体が値を変えるので、FakeSettings.menu で本体が値を変えて送ることに読み替える。Cmd++ は画面が受けるので
// キーを押す。メニューの項目が押せるか・チェックの印・ウィンドウの大きさ（APP-111 の 480×420）は
// docs/manual-tests/editor.md・docs/manual-tests/app.md で手で確かめる。
// 待ちは要素の状態で待ち、実時間では待たない。

const WIDTH = 960;
const HEIGHT = 640;
test.use({ viewport: { width: WIDTH, height: HEIGHT } });

const SIZE_ERROR = "9〜36 の整数を入力してください";
const TOKEN = "0123456789abcdef".repeat(4);
const FAMILIES = [
  "ui-monospace",
  "Menlo",
  "Monaco",
  "Courier New",
  "Osaka-Mono",
  "Hiragino Sans",
  "system-ui",
];

interface EditorSettings {
  editorFontFamily: string;
  editorFontSize: number;
  lineWrapping: boolean;
}

type MenuItem = "zoom-in" | "zoom-out" | "actual-size" | "line-wrapping";

/** エディタの表示の設定と接続情報の本体を模したもの。 */
class FakeSettings {
  /** 本体のメモリの値。 */
  settings: EditorSettings;
  /** 設定ファイルに保存した値（書けないときは変わらない）。 */
  file: EditorSettings;
  /** 真のとき、設定ファイルを書けない。 */
  unwritable = false;
  private saveError: string | null = null;
  private readonly pages: Page[] = [];

  constructor(initial: Partial<EditorSettings> = {}) {
    this.settings = {
      editorFontFamily: "ui-monospace",
      editorFontSize: 14,
      lineWrapping: true,
      ...initial,
    };
    this.file = { ...this.settings };
  }

  /** ページの読み込みの前に、本体のコマンドをつなぐ。 */
  async expose(page: Page): Promise<void> {
    await page.exposeFunction("__fakeSettings", (cmd: string, args: unknown) =>
      this.handle(cmd, args),
    );
    await page.addInitScript(() => {
      const w = window as unknown as Record<string, unknown>;
      w.__callSettings = async (cmd: string, args: unknown) => {
        const result = (await (
          w.__fakeSettings as (
            c: string,
            a: unknown,
          ) => Promise<{ value?: unknown; error?: string }>
        )(cmd, args)) as { value?: unknown; error?: string };
        if (result.error !== undefined) throw result.error;
        return result.value;
      };
    });
    this.pages.push(page);
  }

  /** ページの中で本体のコマンドを呼ぶ handlers。 */
  handlers(): Record<string, (args: unknown) => unknown> {
    const call = (cmd: string) =>
      new Function(
        `return (args) => window.__callSettings(${JSON.stringify(cmd)}, args === undefined ? null : args)`,
      )() as (args: unknown) => unknown;
    return Object.fromEntries(
      [
        "editor_settings",
        "set_editor_font_family",
        "set_editor_font_size",
        "step_editor_font_size",
        "connection_info",
        "change_port",
        "regenerate_token",
      ].map((cmd) => [cmd, call(cmd)]),
    );
  }

  /** 文書のウィンドウ（ラベル `window-1`）を開き、選んでいるタブの文書が出るまで待つ。 */
  async openDocument(
    context: BrowserContext,
    files: FakeFile[],
    selected?: number,
  ): Promise<{ page: Page; fake: FakeTabs }> {
    const page = await context.newPage();
    const fake = new FakeTabs(files, selected);
    await this.expose(page);
    await fake.attach(page, { ...this.handlers(), window_print: () => null });
    await page.goto("/");
    await expect(page.locator(".document-tab-bar")).toBeVisible();
    const shown = files[selected ?? files.length - 1];
    await expect(editor(page)).toContainText(shown.content.split("\n")[0].slice(0, 20));
    return { page, fake };
  }

  /** 開始・設定・接続情報のウィンドウ（`label`）を開く。 */
  async openWindow(context: BrowserContext, label: string): Promise<Page> {
    const page = await context.newPage();
    await this.expose(page);
    await mockIpc(page, this.handlers(), { label });
    await page.goto("/");
    await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
    return page;
  }

  /** メニューの「表示」の項目を押したことにする（本体が値を変えて送る）。 */
  async menu(item: MenuItem): Promise<void> {
    const s = this.settings;
    switch (item) {
      case "zoom-in":
        if (s.editorFontSize < 36) await this.apply({ editorFontSize: s.editorFontSize + 1 });
        return;
      case "zoom-out":
        if (s.editorFontSize > 9) await this.apply({ editorFontSize: s.editorFontSize - 1 });
        return;
      case "actual-size":
        await this.apply({ editorFontSize: 14 });
        return;
      case "line-wrapping":
        await this.apply({ lineWrapping: !s.lineWrapping });
    }
  }

  private async apply(change: Partial<EditorSettings>): Promise<EditorSettings> {
    const next = { ...this.settings, ...change };
    if (JSON.stringify(next) === JSON.stringify(this.settings)) return this.settings;
    this.settings = next;
    if (this.unwritable) {
      this.saveError = "設定を保存できません: Permission denied (os error 13)";
    } else {
      this.file = { ...next };
    }
    await Promise.all(
      this.pages
        .filter((p) => !p.isClosed())
        .map(async (p) => {
          await emitEvent(p, "editor-settings-changed", next);
          await emitEvent(p, "connection-info-changed", this.info());
        }),
    );
    return next;
  }

  private info() {
    const port = 39217;
    const url = `http://127.0.0.1:${port}/mcp`;
    return {
      port,
      token: TOKEN,
      url,
      command: `claude mcp add --transport http with-editor ${url} --header "Authorization: Bearer ${TOKEN}"`,
      eventsCommand: `curl -N -H "Authorization: Bearer ${TOKEN}" http://127.0.0.1:${port}/events | grep --line-buffered "^data: "`,
      status: { state: "listening", port },
      statusMessage: `待ち受け中（127.0.0.1:${port}）`,
      saveError: this.saveError,
    };
  }

  private async handle(cmd: string, args: unknown): Promise<{ value?: unknown; error?: string }> {
    const a = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      case "editor_settings":
        return { value: this.settings };
      case "connection_info":
        return { value: this.info() };
      case "change_port":
      case "regenerate_token":
        return { value: this.info() };
      case "set_editor_font_family": {
        const family = String(a.family);
        if (!FAMILIES.includes(family)) return { error: `知らない文字の種類: ${family}` };
        return { value: await this.apply({ editorFontFamily: family }) };
      }
      case "set_editor_font_size": {
        const input = String(a.input).trim();
        const size = /^[0-9]+$/.test(input) ? Number(input) : NaN;
        if (!Number.isInteger(size) || size < 9 || size > 36) return { error: SIZE_ERROR };
        return { value: await this.apply({ editorFontSize: size }) };
      }
      case "step_editor_font_size": {
        const size = Math.min(36, Math.max(9, this.settings.editorFontSize + Number(a.delta)));
        return { value: await this.apply({ editorFontSize: size }) };
      }
      default:
        return { error: `模していないコマンド: ${cmd}` };
    }
  }
}

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

const editor = (page: Page): Locator => page.locator(".cm-content");
const scroller = (page: Page): Locator => page.locator(".cm-scroller");

function tab(page: Page, name: string): Locator {
  return page
    .locator(".document-tab-bar")
    .getByRole("tab", { name: new RegExp(`^${escapeRegExp(name)}( |$)`) });
}

/** 下端の欄の行と列。 */
const lineColumn = (page: Page): Locator =>
  page.locator(".document-status").getByText(/^行 \d+、列 \d+/);

interface TextLook {
  size: number;
  lineHeight: number;
  family: string;
}

/** エディタの本文の中で `needle` を含む最も内側の要素の見た目。 */
async function lookOf(page: Page, needle: string): Promise<TextLook> {
  return page.evaluate((needle) => {
    const content = document.querySelector(".cm-content");
    if (!content) throw new Error("エディタの本文が見つからない");
    const walker = document.createTreeWalker(content, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (node.textContent?.includes(needle) && node.parentElement) {
        const s = getComputedStyle(node.parentElement);
        return {
          size: parseFloat(s.fontSize),
          lineHeight: parseFloat(
            getComputedStyle(node.parentElement.closest(".cm-line")!).lineHeight,
          ),
          family: s.fontFamily,
        };
      }
    }
    throw new Error(`表示の中に見つからない: ${needle}`);
  }, needle);
}

const sizeOf = async (page: Page, needle: string) => (await lookOf(page, needle)).size;
const familyOf = async (page: Page, needle: string) =>
  (await lookOf(page, needle)).family.replace(/\s*,\s*/g, ", ");

/** 番号の入った行番号の欄の、文字の大きさと番号。 */
async function lineNumbers(page: Page): Promise<{ label: string; size: number }[]> {
  return page.evaluate(() =>
    Array.from(document.querySelectorAll(".cm-lineNumbers .cm-gutterElement"))
      .filter((el) => {
        const style = getComputedStyle(el);
        const rect = el.getBoundingClientRect();
        return style.visibility !== "hidden" && style.display !== "none" && rect.height > 0;
      })
      .map((el) => ({
        label: (el.textContent ?? "").trim(),
        size: parseFloat(getComputedStyle(el).fontSize),
      }))
      .filter((n) => n.label !== ""),
  );
}

/** エディタに横のスクロールが出ているか。 */
function scrollsHorizontally(page: Page): Promise<boolean> {
  return scroller(page).evaluate((el) => el.scrollWidth > el.clientWidth + 1);
}

/** Cmd++（Linux の CI では Ctrl++）。 */
async function zoomInKey(page: Page): Promise<void> {
  await page.keyboard.press("Meta+Shift+Equal");
}

/** 文書の `line` 行目（1 から）の末尾にカーソルを置く。 */
async function cursorAtLineEnd(page: Page, line: number): Promise<void> {
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+Home");
  for (let i = 1; i < line; i++) await page.keyboard.press("ArrowDown");
  await page.keyboard.press("End");
}

// ---- 設定のウィンドウ ----

const fontPopup = (page: Page): Locator => page.getByLabel("フォント", { exact: true });
const sizeInput = (page: Page): Locator => page.getByLabel("大きさ", { exact: true });
const sizeUp = (page: Page): Locator =>
  page.getByRole("button", { name: "大きさを大きくする", exact: true });
const sizeDown = (page: Page): Locator =>
  page.getByRole("button", { name: "大きさを小さくする", exact: true });

function isRed(color: string): boolean {
  const [r, g, b] = (color.match(/[\d.]+/g) ?? []).map(Number);
  return r >= 180 && g <= 110 && b <= 110;
}

// ---------------------------------------------------------------------------------------------

test("EDIT-040: a.md で Cmd++ を 2 回押すと本文 16px・行の高さ 25.6px・見出し 25.6px・行番号 16px になり保存され、Cmd+= で 17px、Cmd+- で 16px、Cmd+0 で 14px に戻り、カーソルは動かない", async ({
  context,
}) => {
  const backend = new FakeSettings({ editorFontSize: 14 });
  const { page } = await backend.openDocument(context, [
    { name: "a.md", content: "# 見出し\n本文\n" },
  ]);
  await expect(editor(page)).toContainText("本文");
  await expect.poll(() => sizeOf(page, "本文")).toBe(14);
  await cursorAtLineEnd(page, 2);
  await expect(lineColumn(page)).toHaveText("行 2、列 3");

  await zoomInKey(page);
  await zoomInKey(page);
  await expect.poll(() => sizeOf(page, "本文")).toBe(16);
  const body = await lookOf(page, "本文");
  expect(body.lineHeight).toBeCloseTo(25.6, 1);
  await expect.poll(() => sizeOf(page, "見出し")).toBeCloseTo(25.6, 1);
  const numbers = await lineNumbers(page);
  // 末尾の改行の後の空の行にも行番号が出る（EDIT-048）。
  expect(numbers.map((n) => n.label)).toEqual(["1", "2", "3"]);
  for (const n of numbers) expect(n.size).toBe(16);
  expect(backend.file.editorFontSize).toBe(16);
  await expect(lineColumn(page)).toHaveText("行 2、列 3");
  // 開き直していない（文書の正本につなぎ直していない）。
  await expect(editor(page)).toContainText("本文");

  await backend.menu("zoom-in"); // Cmd+=
  await expect.poll(() => sizeOf(page, "本文")).toBe(17);
  expect(backend.file.editorFontSize).toBe(17);

  await backend.menu("zoom-out"); // Cmd+-
  await expect.poll(() => sizeOf(page, "本文")).toBe(16);

  await backend.menu("actual-size"); // Cmd+0
  await expect.poll(() => sizeOf(page, "本文")).toBe(14);
  expect(backend.file.editorFontSize).toBe(14);
  await expect(lineColumn(page)).toHaveText("行 2、列 3");
});

test("EDIT-040: Cmd++ を 1 回押すと大きさは 1 だけ変わり、開き直さない（つなぎ直さない）", async ({
  context,
}) => {
  const backend = new FakeSettings({ editorFontSize: 14 });
  const { page, fake } = await backend.openDocument(context, [
    { name: "a.md", content: "# 見出し\n本文\n" },
  ]);
  await expect.poll(() => sizeOf(page, "本文")).toBe(14);
  const connects = fake.doc(fake.ids()[0]).connects;
  await editor(page).click();
  await zoomInKey(page);
  await expect.poll(() => sizeOf(page, "本文")).toBe(15);
  expect(backend.file.editorFontSize).toBe(15);
  expect(fake.doc(fake.ids()[0]).connects).toBe(connects);
  expect(fake.content(fake.ids()[0])).toBe("# 見出し\n本文\n");
});

test("EDIT-041: 大きさが 36 のとき拡大しても 36px のまま、9 のとき縮小しても 9px のまま。どちらも実際のサイズで 14px になる", async ({
  context,
}) => {
  const backend = new FakeSettings({ editorFontSize: 36 });
  const { page } = await backend.openDocument(context, [{ name: "a.md", content: "本文\n" }]);
  await expect.poll(() => sizeOf(page, "本文")).toBe(36);
  // メニューの「拡大」は押せない（本体は値を変えない）。「実際のサイズ」は押せる。
  await backend.menu("zoom-in");
  expect(backend.file.editorFontSize).toBe(36);
  await backend.menu("actual-size");
  await expect.poll(() => sizeOf(page, "本文")).toBe(14);
  expect(backend.file.editorFontSize).toBe(14);

  const small = new FakeSettings({ editorFontSize: 9 });
  const { page: page9 } = await small.openDocument(context, [{ name: "b.md", content: "本文\n" }]);
  await expect.poll(() => sizeOf(page9, "本文")).toBe(9);
  await small.menu("zoom-out");
  await expect.poll(() => sizeOf(page9, "本文")).toBe(9);
  expect(small.file.editorFontSize).toBe(9);
  await small.menu("actual-size");
  await expect.poll(() => sizeOf(page9, "本文")).toBe(14);
});

test("EDIT-041: 大きさが 36 のとき Cmd++ を押しても本文は 36px のままで、設定は変わらない", async ({
  context,
}) => {
  const backend = new FakeSettings({ editorFontSize: 36 });
  const { page } = await backend.openDocument(context, [{ name: "a.md", content: "本文\n" }]);
  await expect.poll(() => sizeOf(page, "本文")).toBe(36);
  await editor(page).click();
  await zoomInKey(page);
  await zoomInKey(page);
  // 文書の内容にキーの文字が入っていないことで、キーを受け終えたことを確かめる。
  await expect(editor(page)).toHaveText("本文");
  await expect.poll(() => sizeOf(page, "本文")).toBe(36);
  expect(backend.file.editorFontSize).toBe(36);
  expect(backend.settings.editorFontSize).toBe(36);
});

const longLine = "あいうえおかきくけこ".repeat(20);
// 末尾に改行のない 2 行（EDIT-042）。
const wrapDoc = `${longLine}\n二`;

test("EDIT-042: 折り返す設定では 200 文字の行が折り返されて横のスクロールが出ず、行を折り返すを切り替えると開き直さずに折り返さなくなり保存され、戻すと折り返す", async ({
  context,
}) => {
  expect(longLine.length).toBe(200);
  const backend = new FakeSettings({ lineWrapping: true });
  const { page, fake } = await backend.openDocument(context, [{ name: "a.txt", content: wrapDoc }]);
  await expect(editor(page)).toContainText("二");
  const connects = fake.doc(fake.ids()[0]).connects;

  // 1 行目の高さが行の高さより大きい（折り返している）。
  const firstLineHeight = () =>
    page
      .locator(".cm-line")
      .first()
      .evaluate((el) => el.getBoundingClientRect().height);
  const lineHeight = (await lookOf(page, "二")).lineHeight;
  await expect.poll(firstLineHeight).toBeGreaterThan(lineHeight * 1.5);
  await expect.poll(() => scrollsHorizontally(page)).toBe(false);

  await backend.menu("line-wrapping"); // Option+Z
  await expect.poll(() => scrollsHorizontally(page)).toBe(true);
  await expect.poll(firstLineHeight).toBeLessThan(lineHeight * 1.5);
  expect(backend.file.lineWrapping).toBe(false);
  expect(fake.doc(fake.ids()[0]).connects).toBe(connects);

  await backend.menu("line-wrapping");
  await expect.poll(() => scrollsHorizontally(page)).toBe(false);
  await expect.poll(firstLineHeight).toBeGreaterThan(lineHeight * 1.5);
  expect(backend.file.lineWrapping).toBe(true);
  expect(fake.content(fake.ids()[0])).toBe(wrapDoc);
});

test("EDIT-043: 折り返していても折り返していなくても行番号は 1・2 だけで、二 の後ろで 行 2、列 2。折り返さずに横にスクロールしても行番号は左に出たまま", async ({
  context,
}) => {
  const backend = new FakeSettings({ lineWrapping: true });
  const { page } = await backend.openDocument(context, [{ name: "a.txt", content: wrapDoc }]);
  await expect(editor(page)).toContainText("二");
  const labels = async () => (await lineNumbers(page)).map((n) => n.label);

  await expect.poll(labels).toEqual(["1", "2"]);
  // 折り返していると ArrowDown は見た目の行で動くので、文書の末尾（2 行目の `二` の後ろ）に移る。
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await expect(lineColumn(page)).toHaveText("行 2、列 2");

  await backend.menu("line-wrapping");
  await expect.poll(() => scrollsHorizontally(page)).toBe(true);
  await expect.poll(labels).toEqual(["1", "2"]);
  await expect(lineColumn(page)).toHaveText("行 2、列 2");

  const gutter = page.locator(".cm-gutters");
  const before = (await gutter.boundingBox())!;
  await scroller(page).evaluate((el) => {
    el.scrollLeft = 600;
  });
  await expect.poll(() => scroller(page).evaluate((el) => el.scrollLeft)).toBeGreaterThan(100);
  const after = (await gutter.boundingBox())!;
  expect(after.x).toBeCloseTo(before.x, 0);
  await expect(
    page.locator(".cm-lineNumbers .cm-gutterElement").getByText("1", { exact: true }),
  ).toBeInViewport();
});

test("EDIT-044: a.md・b.md のウィンドウと c.md のウィンドウで a.md の 3 行目にカーソルを置いて拡大すると、開き直さずに a.md・c.md が 15px、b.md も選ぶと 15px で、a.md に戻るとカーソル・内容・未保存の印は変わらない", async ({
  context,
}) => {
  const backend = new FakeSettings({ editorFontSize: 14 });
  const aContent = "えー一行目\nえー二行目\nえー三行目\nえー四行目\n";
  const { page: first, fake } = await backend.openDocument(
    context,
    [
      { name: "a.md", content: aContent },
      { name: "b.md", content: "びー一行目\n" },
    ],
    0,
  );
  await expect(editor(first)).toContainText("えー三行目");
  const { page: second } = await backend.openDocument(context, [
    { name: "c.md", content: "しー一行目\n" },
  ]);
  await expect(editor(second)).toContainText("しー一行目");
  const [aId] = fake.ids();
  const connects = fake.doc(aId).connects;

  await first.bringToFront();
  await cursorAtLineEnd(first, 3);
  await first.keyboard.press("ArrowLeft");
  await first.keyboard.press("ArrowLeft");
  await expect(lineColumn(first)).toHaveText("行 3、列 4");
  const aLabel = await tab(first, "a.md").getAttribute("aria-label");

  await backend.menu("zoom-in");
  await expect.poll(() => sizeOf(first, "えー三行目")).toBe(15);
  await expect.poll(() => sizeOf(second, "しー一行目")).toBe(15);
  expect(fake.doc(aId).connects).toBe(connects);

  await tab(first, "b.md").click();
  await expect(editor(first)).toContainText("びー一行目");
  await expect.poll(() => sizeOf(first, "びー一行目")).toBe(15);

  await tab(first, "a.md").click();
  await expect(editor(first)).toContainText("えー三行目");
  await expect(lineColumn(first)).toHaveText("行 3、列 4");
  await expect.poll(() => sizeOf(first, "えー三行目")).toBe(15);
  expect(fake.content(aId)).toBe(aContent);
  await expect(tab(first, "a.md")).toHaveAttribute("aria-label", aLabel!);
});

test("EDIT-045: 大きさが 20 でもプレビューの本文は 15px、表で表示している t.csv のセルは 13px のまま。折り返さない設定でもプレビューの段落は欄の幅で折り返す", async ({
  context,
}) => {
  const paragraph = "プレビューの段落".repeat(40);
  const backend = new FakeSettings({ editorFontSize: 20, lineWrapping: false });
  const { page } = await backend.openDocument(
    context,
    [
      { name: "a.md", content: `${paragraph}\n` },
      { name: "t.csv", content: "りんご,3\n" },
    ],
    0,
  );
  await expect(editor(page)).toContainText("プレビューの段落");
  await expect.poll(() => sizeOf(page, "プレビューの段落")).toBe(20);
  await emitEvent(page, "menu-preview-split", null);
  const preview = page.getByRole("region", { name: "プレビュー", exact: true });
  const p = preview.locator("p").filter({ hasText: "プレビューの段落" });
  await expect(p).toBeVisible();
  await expect.poll(() => p.evaluate((el) => parseFloat(getComputedStyle(el).fontSize))).toBe(15);
  // 段落は欄の幅で折り返す（横にはみ出さず、複数の行になる）。
  const wraps = await p.evaluate((el) => {
    const lh =
      parseFloat(getComputedStyle(el).lineHeight) ||
      parseFloat(getComputedStyle(el).fontSize) * 1.2;
    const region = el.closest('[role="region"]') as HTMLElement;
    return {
      lines: el.getBoundingClientRect().height / lh,
      overflow: el.scrollWidth > el.clientWidth + 1 || region.scrollWidth > region.clientWidth + 1,
    };
  });
  expect(wraps.lines).toBeGreaterThan(1.5);
  expect(wraps.overflow).toBe(false);

  await tab(page, "t.csv").click();
  const cell = page.getByRole("grid").getByRole("gridcell", { name: /^A1( |$)/ });
  await expect(cell).toBeVisible();
  await expect(cell).toContainText("りんご");
  const cellSize = await cell.evaluate((el) => {
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (node.textContent?.includes("りんご") && node.parentElement) {
        return parseFloat(getComputedStyle(node.parentElement).fontSize);
      }
    }
    return parseFloat(getComputedStyle(el).fontSize);
  });
  expect(cellSize).toBe(13);
});

test('EDIT-046: 文字の種類が Hiragino Sans のとき、a.md の本文は "Hiragino Sans", sans-serif、インラインのコードは ui-monospace, Menlo, monospace で出る', async ({
  context,
}) => {
  const backend = new FakeSettings({ editorFontFamily: "Hiragino Sans" });
  const { page } = await backend.openDocument(context, [
    { name: "a.md", content: "本文 `コード` です\n" },
  ]);
  await expect(editor(page)).toContainText("コード");
  await expect.poll(() => familyOf(page, "本文")).toBe('"Hiragino Sans", sans-serif');
  await expect.poll(() => familyOf(page, "コード")).toBe("ui-monospace, Menlo, monospace");
  // 大きさは本文と同じ。
  expect(await sizeOf(page, "コード")).toBe(await sizeOf(page, "本文"));
});

test("EDIT-047: Hiragino Sans・24・折り返さない設定で 300 文字の行の long.txt を印刷の表示にすると、ui-monospace, Menlo, monospace の 10pt で用紙の幅で折り返して全部が出る", async ({
  context,
}) => {
  const line = "0123456789".repeat(30);
  const backend = new FakeSettings({
    editorFontFamily: "Hiragino Sans",
    editorFontSize: 24,
    lineWrapping: false,
  });
  const { page, fake } = await backend.openDocument(context, [
    { name: "long.txt", content: `${line}\n` },
  ]);
  await expect(editor(page)).toContainText("0123456789");
  await expect.poll(() => sizeOf(page, "0123456789")).toBe(24);

  const printCalls = () =>
    page.evaluate(
      () =>
        (window as unknown as { __IPC_CALLS__: { cmd: string }[] }).__IPC_CALLS__.filter(
          (c) => c.cmd === "window_print",
        ).length,
    );
  await emitEvent(page, "menu-print", { documentId: fake.ids()[0] });
  await expect.poll(printCalls).toBe(1);
  await page.emulateMedia({ media: "print" });

  const printed = await page.evaluate(() => {
    const out: { text: string; size: number; family: string }[] = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const el = node.parentElement;
      const text = node.textContent ?? "";
      if (!el || text.trim() === "") continue;
      if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      if (range.getClientRects().length === 0) continue;
      const s = getComputedStyle(el);
      out.push({ text, size: parseFloat(s.fontSize), family: s.fontFamily });
    }
    return {
      out,
      text: document.body.innerText,
      overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
    };
  });
  expect(printed.out.length).toBeGreaterThan(0);
  for (const s of printed.out) {
    expect(s.size, s.text).toBeCloseTo((10 * 96) / 72, 1);
    expect(s.family.replace(/"/g, ""), s.text).toMatch(/^ui-monospace,\s*Menlo,\s*monospace$/);
  }
  expect(printed.text.replace(/\s/g, "")).toContain(line);
  expect(printed.overflow).toBe(false);
});

test("APP-111: 設定のウィンドウのポートの欄の下にフォントのポップアップと大きさの欄が並び、7 つの文字の種類がこの順で SF Mono が選ばれ、大きさは 14 で右に増減のボタンと pt が出る", async ({
  context,
}) => {
  const backend = new FakeSettings();
  const settings = await backend.openWindow(context, "settings");
  const port = settings.getByLabel("ポート", { exact: true });
  await expect(port).toBeVisible();
  await expect(fontPopup(settings)).toBeVisible();
  await expect(sizeInput(settings)).toBeVisible();

  const [portBox, fontBox, sizeBox] = await Promise.all([
    port.boundingBox(),
    fontPopup(settings).boundingBox(),
    sizeInput(settings).boundingBox(),
  ]);
  expect(fontBox!.y).toBeGreaterThanOrEqual(portBox!.y + portBox!.height - 1);
  expect(sizeBox!.y).toBeGreaterThanOrEqual(fontBox!.y + fontBox!.height - 1);

  const options = await fontPopup(settings)
    .locator("option")
    .evaluateAll((els) => els.map((el) => (el.textContent ?? "").trim()));
  expect(options).toEqual([
    "SF Mono",
    "Menlo",
    "Monaco",
    "Courier New",
    "Osaka−等幅",
    "ヒラギノ角ゴシック",
    "システムのフォント",
  ]);
  const selected = await fontPopup(settings).evaluate(
    (el) => (el as HTMLSelectElement).selectedOptions[0]?.textContent?.trim() ?? "",
  );
  expect(selected).toBe("SF Mono");
  await expect(sizeInput(settings)).toHaveValue("14");

  // 右に増減のボタンと pt。
  const up = (await sizeUp(settings).boundingBox())!;
  const down = (await sizeDown(settings).boundingBox())!;
  const unit = settings.getByText("pt", { exact: true });
  await expect(unit).toBeVisible();
  const unitBox = (await unit.boundingBox())!;
  expect(up.x).toBeGreaterThanOrEqual(sizeBox!.x + sizeBox!.width - 1);
  expect(down.x).toBeGreaterThanOrEqual(sizeBox!.x + sizeBox!.width - 1);
  expect(unitBox.x).toBeGreaterThanOrEqual(Math.max(up.x, down.x) - 1);
  // 上の段が大きくする、下の段が小さくする（macOS のステッパー）。
  expect(up.y).toBeLessThan(down.y + down.height);
});

test("APP-112: 大きさの欄に 40 を入れて Enter を押すと赤で理由が出て何も変わらず、18 を入れてフォーカスを離すと理由が消えて 2 つの文書のウィンドウが 18px になって保存され、増減の上で 19px になる", async ({
  context,
}) => {
  const backend = new FakeSettings({ editorFontSize: 14 });
  const { page: one } = await backend.openDocument(context, [
    { name: "a.md", content: "一の本文\n" },
  ]);
  const { page: two } = await backend.openDocument(context, [
    { name: "b.md", content: "二の本文\n" },
  ]);
  await expect.poll(() => sizeOf(one, "一の本文")).toBe(14);
  await expect.poll(() => sizeOf(two, "二の本文")).toBe(14);
  const settings = await backend.openWindow(context, "settings");
  const input = sizeInput(settings);
  await expect(input).toHaveValue("14");

  await input.fill("40");
  await input.press("Enter");
  const error = settings.getByText(SIZE_ERROR, { exact: true });
  await expect(error).toBeVisible();
  expect(isRed(await error.evaluate((el) => getComputedStyle(el).color))).toBe(true);
  const [inputBox, errorBox] = await Promise.all([input.boundingBox(), error.boundingBox()]);
  expect(errorBox!.y).toBeGreaterThanOrEqual(inputBox!.y + inputBox!.height - 1);
  await expect(input).toHaveValue("40");
  expect(await sizeOf(one, "一の本文")).toBe(14);
  expect(backend.file.editorFontSize).toBe(14);

  await input.fill("18");
  await input.blur();
  await expect(error).toBeHidden();
  await expect.poll(() => sizeOf(one, "一の本文")).toBe(18);
  await expect.poll(() => sizeOf(two, "二の本文")).toBe(18);
  expect(backend.file.editorFontSize).toBe(18);

  await sizeUp(settings).click();
  await expect.poll(() => sizeOf(one, "一の本文")).toBe(19);
  await expect.poll(() => sizeOf(two, "二の本文")).toBe(19);
  await expect(input).toHaveValue("19");
  expect(backend.file.editorFontSize).toBe(19);
});

test('APP-113: 2 つの文書のウィンドウを開いてフォントで Menlo を選ぶと、保存を押さずに両方が Menlo, monospace になって保存され、ヒラギノ角ゴシックで "Hiragino Sans", sans-serif になる', async ({
  context,
}) => {
  const backend = new FakeSettings();
  const { page: one } = await backend.openDocument(context, [
    { name: "a.md", content: "一の本文\n" },
  ]);
  const { page: two } = await backend.openDocument(context, [
    { name: "b.md", content: "二の本文\n" },
  ]);
  await expect.poll(() => familyOf(one, "一の本文")).toBe("ui-monospace, monospace");
  const settings = await backend.openWindow(context, "settings");

  await fontPopup(settings).selectOption({ label: "Menlo" });
  await expect.poll(() => familyOf(one, "一の本文")).toBe("Menlo, monospace");
  await expect.poll(() => familyOf(two, "二の本文")).toBe("Menlo, monospace");
  expect(backend.file.editorFontFamily).toBe("Menlo");

  await fontPopup(settings).selectOption({ label: "ヒラギノ角ゴシック" });
  await expect.poll(() => familyOf(one, "一の本文")).toBe('"Hiragino Sans", sans-serif');
  await expect.poll(() => familyOf(two, "二の本文")).toBe('"Hiragino Sans", sans-serif');
  expect(backend.file.editorFontFamily).toBe("Hiragino Sans");
});

test("APP-114: 開始ウィンドウだけのときに拡大すると 15 で保存され、そのあと開いた文書は 15px で出る。設定のウィンドウで Cmd++ を押すと大きさの欄が 1 増える", async ({
  context,
}) => {
  const backend = new FakeSettings({ editorFontSize: 14 });
  const start = await backend.openWindow(context, "main");
  await expect(start.locator("#app")).toHaveAttribute("data-ready", "true");

  await backend.menu("zoom-in");
  expect(backend.file.editorFontSize).toBe(15);
  const { page } = await backend.openDocument(context, [{ name: "a.md", content: "本文\n" }]);
  await expect.poll(() => sizeOf(page, "本文")).toBe(15);

  const settings = await backend.openWindow(context, "settings");
  await expect(sizeInput(settings)).toHaveValue("15");
  await settings.bringToFront();
  await settings.locator("body").click({ position: { x: 2, y: 2 } });
  await zoomInKey(settings);
  await expect(sizeInput(settings)).toHaveValue("16");
  expect(backend.file.editorFontSize).toBe(16);
  await expect.poll(() => sizeOf(page, "本文")).toBe(16);

  // メニューの「拡大」（Cmd+=）でも、開き直さずに出し直す。
  await backend.menu("zoom-in");
  await expect(sizeInput(settings)).toHaveValue("17");
});

test("APP-115: 設定ファイルを書けないときに Cmd++ を押すと、文書の本文は 1px 大きくなり、接続情報のウィンドウの接続情報の下に 設定を保存できません が出る", async ({
  context,
}) => {
  const backend = new FakeSettings({ editorFontSize: 14 });
  backend.unwritable = true;
  const { page } = await backend.openDocument(context, [{ name: "a.md", content: "本文\n" }]);
  const connection = await backend.openWindow(context, "connection");
  await expect(connection.getByText("設定を保存できません", { exact: false })).toHaveCount(0);
  await expect.poll(() => sizeOf(page, "本文")).toBe(14);

  await page.bringToFront();
  await editor(page).click();
  await zoomInKey(page);
  await expect.poll(() => sizeOf(page, "本文")).toBe(15);
  expect(backend.file.editorFontSize).toBe(14);

  const message = connection.getByText(/^設定を保存できません: .+/);
  await expect(message).toBeVisible();
  // 接続情報（URL など）の下に出る。
  const url = connection.locator("#app dl").first();
  const [urlBox, messageBox] = await Promise.all([url.boundingBox(), message.boundingBox()]);
  expect(messageBox!.y).toBeGreaterThanOrEqual(urlBox!.y + urlBox!.height - 1);
});
