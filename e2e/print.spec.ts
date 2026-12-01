import { expect, type Locator, type Page, test } from "@playwright/test";
import { FakeComments } from "./support/fake-comments";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent } from "./support/mock-ipc";
import { agentColor, resetAgentColors } from "./support/fake-agent-colors";

// 本体の色の割り当ては起動ごと。テストごとに起動し直したことにする。
test.beforeEach(() => resetAgentColors());

// 文書の印刷（docs/spec/editor.md の「プリント」）の、画面の側の受け入れテスト（EDIT-016〜EDIT-020・EDIT-022）。
// 画面を Vite で起動し（入口は本番と同じ `/`、ラベル `window-1`）、本体（タブの並び・文書ごとの正本と同期）は
// e2e/support/fake-tabs.ts、コメントは e2e/support/fake-comments.ts で模す。
// メニューの「ファイル」の「プリント…」（Cmd+P）は、本体がウィンドウに送るイベント `menu-print` で模し、画面が本体に
// 印刷を頼む `window_print` が呼ばれたら、そのときの画面を `page.emulateMedia({ media: "print" })` で印刷の表示に
// して確かめる（「印刷の表示」の読み替え）。用紙の幅はページの幅と読み替える。macOS の外観は prefers-color-scheme。
// OS のメニューの並びと押せるか（APP-084）・プリントのダイアログ・キャンセル・PDF（EDIT-021）・WKWebView での見え方は
// docs/manual-tests/editor.md で手で確かめる。
// 待ちは要素の状態で待ち、実時間では待たない。

const WIDTH = 1000;
const HEIGHT = 700;
test.use({ viewport: { width: WIDTH, height: HEIGHT } });

const SOURCE = "# 見出し\n**強調**\n";
const BLACK = "rgb(0, 0, 0)";
const WHITE = "rgb(255, 255, 255)";
const PT10 = (10 * 96) / 72;

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

const editor = (page: Page): Locator => page.locator(".cm-content");

function tab(page: Page, name: string): Locator {
  return page
    .locator(".document-tab-bar")
    .getByRole("tab", { name: new RegExp(`^${escapeRegExp(name)}( |$)`) });
}

function printCalls(page: Page): Promise<number> {
  return page.evaluate(
    () =>
      (window as unknown as { __IPC_CALLS__: { cmd: string }[] }).__IPC_CALLS__.filter(
        (c) => c.cmd === "window_print",
      ).length,
  );
}

/** 文書のウィンドウを開き、選んでいるタブの文書が出るまで待つ。 */
async function openTabs(
  page: Page,
  files: FakeFile[],
  selected?: number,
  comments?: (fake: FakeTabs) => FakeComments,
): Promise<FakeTabs> {
  const fake = new FakeTabs(files, selected);
  const extra = comments ? await comments(fake).attach(page) : {};
  await fake.attach(page, { ...extra, window_print: () => null });
  await page.goto("/");
  await expect(page.locator(".document-tab-bar")).toBeVisible();
  return fake;
}

/** メニューの「プリント…」を選び、画面が本体に印刷を頼んだら印刷の表示にする。 */
async function print(
  page: Page,
  documentId: string,
  colorScheme: "light" | "dark" = "light",
): Promise<void> {
  const before = await printCalls(page);
  await emitEvent(page, "menu-print", { documentId });
  await expect.poll(() => printCalls(page)).toBe(before + 1);
  await page.emulateMedia({ media: "print", colorScheme });
}

/** 印刷の表示を画面の表示に戻す。 */
async function screen(page: Page): Promise<void> {
  await page.emulateMedia({ media: "screen" });
}

/** 印刷で出る文字（display・visibility で隠れていないもの）。 */
function printedText(page: Page): Promise<string> {
  return page.evaluate(() => document.body.innerText);
}

interface TextStyle {
  text: string;
  color: string;
  fontSize: number;
  lineHeight: number;
  fontFamily: string;
  fontWeight: string;
  fontStyle: string;
  textDecoration: string;
}

/** 印刷で出る文字ごと（文字のノードごと）の、その文字の見た目。 */
function printedTextStyles(page: Page): Promise<TextStyle[]> {
  return page.evaluate(() => {
    const out: TextStyle[] = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const text = node.textContent ?? "";
      const el = node.parentElement;
      if (!el || text.trim() === "") continue;
      if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      if (range.getClientRects().length === 0) continue;
      const s = getComputedStyle(el);
      out.push({
        text,
        color: s.color,
        fontSize: parseFloat(s.fontSize),
        lineHeight: parseFloat(s.lineHeight),
        fontFamily: s.fontFamily,
        fontWeight: s.fontWeight,
        fontStyle: s.fontStyle,
        textDecoration: s.textDecorationLine,
      });
    }
    return out;
  });
}

/**
 * 印刷で出る要素のうち、背景・枠・影が見えるもの（白の背景と透明は除く）。`html`・`body` の背景も含める。
 * `allowBorders` のときは枠を見ない（表の罫線）。
 */
function printedDecorations(page: Page, allowBorders = false): Promise<string[]> {
  return page.evaluate((allowBorders) => {
    const out: string[] = [];
    const transparent = (c: string) => c === "transparent" || /rgba\(.*,\s*0\)$/.test(c);
    for (const el of [
      document.documentElement,
      document.body,
      ...document.body.querySelectorAll("*"),
    ]) {
      if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      const r = el.getBoundingClientRect();
      if (r.width === 0 && r.height === 0) continue;
      const s = getComputedStyle(el);
      const name = `${el.tagName.toLowerCase()}.${(el as HTMLElement).className}`;
      if (!transparent(s.backgroundColor) && s.backgroundColor !== "rgb(255, 255, 255)") {
        out.push(`${name} background ${s.backgroundColor}`);
      }
      if (s.backgroundImage !== "none") out.push(`${name} background-image ${s.backgroundImage}`);
      if (s.boxShadow !== "none") out.push(`${name} box-shadow ${s.boxShadow}`);
      if (s.outlineStyle !== "none" && parseFloat(s.outlineWidth) > 0) {
        out.push(`${name} outline ${s.outlineWidth} ${s.outlineColor}`);
      }
      if (!allowBorders) {
        for (const side of ["Top", "Right", "Bottom", "Left"] as const) {
          const width = parseFloat(s.getPropertyValue(`border-${side.toLowerCase()}-width`));
          const style = s.getPropertyValue(`border-${side.toLowerCase()}-style`);
          const color = s.getPropertyValue(`border-${side.toLowerCase()}-color`);
          if (width > 0 && style !== "none" && !transparent(color)) {
            out.push(`${name} border-${side} ${width} ${color}`);
          }
        }
      }
    }
    return out;
  }, allowBorders);
}

/** 印刷の表示で横にはみ出していない（ページの幅を用紙の幅とする）。 */
function overflowsHorizontally(page: Page): Promise<boolean> {
  return page.evaluate(
    () => document.documentElement.scrollWidth > document.documentElement.clientWidth,
  );
}

/** ソースのまま印刷されたときの見た目（黒・等幅の 10pt・行の高さ 1.4・書式なし）を確かめる。 */
async function expectSourceLook(page: Page): Promise<void> {
  const styles = await printedTextStyles(page);
  expect(styles.length).toBeGreaterThan(0);
  for (const s of styles) {
    expect(s.color, s.text).toBe(BLACK);
    expect(s.fontSize, s.text).toBeCloseTo(PT10, 1);
    expect(s.lineHeight, s.text).toBeCloseTo(PT10 * 1.4, 1);
    expect(s.fontFamily.replace(/"/g, ""), s.text).toMatch(/^ui-monospace,\s*Menlo,\s*monospace$/);
    expect(Number(s.fontWeight), s.text).toBeLessThanOrEqual(400);
    expect(s.fontStyle, s.text).toBe("normal");
    expect(s.textDecoration, s.text).toBe("none");
  }
}

/** 印刷で出る文字の行（末尾の空の行は除く）。 */
async function printedLines(page: Page): Promise<string[]> {
  return (await printedText(page)).replace(/\n+$/, "").split("\n");
}

// ---------------------------------------------------------------------------------------------

test("EDIT-016: a.md・b.md のうち a.md を選び、保存せずに 追記 と打ってダークの外観で印刷の表示にすると、a.md の本文がソースのまま黒・白の背景・等幅の 10pt・行の高さ 1.4 で出て、行番号・ハイライト・タブの列・下端の欄・b.md は出ない", async ({
  page,
}) => {
  const fake = await openTabs(
    page,
    [
      { name: "a.md", content: SOURCE },
      { name: "b.md", content: SOURCE.replace("見出し", "ビーの見出し") },
    ],
    0,
  );
  const [a] = fake.ids();
  await expect(tab(page, "a.md")).toHaveAttribute("aria-selected", "true");
  await expect(editor(page)).toContainText("見出し");
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("追記");
  await expect.poll(() => fake.content(a)).toBe(`${SOURCE}追記`);

  await print(page, a, "dark");

  // 記号ごとそのまま、a.md の本文だけが出る（タブの名前・行番号・下端の欄・b.md の内容は出ない）。
  expect(await printedLines(page)).toEqual(["# 見出し", "**強調**", "追記"]);
  expect(await printedText(page)).not.toContain("ビーの見出し");
  await expect(page.locator(".document-tab-bar")).toBeHidden();
  await expect(page.locator(".document-status")).toBeHidden();
  await expect(page.locator(".cm-gutters")).toBeHidden();
  // 黒の文字・等幅の 10pt・行の高さ 1.4、見出しと強調の書式は出ない。
  await expectSourceLook(page);
  // 背景は白（ダークの外観でも）。白でない背景・枠は出ない。
  expect(await printedDecorations(page)).toEqual([]);
  const htmlBackground = await page.evaluate(
    () => getComputedStyle(document.documentElement).backgroundColor,
  );
  expect([WHITE, "rgba(0, 0, 0, 0)", "transparent"]).toContain(htmlBackground);

  // 印刷しても未保存のまま、内容も変わらない。
  await screen(page);
  expect(fake.content(a)).toBe(`${SOURCE}追記`);
  await expect(page.locator(".document-tab-bar")).toBeVisible();
});

test("EDIT-017: エージェントの編集の強調とカーソル・コメントの強調・検索の一致・選択範囲があり右の欄を出した a.md を印刷の表示にすると、本文の文字だけが黒で出る", async ({
  page,
}) => {
  let comments: FakeComments | null = null;
  const fake = await openTabs(page, [{ name: "a.md", content: SOURCE }], 0, (tabs) => {
    comments = new FakeComments(
      (id) => ({ text: tabs.doc(id).text, path: tabs.doc(id).path ?? "" }),
      () => tabs.sent(),
    );
    return comments;
  });
  const [a] = fake.ids();
  await expect(editor(page)).toContainText("見出し");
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

  // エージェントの編集（強調）とカーソル（名前の札）。
  await emitEvent(page, "agent-session-started", {
    sessionId: "s1",
    name: "claude-code",
    color: agentColor("claude-code"),
    startedAt: "2026-11-28T00:01:00.000Z",
  });
  await fake.agentEdit(a, fake.content(a).length, 0, "エージェントの文\n", {
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
    tool: "insert_text",
    at: "2026-11-28T00:05:00.000Z",
  });
  await expect(editor(page)).toContainText("エージェントの文");
  await expect(editor(page).getByText("claude-code")).toBeVisible();

  // コメントのスレッドの範囲の強調。
  await comments!.agentAdd(a, "**強調**", "ここを直す");

  // 右の欄を出す。
  await emitEvent(page, "menu-agent-edits", null);
  await expect(page.getByRole("region", { name: "エージェントの編集" })).toBeVisible();

  // 文字を選ぶ（2 行目の頭から 4 文字）。
  await editor(page).getByText("**強調**").click();
  await page.keyboard.press("Home");
  for (let i = 0; i < 4; i += 1) await page.keyboard.press("Shift+ArrowRight");

  // Cmd+F で 見出し を入れて一致を強調する。
  await page.keyboard.press("ControlOrMeta+f");
  const search = page.getByPlaceholder("検索", { exact: true });
  await expect(search).toBeFocused();
  await search.fill("見出し");
  await search.press("End");
  await expect(page.locator(".cm-content .cm-searchMatch")).not.toHaveCount(0);

  await print(page, a);

  // 本文の文字だけが出る（札・検索の欄・右の欄の文字は出ない）。
  expect(await printedLines(page)).toEqual(["# 見出し", "**強調**", "エージェントの文"]);
  const text = await printedText(page);
  expect(text).not.toContain("claude-code");
  expect(text).not.toContain("ここを直す");
  await expect(search).toBeHidden();
  await expect(page.getByRole("region", { name: "エージェントの編集" })).toBeHidden();
  // 強調の背景・カーソル・コメントの強調・一致の強調・選択範囲は出ない（白でない背景・枠・影がない）。
  expect(await printedDecorations(page)).toEqual([]);
  for (const s of await printedTextStyles(page)) {
    expect(s.color, s.text).toBe(BLACK);
    expect(s.textDecoration, s.text).toBe("none");
  }
});

test("EDIT-018: 300 文字の 1 行と 200 行を含む long.txt を印刷の表示にすると、300 文字の行は横にはみ出さずに折り返して全部出て、200 行がすべて出る", async ({
  page,
}) => {
  const longLine = "長い行の文字".repeat(50);
  expect(longLine).toHaveLength(300);
  const rows = Array.from({ length: 200 }, (_, i) => `行${i + 1}`);
  const content = `${longLine}\n${rows.join("\n")}\n`;
  const fake = await openTabs(page, [{ name: "long.txt", content }]);
  const [id] = fake.ids();
  await expect(editor(page)).toContainText("長い行の文字");

  await print(page, id);

  expect(await printedLines(page)).toEqual([longLine, ...rows]);
  expect(await overflowsHorizontally(page)).toBe(false);
  // 300 文字の行は、ページ（用紙）の幅の中で 2 行以上に折り返す。
  const wrap = await page.evaluate(
    (needle) => {
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const el = node.parentElement;
        if (!el || !(node.textContent ?? "").includes(needle)) continue;
        if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
        const range = document.createRange();
        range.selectNodeContents(node);
        const rects = [...range.getClientRects()];
        if (rects.length === 0) continue;
        return {
          lines: new Set(rects.map((r) => Math.round(r.top))).size,
          right: Math.max(...rects.map((r) => r.right)),
          width: document.documentElement.clientWidth,
        };
      }
      return null;
    },
    longLine.slice(0, 30),
  );
  expect(wrap).not.toBeNull();
  expect(wrap!.lines).toBeGreaterThan(1);
  expect(wrap!.right).toBeLessThanOrEqual(wrap!.width);
  await expectSourceLook(page);
});

test("EDIT-019: 「プレビューだけ」の a.md を印刷の表示にすると 見出し が h1・強調 が太字で出て記号は出ない。「エディタとプレビュー」ではソースが 1 回だけ出てプレビューは出ない", async ({
  page,
}) => {
  const fake = await openTabs(page, [{ name: "a.md", content: SOURCE }]);
  const [a] = fake.ids();
  const preview = page.getByRole("region", { name: "プレビュー", exact: true });
  await expect(editor(page)).toContainText("見出し");

  // 「プレビューだけ」。
  await emitEvent(page, "menu-preview-only", null);
  await expect(preview.locator("h1")).toHaveText("見出し");
  await print(page, a);
  const h1 = page.locator("h1").filter({ visible: true });
  await expect(h1).toHaveCount(1);
  await expect(h1).toHaveText("見出し");
  const strong = page.locator("strong, b").filter({ visible: true });
  await expect(strong).toHaveCount(1);
  await expect(strong).toHaveText("強調");
  expect(Number(await strong.evaluate((el) => getComputedStyle(el).fontWeight))).toBeGreaterThan(
    500,
  );
  const onlyText = await printedText(page);
  expect(onlyText).toContain("見出し");
  expect(onlyText).toContain("強調");
  expect(onlyText).not.toContain("#");
  expect(onlyText).not.toContain("**");
  for (const s of await printedTextStyles(page)) expect(s.color, s.text).toBe(BLACK);
  // 見出しの下線などのプレビューの見た目はそのまま。背景は白（白でない背景は出ない）。
  expect(await printedDecorations(page, true)).toEqual([]);

  // 「エディタとプレビュー」。
  await screen(page);
  await emitEvent(page, "menu-preview-split", null);
  await expect(editor(page)).toBeVisible();
  await expect(preview).toBeVisible();
  await print(page, a);
  expect(await printedLines(page)).toEqual(["# 見出し", "**強調**"]);
  await expect(page.locator("h1").filter({ visible: true })).toHaveCount(0);
  await expect(preview).toBeHidden();
  await expectSourceLook(page);
});

test("EDIT-020: 表で表示の t.csv を印刷の表示にすると、罫線のある表に 102 行 × 2 列が出て、赤い と 果物 が同じセルで改行する。行の番号・列の見出し・足すための行と列・選んでいるセルの枠は出ない。テキストで表示ではソースのまま出る", async ({
  page,
}) => {
  const extra = Array.from({ length: 100 }, (_, i) => `品${i + 1},メモ${i + 1}`);
  const content = `名前,メモ\nりんご,"赤い\n果物"\n${extra.join("\n")}\n`;
  const fake = await openTabs(page, [{ name: "t.csv", content }]);
  const [id] = fake.ids();
  const grid = page.getByRole("grid");
  await expect(grid).toBeVisible();
  // セルを 1 つ選んでおく（選んでいるセルの枠は印刷に出ない）。
  await grid.getByRole("gridcell", { name: /^B2( |$)/ }).click();
  await expect(grid.locator('[role="gridcell"][aria-selected="true"]')).toHaveCount(1);

  await print(page, id);

  // 罫線のある表に、102 行 × 2 列のセルが出る。
  const table = await page.evaluate(() => {
    const visible = (el: Element) =>
      el.checkVisibility({ opacityProperty: true, visibilityProperty: true });
    const tables = [...document.querySelectorAll("table")].filter(visible);
    return tables.map((t) => {
      const rows = [...t.querySelectorAll("tr")].filter(visible);
      return {
        rows: rows.map((r) =>
          [...r.querySelectorAll("td, th")].filter(visible).map((c) => ({
            text: (c as HTMLElement).innerText,
            border: ["top", "right", "bottom", "left"].map((side) => {
              const s = getComputedStyle(c);
              return `${s.getPropertyValue(`border-${side}-width`)} ${s.getPropertyValue(`border-${side}-style`)} ${s.getPropertyValue(`border-${side}-color`)}`;
            }),
            scrollWidth: c.scrollWidth,
            clientWidth: c.clientWidth,
            color: getComputedStyle(c).color,
          })),
        ),
        right: t.getBoundingClientRect().right,
      };
    });
  });
  expect(table).toHaveLength(1);
  const [printed] = table;
  expect(printed.rows).toHaveLength(102);
  for (const row of printed.rows) expect(row).toHaveLength(2);
  expect(printed.rows.map((r) => r.map((c) => c.text))).toEqual([
    ["名前", "メモ"],
    ["りんご", "赤い\n果物"],
    ...extra.map((line) => line.split(",")),
  ]);
  for (const row of printed.rows) {
    for (const c of row) {
      for (const border of c.border) expect(border, c.text).toBe("1px solid rgb(153, 153, 153)");
      expect(c.scrollWidth, c.text).toBeLessThanOrEqual(c.clientWidth);
      expect(c.color, c.text).toBe(BLACK);
    }
  }
  expect(printed.right).toBeLessThanOrEqual(WIDTH);
  expect(await overflowsHorizontally(page)).toBe(false);
  // 行の番号・列の見出し・足すための行と列は出ない（表の外にも出ない）。
  const lines = (await printedLines(page)).map((l) => l.trim()).filter((l) => l !== "");
  for (const l of lines) {
    expect(l).not.toMatch(/^\d+$/);
    expect(l).not.toMatch(/^[A-Z]$/);
    expect(l).not.toMatch(/^\+$/);
  }
  await expect(grid).toBeHidden();
  // 白でない背景・枠の線（選んでいるセルの枠を含む）・影は出ない。
  expect(await printedDecorations(page, true)).toEqual([]);

  // テキストで表示では CSV のテキストがソースのまま出る。
  await screen(page);
  await emitEvent(page, "menu-view-text", null);
  await expect(grid).toBeHidden();
  await expect(editor(page)).toContainText("名前,メモ");
  await print(page, id);
  expect(await printedLines(page)).toEqual(content.replace(/\n$/, "").split("\n"));
  await expect(page.locator("table").filter({ visible: true })).toHaveCount(0);
  await expectSourceLook(page);
});

/** 図を描く仕組みを初めて読み込むのを待つ時間（遅い CI の Vite の開発サーバでの初回の読み込みを含む）。 */
const DIAGRAM_LOAD = 30_000;

/** 計算後の色の各成分の平均。 */
function brightness(color: string): number {
  const rgb = (color.match(/\d+(\.\d+)?/g) ?? []).slice(0, 3).map(Number);
  return rgb.length === 3 ? rgb.reduce((a, b) => a + b, 0) / 3 : NaN;
}

test("EDIT-022: ダークの外観で「プレビューだけ」の図のある a.md を印刷の表示にすると、図は 1 つだけ出て、箱の塗りはライトのテーマの #ECECFF、矢印の線は暗い色で出る", async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: "dark" });
  const fake = await openTabs(page, [
    { name: "a.md", content: "```mermaid\ngraph TD\n  A-->B\n```\n" },
  ]);
  const [a] = fake.ids();
  const preview = page.getByRole("region", { name: "プレビュー", exact: true });
  await expect(editor(page)).toContainText("graph TD");
  await emitEvent(page, "menu-preview-only", null);
  const paneDiagram = preview.getByRole("img", { name: "Mermaid の図", exact: true });
  await expect(paneDiagram).toHaveCount(1, { timeout: DIAGRAM_LOAD });
  // 欄の図はダークのテーマで描いてある。
  const paneFill = () =>
    paneDiagram.evaluate((el) => {
      const shape = el.querySelector(".node rect, .node polygon, .node path, .node circle");
      return shape ? getComputedStyle(shape).fill : "<箱がない>";
    });
  await expect.poll(async () => brightness(await paneFill())).toBeLessThan(128);

  await print(page, a, "dark");
  const svg = page.locator("svg").filter({ visible: true });
  await expect(svg).toHaveCount(1);
  const colors = await svg.evaluate((el) => {
    const shape = el.querySelector(".node rect, .node polygon, .node path, .node circle");
    const edge = el.querySelector(".flowchart-link, .edgePath path, .edge path");
    return {
      fill: shape ? getComputedStyle(shape).fill : "<箱がない>",
      stroke: edge ? getComputedStyle(edge).stroke : "<線がない>",
    };
  });
  expect(colors.fill).toBe("rgb(236, 236, 255)");
  expect(brightness(colors.stroke)).toBeLessThan(128);
});
