import { readFileSync } from "node:fs";
import { expect, type Locator, type Page, test } from "@playwright/test";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent } from "./support/mock-ipc";
import { agentColor, resetAgentColors } from "./support/fake-agent-colors";

// 本体の色の割り当ては起動ごと。テストごとに起動し直したことにする。
test.beforeEach(() => resetAgentColors());

// 表の文書（docs/spec/table.md）の画面の側の受け入れテスト。
// 画面を Vite で起動し（入口は本番と同じ `/`、ラベル `window-1`）、本体（タブの並び・文書ごとの正本と同期）は
// e2e/support/fake-tabs.ts で模す。MCP の `read_document` に当たる内容は FakeTabs.content で読み、エージェントの
// `insert_text`・`replace_text` は正本を直に書き換えることに読み替える。
// メニューの「表示」の「表で表示」「テキストで表示」は本体がウィンドウに送るイベント `menu-view-table`・
// `menu-view-text`、メニューの「取り消す」（Cmd+Z）は `menu-undo` で模す。メニューのチェックと押せるかは、画面が本体に
// 知らせる `document_view_mode` で確かめ、OS のメニューそのものは docs/manual-tests/table.md で確かめる。
// 「別の場所に保存」で拡張子が変わったことは、本体がタブの名前とパスを変えて `document-tabs` を送ることに読み替える。
// 題名・list_documents の kind・ファイルへの書き込みは crates/with-editor-core/tests/acceptance/table.rs で確かめる。
// 待ちは要素の状態で待ち、実時間では待たない（通知が消える 3 秒は止めた時計を進める）。

test.use({ viewport: { width: 1000, height: 700 } });

const FRUITS = "名前,数\nりんご,3\n";

const grid = (page: Page): Locator => page.getByRole("grid");
const textEditor = (page: Page): Locator => page.locator(".cm-content");

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** 番地 `addr` のセル（読み上げの名前は `{番地} {値}`、値が空なら `{番地}`）。 */
function cell(page: Page, addr: string): Locator {
  return grid(page).getByRole("gridcell", { name: new RegExp(`^${escapeRegExp(addr)}( |$)`) });
}

/** セルの値を読み上げの名前で確かめる。 */
async function expectCell(page: Page, addr: string, value: string): Promise<void> {
  await expect(cell(page, addr)).toHaveAccessibleName(value === "" ? addr : `${addr} ${value}`);
}

/** 選んでいるセルが 1 つだけで、番地が `addr` である。 */
async function expectSelected(page: Page, addr: string): Promise<void> {
  const selected = grid(page).locator('[role="gridcell"][aria-selected="true"]');
  await expect(selected).toHaveCount(1);
  await expect(selected).toHaveAccessibleName(new RegExp(`^${escapeRegExp(addr)}( |$)`));
}

/** セルの上に重ねる入力欄のうち、目に見えているもの。 */
async function visibleInputs(page: Page): Promise<number> {
  return grid(page)
    .getByRole("textbox")
    .evaluateAll(
      (els) =>
        els.filter((el) => el.checkVisibility({ opacityProperty: true, visibilityProperty: true }))
          .length,
    );
}

/** 目に見えている入力欄の値。 */
async function inputValue(page: Page): Promise<string> {
  return grid(page)
    .getByRole("textbox")
    .evaluateAll((els) => {
      const el = els.find((e) =>
        e.checkVisibility({ opacityProperty: true, visibilityProperty: true }),
      ) as HTMLInputElement | HTMLTextAreaElement | undefined;
      return el ? el.value : "<入力欄が見えない>";
    });
}

/** 文書のウィンドウを開き、選んでいるタブが表で出るまで待つ。 */
async function openTable(page: Page, files: FakeFile[], selected?: number): Promise<FakeTabs> {
  const fake = new FakeTabs(files, selected);
  await fake.attach(page);
  await page.goto("/");
  await expect(page.getByRole("tablist")).toBeVisible();
  await expect(grid(page)).toBeVisible();
  return fake;
}

/** TABLE-011 の a.csv を開き、表に中身が出るまで待つ。 */
async function openFruits(page: Page): Promise<{ fake: FakeTabs; id: string }> {
  const fake = await openTable(page, [{ name: "a.csv", content: FRUITS }]);
  await expectCell(page, "B2", "3");
  return { fake, id: fake.ids()[0] };
}

/** 本体から画面に送ったメッセージが届き終わるまで待つ。 */
async function delivered(fake: FakeTabs): Promise<void> {
  await (fake as unknown as { outgoing: Promise<void> }).outgoing;
}

/** エージェントが `replace_text` で文書 `id` の `oldText` を `newText` にしたことにする。 */
async function agentReplace(
  fake: FakeTabs,
  id: string,
  oldText: string,
  newText: string,
): Promise<void> {
  const d = fake.doc(id);
  const index = d.content().indexOf(oldText);
  if (index < 0) throw new Error(`${oldText} がない`);
  d.doc.transact(() => {
    d.text.delete(index, oldText.length);
    if (newText) d.text.insert(index, newText);
  }, "agent");
  await delivered(fake);
}

/** 画面が本体に知らせた出し方（`document_view_mode` の `mode`）の、最後のもの。 */
async function lastViewMode(page: Page): Promise<unknown> {
  return page.evaluate(() => {
    const calls = (
      window as unknown as { __IPC_CALLS__: { cmd: string; args: unknown }[] }
    ).__IPC_CALLS__.filter((c) => c.cmd === "document_view_mode");
    const last = calls[calls.length - 1];
    return last === undefined ? "<知らせていない>" : (last.args as { mode: unknown }).mode;
  });
}

/** テキストのエディタの表示の中の文字ごとに、その文字を囲む要素の書式を返す。 */
async function textStyles(page: Page): Promise<{ text: string; style: string }[]> {
  return page.evaluate(() => {
    const content = document.querySelector(".cm-content");
    if (!content) throw new Error("エディタの本文が見つからない");
    const out: { text: string; style: string }[] = [];
    const walker = document.createTreeWalker(content, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const text = node.textContent ?? "";
      if (!text || !node.parentElement) continue;
      const s = getComputedStyle(node.parentElement);
      out.push({
        text,
        style: [
          s.fontSize,
          s.fontWeight,
          s.color,
          s.fontFamily,
          s.fontStyle,
          s.textDecorationLine,
        ].join("|"),
      });
    }
    return out;
  });
}

function tab(page: Page, name: string): Locator {
  return page.getByRole("tab", { name: new RegExp(`^${escapeRegExp(name)}( |$)`) });
}

// ---- 表の表示 ----

test("TABLE-011: a.csv を開くと、列の見出し A・B・C と行の番号 1・2・3 の表に値が出て、A1 が選ばれている", async ({
  page,
}) => {
  await openFruits(page);

  await expect(grid(page).getByRole("columnheader")).toHaveText(["A", "B", "C"]);
  await expect(grid(page).getByRole("rowheader")).toHaveText(["1", "2", "3"]);
  await expectCell(page, "A1", "名前");
  await expectCell(page, "B1", "数");
  await expectCell(page, "A2", "りんご");
  await expectCell(page, "B2", "3");
  for (const addr of ["C1", "C2", "A3", "B3", "C3"]) await expectCell(page, addr, "");
  await expect(cell(page, "A1")).toHaveAttribute("aria-selected", "true");
  await expectSelected(page, "A1");
});

test("TABLE-030: 空の e.csv を開くと A1 だけが出て選ばれ、A1 に x を書くと文書が x\\n になり、足すための 2 行目・B 列が出る", async ({
  page,
}) => {
  const fake = await openTable(page, [{ name: "e.csv", content: "" }]);
  const id = fake.ids()[0];

  await expect(grid(page).getByRole("gridcell")).toHaveCount(1);
  await expectCell(page, "A1", "");
  await expectSelected(page, "A1");

  await page.keyboard.type("x");
  await page.keyboard.press("Enter");

  await expect.poll(() => fake.content(id)).toBe("x\n");
  await expectCell(page, "A1", "x");
  await expect(grid(page).getByRole("gridcell")).toHaveCount(4);
  for (const addr of ["B1", "A2", "B2"]) await expectCell(page, addr, "");
  await expect(grid(page).getByRole("columnheader")).toHaveText(["A", "B"]);
  await expect(grid(page).getByRole("rowheader")).toHaveText(["1", "2"]);
});

test("TABLE-022: 10,000 行×20 列の CSV を開くと、2 秒以内に表が出て A1 が選ばれている @heavy", async ({
  page,
}) => {
  // 模した本体から画面へ中身を運ぶ時間（Node とページの間の受け渡し）は本体の側の時間なので数えず、
  // 中身がページに届いてから表の A1 が出るまでを、ページの中の時計（performance.now）で測る。
  const fake = new FakeTabs([{ name: "small.csv", content: "a\n" }]);
  await fake.attach(page);
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    const deliver = w.__deliverToTab as (id: string, bytes: ArrayLike<number>) => void;
    w.__deliverToTab = (id: string, bytes: ArrayLike<number>) => {
      if (bytes.length > 100_000 && w.__bigArrived === undefined) {
        w.__bigArrived = performance.now();
      }
      deliver(id, bytes);
    };
    new MutationObserver(() => {
      if (w.__bigArrived === undefined || w.__bigShown !== undefined) return;
      if (document.querySelector('[role="gridcell"][aria-label="A1 r1c1"]')) {
        w.__bigShown = performance.now();
      }
    }).observe(document, { subtree: true, childList: true, attributes: true });
  });
  await page.goto("/");
  await expectCell(page, "A1", "a");
  const row = (r: number) => Array.from({ length: 20 }, (_, c) => `r${r}c${c + 1}`).join(",");
  const big = Array.from({ length: 10_000 }, (_, i) => row(i + 1)).join("\n") + "\n";

  await fake.open({ name: "big.csv", content: big });
  // 中身（約 1.4MB の更新を base64 にしたもの）の受け渡しは、並行で動くテストの負荷で 5 秒を超えることがある。
  // 数えない時間なので、ページに届くまでは長めに待つ。
  await page.waitForFunction(
    () => (window as unknown as { __bigArrived?: number }).__bigArrived !== undefined,
    null,
    { timeout: 30_000 },
  );
  await expectCell(page, "A1", "r1c1");
  await expect(grid(page).getByRole("rowheader").first()).toHaveText("1");

  const elapsed = await page.evaluate(() => {
    const w = window as unknown as { __bigArrived?: number; __bigShown?: number };
    return (w.__bigShown ?? Infinity) - (w.__bigArrived ?? 0);
  });
  expect(elapsed).toBeLessThan(2_000);
  await expectSelected(page, "A1");
});

// ---- セルを選ぶ・動く ----

test("TABLE-025: 矢印・Tab・Shift+Tab・Shift+Enter・Cmd+矢印で動き、表の外へは動かない", async ({
  page,
}) => {
  await openFruits(page);
  await cell(page, "A1").click();
  await expectSelected(page, "A1");

  const steps: [string, string][] = [
    ["ArrowRight", "B1"],
    ["ArrowDown", "B2"],
    ["Tab", "C2"],
    ["Tab", "C2"],
    ["Shift+Tab", "B2"],
    ["Shift+Enter", "B1"],
    ["ArrowLeft", "A1"],
    ["ArrowLeft", "A1"],
    ["ArrowUp", "A1"],
    ["ControlOrMeta+ArrowDown", "A2"],
    ["ControlOrMeta+ArrowRight", "B2"],
    ["ControlOrMeta+ArrowUp", "B1"],
  ];
  for (const [key, addr] of steps) {
    await page.keyboard.press(key);
    await expectSelected(page, addr);
  }
});

// ---- セルの編集 ----

test("TABLE-012: B2 を選んで 5 と打って Enter を押すと B3 が選ばれ、文書が 名前,数\\nりんご,5\\n になる", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);

  await cell(page, "B2").click();
  await expectSelected(page, "B2");
  await page.keyboard.type("5");
  await page.keyboard.press("Enter");

  await expectSelected(page, "B3");
  await expectCell(page, "B2", "5");
  await expect.poll(() => fake.content(id)).toBe("名前,数\nりんご,5\n");
});

test('TABLE-013: A2 に 赤い, 甘い と打って確定すると、文書の 2 行目が "赤い, 甘い",3 になる', async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);

  await cell(page, "A2").click();
  await page.keyboard.type("赤い, 甘い");
  await page.keyboard.press("Enter");

  await expect.poll(() => fake.content(id)).toBe('名前,数\n"赤い, 甘い",3\n');
  expect(fake.content(id).split("\n")[1]).toBe('"赤い, 甘い",3');
  await expectCell(page, "A2", "赤い, 甘い");
});

test('TABLE-013: A2 に 赤い・Option+Enter・甘い と打って確定すると、文書が 名前,数\\n"赤い\\n甘い",3\\n になり、A2 に 赤い 甘い と 1 行で出る', async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);

  await cell(page, "A2").click();
  await page.keyboard.type("赤い");
  await page.keyboard.press("Alt+Enter");
  await page.keyboard.type("甘い");
  await expect.poll(() => inputValue(page)).toBe("赤い\n甘い");
  await page.keyboard.press("Enter");

  await expect.poll(() => fake.content(id)).toBe('名前,数\n"赤い\n甘い",3\n');
  await expect(cell(page, "A2")).toHaveText("赤い 甘い");
});

test("TABLE-014: A2 をダブルクリックして x を打ち足してから Esc を押すと、A2 は りんご のままで文書も変わらない", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);

  await cell(page, "A2").dblclick();
  await expect.poll(() => inputValue(page)).toBe("りんご");
  await page.keyboard.type("x");
  await expect.poll(() => inputValue(page)).toBe("りんごx");
  await page.keyboard.press("Escape");

  await expect.poll(() => visibleInputs(page)).toBe(0);
  await expectCell(page, "A2", "りんご");
  await expectSelected(page, "A2");
  expect(fake.content(id)).toBe(FRUITS);
});

test("TABLE-015: A3（足すための行）に みかん と打って確定すると、文書に みかん, の行が入り、4 行目が足すための行として出る", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);

  await cell(page, "A3").click();
  await page.keyboard.type("みかん");
  await page.keyboard.press("Enter");

  await expect.poll(() => fake.content(id)).toBe("名前,数\nりんご,3\nみかん,\n");
  await expectCell(page, "A3", "みかん");
  await expectCell(page, "B3", "");
  await expect(grid(page).getByRole("rowheader")).toHaveText(["1", "2", "3", "4"]);
  for (const addr of ["A4", "B4", "C4"]) await expectCell(page, addr, "");
});

test("TABLE-015: A3（足すための行）で何も打たずに Enter で確定すると、文書は変わらない", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);

  await cell(page, "A3").click();
  await page.keyboard.press("Enter");
  await expect.poll(() => visibleInputs(page)).toBe(1);
  await page.keyboard.press("Enter");

  await expect.poll(() => visibleInputs(page)).toBe(0);
  await delivered(fake);
  expect(fake.content(id)).toBe(FRUITS);
  await expect(grid(page).getByRole("rowheader")).toHaveText(["1", "2", "3"]);
});

test("TABLE-026: B2 で Delete を押すと値が空になる", async ({ page }) => {
  const { fake, id } = await openFruits(page);

  await cell(page, "B2").click();
  await page.keyboard.press("Delete");

  await expect.poll(() => fake.content(id)).toBe("名前,数\nりんご,\n");
  await expectCell(page, "B2", "");
});

test("TABLE-026: A2 で Cmd+C、B1 で Cmd+V を押すと B1 が りんご になり、クリップボードが x\\ty のときの Cmd+V は A1 の 1 つのセルに入る", async ({
  page,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const { fake, id } = await openFruits(page);

  await cell(page, "B2").click();
  await page.keyboard.press("Delete");
  await expect.poll(() => fake.content(id)).toBe("名前,数\nりんご,\n");

  await cell(page, "A2").click();
  await page.keyboard.press("ControlOrMeta+c");
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("りんご");
  await cell(page, "B1").click();
  await page.keyboard.press("ControlOrMeta+v");
  await expect.poll(() => fake.content(id)).toBe("名前,りんご\nりんご,\n");
  await expectCell(page, "B1", "りんご");

  await page.evaluate(() => navigator.clipboard.writeText("x\ty"));
  await cell(page, "A1").click();
  await page.keyboard.press("ControlOrMeta+v");
  // タブは CSV の区切り文字ではないので、引用符で囲まずにそのまま書く（「表をテキストに書く規則」）。
  await expect.poll(() => fake.content(id)).toBe("x\ty,りんご\nりんご,\n");
  await expect(grid(page).getByRole("gridcell")).toHaveCount(9);
  await expectCell(page, "B1", "りんご");
  await expectCell(page, "A2", "りんご");
  await expectCell(page, "B2", "");
});

// ---- 人間の取り消し・同時の変更 ----

test("TABLE-016: B2 を 5 にしてからエージェントが末尾に ぶどう,1 を入れ、人間が Cmd+Z を押すと B2 が 3 に戻って選ばれ、ぶどう,1 は残る", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);
  await cell(page, "B2").click();
  await page.keyboard.type("5");
  await page.keyboard.press("Enter");
  await expect.poll(() => fake.content(id)).toBe("名前,数\nりんご,5\n");

  fake.agentInsert(id, "ぶどう,1\n");
  await delivered(fake);
  await expectCell(page, "A3", "ぶどう");
  await emitEvent(page, "menu-undo", null);

  await expect.poll(() => fake.content(id)).toBe("名前,数\nりんご,3\nぶどう,1\n");
  await expectCell(page, "B2", "3");
  await expectSelected(page, "B2");
  await expectCell(page, "A3", "ぶどう");
  await expectCell(page, "B3", "1");
});

test("TABLE-017: A2 を選んでいるときにエージェントが先頭に x,y の行を入れると、選ばれているセルが りんご の A3 になる", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);
  await cell(page, "A2").click();
  await expectSelected(page, "A2");

  fake.agentInsert(id, "x,y\n", 0);
  await delivered(fake);

  await expectCell(page, "A1", "x");
  await expectSelected(page, "A3");
  await expectCell(page, "A3", "りんご");
});

test("TABLE-018: B2 に 7 と打っている間にエージェントが 3 を 9 にしても入力欄に 7 が残り、Enter で B2 が 7 になる", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);
  await cell(page, "B2").click();
  await page.keyboard.type("7");
  await expect.poll(() => inputValue(page)).toBe("7");

  await agentReplace(fake, id, "3", "9");
  expect(fake.content(id)).toBe("名前,数\nりんご,9\n");
  await expect.poll(() => inputValue(page)).toBe("7");
  await page.keyboard.press("Enter");

  await expect.poll(() => fake.content(id)).toBe("名前,数\nりんご,7\n");
  await expectCell(page, "B2", "7");
});

test("TABLE-018: B2 に 7 と打っている間にエージェントが 3 を 9 にしてから Esc を押すと、B2 に 9 が出る", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);
  await cell(page, "B2").click();
  await page.keyboard.type("7");
  await expect.poll(() => inputValue(page)).toBe("7");

  await agentReplace(fake, id, "3", "9");
  await expect.poll(() => inputValue(page)).toBe("7");
  await page.keyboard.press("Escape");

  await expect.poll(() => visibleInputs(page)).toBe(0);
  await expectCell(page, "B2", "9");
  expect(fake.content(id)).toBe("名前,数\nりんご,9\n");
});

test("TABLE-019: A2 を編集している間にエージェントがその行を消すと、入力欄が閉じて通知が出て 3 秒で消える", async ({
  page,
}) => {
  await page.clock.install();
  const { fake, id } = await openFruits(page);
  await page.clock.pauseAt(Date.now() + 60_000);
  await cell(page, "A2").click();
  await page.keyboard.press("Enter");
  await expect.poll(() => visibleInputs(page)).toBe(1);

  await agentReplace(fake, id, "りんご,3\n", "");

  expect(fake.content(id)).toBe("名前,数\n");
  const toast = page.getByText("編集していた行がほかの変更で消えました", { exact: true });
  await expect(toast).toBeVisible();
  await expect.poll(() => visibleInputs(page)).toBe(0);
  await expect(grid(page).getByRole("rowheader")).toHaveText(["1", "2"]);
  await page.clock.runFor(2_900);
  await expect(toast).toBeVisible();
  await page.clock.runFor(300);
  await expect(toast).toBeHidden();
  expect(fake.content(id)).toBe("名前,数\n");
});

// ---- 表の表示とテキストの表示の切り替え ----

test("TABLE-020: a.csv を表で出すと「表で表示」、メニューの「テキストで表示」でテキストのエディタにハイライトなしで出て「テキストで表示」、「表で表示」で表に戻る。a.md では押せない", async ({
  page,
}) => {
  const fake = await openTable(
    page,
    [
      { name: "a.csv", content: FRUITS },
      { name: "a.md", content: "# 見出し\n" },
    ],
    0,
  );
  await expectCell(page, "B2", "3");
  await expect.poll(() => lastViewMode(page)).toBe("table");

  await emitEvent(page, "menu-view-text", null);
  await expect(textEditor(page).locator(".cm-line").first()).toHaveText("名前,数");
  await expect(grid(page)).toBeHidden();
  const styles = await textStyles(page);
  expect(new Set(styles.map((s) => s.style)).size).toBe(1);
  await expect.poll(() => lastViewMode(page)).toBe("text");

  await emitEvent(page, "menu-view-table", null);
  await expect(grid(page)).toBeVisible();
  await expectCell(page, "A1", "名前");
  await expect.poll(() => lastViewMode(page)).toBe("table");

  await tab(page, "a.md").click();
  await expect(textEditor(page)).toContainText("# 見出し");
  await expect.poll(() => lastViewMode(page)).toBe(null);
  expect(fake.selected()).toBe(fake.ids()[1]);
});

test("TABLE-021: 閉じない引用符の bad.csv では帯が出て、帯の「テキストで表示」でテキストで出て帯が消え、「表で表示」で帯がまた出る", async ({
  page,
}) => {
  await openTable(page, [{ name: "bad.csv", content: 'a,b\n"c,d\n' }]);
  const band = page.getByText("2 行目の引用符が閉じていないため、表が崩れて見えることがあります", {
    exact: true,
  });

  await expect(band).toBeVisible();
  await page.getByRole("button", { name: "テキストで表示", exact: true }).click();

  await expect(textEditor(page)).toBeVisible();
  await expect(textEditor(page).locator(".cm-line").first()).toHaveText("a,b");
  await expect(band).toHaveCount(0);

  await emitEvent(page, "menu-view-table", null);
  await expect(grid(page)).toBeVisible();
  await expect(band).toBeVisible();
});

test("TABLE-024: a.csv のタブの名前が a.csv で、テキストで表示にすると # で始まる行も見出しとしてハイライトされない", async ({
  page,
}) => {
  await openTable(page, [{ name: "a.csv", content: "# x\n名前,数\nりんご,3\n" }]);
  await expect(tab(page, "a.csv")).toHaveCount(1);
  await expectCell(page, "A1", "# x");

  await emitEvent(page, "menu-view-text", null);

  await expect(textEditor(page).locator(".cm-line")).toHaveText(["# x", "名前,数", "りんご,3", ""]);
  const styles = await textStyles(page);
  expect(styles.map((s) => s.text).join("")).toBe("# x名前,数りんご,3");
  // ハイライトがなければ、どの文字も同じ書式で出る。
  expect(new Set(styles.map((s) => s.style)).size).toBe(1);
});

test("TABLE-027: 表示の切り替えと選んでいるセルをタブごとに保ち、タブを閉じたら忘れる", async ({
  page,
}) => {
  const fake = await openTable(
    page,
    [
      { name: "a.csv", content: FRUITS },
      { name: "b.csv", content: "ビー,1\n" },
    ],
    0,
  );
  const [, b] = fake.ids();
  await expectCell(page, "B2", "3");
  await cell(page, "B2").click();
  await expectSelected(page, "B2");

  await tab(page, "b.csv").click();
  await expectCell(page, "A1", "ビー");
  await emitEvent(page, "menu-view-text", null);
  await expect(textEditor(page)).toContainText("ビー,1");

  await tab(page, "a.csv").click();
  await expect(grid(page)).toBeVisible();
  await expectCell(page, "A2", "りんご");
  await expectSelected(page, "B2");

  await tab(page, "b.csv").click();
  await expect(textEditor(page)).toContainText("ビー,1");
  await expect(grid(page)).toBeHidden();

  await fake.close(b);
  await expect(tab(page, "b.csv")).toHaveCount(0);
  await fake.open({ name: "b.csv", content: "ビー,1\n" });
  await expect(tab(page, "b.csv")).toHaveAttribute("aria-selected", "true");
  await expect(grid(page)).toBeVisible();
  await expectCell(page, "A1", "ビー");
  await expectSelected(page, "A1");
});

test("TABLE-028: 表で出ている a.csv を a.md にするとテキストで出てメニューが押せなくなり、テキストで出ている c.md を c.csv にすると表で出る", async ({
  page,
}) => {
  const fake = await openTable(
    page,
    [
      { name: "a.csv", content: FRUITS },
      { name: "c.md", content: "シー,1\n" },
    ],
    0,
  );
  const [a, c] = fake.ids();
  await expectCell(page, "B2", "3");

  await fake.rename(a, "a.md");
  await expect(grid(page)).toBeHidden();
  await expect(textEditor(page)).toContainText("名前,数");
  await expect.poll(() => lastViewMode(page)).toBe(null);

  await fake.select(c);
  await expect(textEditor(page)).toContainText("シー,1");
  await expect(grid(page)).toBeHidden();
  await fake.rename(c, "c.csv");
  await expect(grid(page)).toBeVisible();
  await expectCell(page, "A1", "シー");
  await expect.poll(() => lastViewMode(page)).toBe("table");
});

test("TABLE-029: 列の見出しの A と B の境目を左へ 200px ドラッグすると A 列の幅が 40px、右へ 1000px ドラッグすると 800px になる", async ({
  page,
}) => {
  await openFruits(page);
  const header = grid(page).getByRole("columnheader", { name: "A", exact: true });
  const width = async () => (await header.boundingBox())!.width;

  const drag = async (dx: number) => {
    const box = (await header.boundingBox())!;
    const x = box.x + box.width - 1;
    const y = box.y + box.height / 2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx / 2, y, { steps: 5 });
    await page.mouse.move(x + dx, y, { steps: 5 });
    await page.mouse.up();
  };

  await drag(-200);
  await expect.poll(width).toBe(40);
  await expect.poll(async () => (await cell(page, "A1").boundingBox())!.width).toBe(40);

  await drag(1000);
  await expect.poll(width).toBe(800);
});

// ---- 生のテキストの層・列の幅（#173） ----

/** テスト用の日本語の TSV（6 行 4 列）。 */
const P_TSV = readFileSync(new URL("./fixtures/p.tsv", import.meta.url), "utf8");
const W_LONG = "とても長い日本語の商品の名前です";
const wTsv = (a2: string) => `商品\t数\tメモ\n${a2}\t1\t\n`;

/**
 * 値をセルの文字（13px）で 1 行で描いた幅に左右の余白 16px を足して切り上げた幅（docs/spec/table.md の「列の幅」）。
 * canvas の測りは DOM の描画（lang による CJK の字体の選び方）とずれることがあるので、セルと同じ見た目の要素で測る。
 */
async function valueWidth(page: Page, value: string): Promise<number> {
  return page.evaluate((v) => {
    const probe = document.createElement("span");
    probe.className = "table-cell";
    probe.style.cssText =
      "position:absolute;visibility:hidden;width:auto;padding:0;border:0;overflow:visible;text-overflow:clip";
    probe.textContent = v;
    (document.querySelector(".table-view") ?? document.body).append(probe);
    const width = probe.getBoundingClientRect().width;
    probe.remove();
    return Math.ceil(width + 16);
  }, value);
}

/** 列の見出しの幅。 */
async function columnWidth(page: Page, name: string): Promise<number> {
  return (await grid(page).getByRole("columnheader", { name, exact: true }).boundingBox())!.width;
}

/** セルの値が `…` で切れている（中身がセルの幅に入らない）か。 */
async function truncated(page: Page, addr: string): Promise<boolean> {
  return cell(page, addr).evaluate((el) => el.scrollWidth > el.clientWidth);
}

/** 列の見出し `name` の右の境目の真ん中の位置。 */
async function borderPoint(page: Page, name: string): Promise<{ x: number; y: number }> {
  const box = (await grid(page).getByRole("columnheader", { name, exact: true }).boundingBox())!;
  return { x: box.x + box.width - 1, y: box.y + box.height / 2 };
}

/** 列の見出し `name` の右の境目を `dx` だけ横へドラッグする。 */
async function dragBorder(page: Page, name: string, dx: number): Promise<void> {
  const { x, y } = await borderPoint(page, name);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx / 2, y, { steps: 5 });
  await page.mouse.move(x + dx, y, { steps: 5 });
  await page.mouse.up();
}

/**
 * テキストのエディタの行が見えないか。エディタが表示されていない（display・visibility）か、表の各セルの真ん中で
 * いちばん上の要素が表の要素で、表の背景が不透明かを調べる。
 */
async function rawLayerHidden(page: Page): Promise<{ hidden: boolean; covered: boolean }> {
  return page.evaluate(() => {
    const editor = document.querySelector<HTMLElement>(".cm-editor");
    const hidden =
      editor === null ||
      !editor.checkVisibility({ visibilityProperty: true, opacityProperty: true });
    const table = document.querySelector<HTMLElement>(".table-view");
    if (!table) return { hidden, covered: false };
    const background = getComputedStyle(table).backgroundColor;
    const alpha = background.match(/rgba\([^)]*,\s*([\d.]+)\)/);
    const opaque = background !== "transparent" && (alpha === null || Number(alpha[1]) === 1);
    const cells = [...table.querySelectorAll<HTMLElement>('[role="gridcell"]')];
    const onTop = cells.every((c) => {
      const r = c.getBoundingClientRect();
      const top = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      return top !== null && table.contains(top);
    });
    return { hidden, covered: opaque && onTop && cells.length > 0 };
  });
}

test("TABLE-039: 日本語の p.tsv を表で開くとテキストの行は見えず、B2 に x と打って Enter で B2 が x になり、「テキストで表示」でテキストの行が見える", async ({
  page,
}) => {
  const fake = await openTable(page, [{ name: "p.tsv", content: P_TSV }]);
  const id = fake.ids()[0];
  await expectCell(page, "B2", "3");
  await expectCell(page, "D6", "");

  const layer = await rawLayerHidden(page);
  expect(layer.hidden || layer.covered, JSON.stringify(layer)).toBe(true);
  await expect(textEditor(page)).toBeHidden();

  await cell(page, "B2").click();
  await expectSelected(page, "B2");
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");
  await expectCell(page, "B2", "x");
  await expect.poll(() => fake.content(id)).toBe(P_TSV.replace("りんご\t3\t", "りんご\tx\t"));

  await emitEvent(page, "menu-view-text", null);
  await expect(textEditor(page)).toBeVisible();
  await expect(textEditor(page)).toContainText("みかん");
  await expect(page.locator(".cm-line").filter({ hasText: "りんご" })).toBeVisible();
});

test("TABLE-040: w.tsv を開くと A 列は A2 の値の幅以上 320px 以下で切れず、B 列は 60px、D 列（足すための列）は 120px", async ({
  page,
}) => {
  await openTable(page, [{ name: "w.tsv", content: wTsv(W_LONG) }]);
  await expectCell(page, "A2", W_LONG);
  const min = await valueWidth(page, W_LONG);

  await expect.poll(() => columnWidth(page, "A")).toBeGreaterThanOrEqual(min);
  expect(await columnWidth(page, "A")).toBeLessThanOrEqual(320);
  await expect.poll(() => columnWidth(page, "B")).toBe(60);
  await expect.poll(() => columnWidth(page, "D")).toBe(120);
  expect(await truncated(page, "A2")).toBe(false);
});

test("TABLE-040: A2 の値が 400px を超える w.tsv を開くと、A 列は 320px で A2 の値の末尾が … で切れる", async ({
  page,
}) => {
  const long = W_LONG.repeat(3);
  await openTable(page, [{ name: "w.tsv", content: wTsv(long) }]);
  await expectCell(page, "A2", long);
  expect(await valueWidth(page, long)).toBeGreaterThan(400);

  await expect.poll(() => columnWidth(page, "A")).toBe(320);
  await expect(cell(page, "A2")).toHaveCSS("text-overflow", "ellipsis");
  expect(await truncated(page, "A2")).toBe(true);
});

test("TABLE-041: w.tsv で A 列を 40px にしてから A と B の境目をダブルクリックすると、開いたときの幅に戻り、選んでいるセルは変わらない", async ({
  page,
}) => {
  await openTable(page, [{ name: "w.tsv", content: wTsv(W_LONG) }]);
  await expectCell(page, "A2", W_LONG);
  const min = await valueWidth(page, W_LONG);
  await expect.poll(() => columnWidth(page, "A")).toBeGreaterThanOrEqual(min);
  const opened = await columnWidth(page, "A");
  await cell(page, "B2").click();
  await expectSelected(page, "B2");

  await dragBorder(page, "A", -(opened + 100));
  await expect.poll(() => columnWidth(page, "A")).toBe(40);

  const { x, y } = await borderPoint(page, "A");
  await page.mouse.dblclick(x, y);
  await expect.poll(() => columnWidth(page, "A")).toBe(opened);
  await expectSelected(page, "B2");
  expect(await truncated(page, "A2")).toBe(false);
});

test("TABLE-041: 150 行目の A 列にだけ長い値がある TSV では、最初の幅はその値に合わせず、境目のダブルクリックでその値の幅になる", async ({
  page,
}) => {
  const long = "あ".repeat(40);
  const rows = Array.from({ length: 200 }, (_, i) => (i === 149 ? `${long}\t1` : `x\t1`));
  await openTable(page, [{ name: "long.tsv", content: `${rows.join("\n")}\n` }]);
  await expectCell(page, "A1", "x");
  const width = await valueWidth(page, long);
  expect(width).toBeGreaterThan(400);
  expect(width).toBeLessThanOrEqual(800);

  await expect.poll(() => columnWidth(page, "A")).toBe(60);
  const { x, y } = await borderPoint(page, "A");
  await page.mouse.dblclick(x, y);
  await expect.poll(() => columnWidth(page, "A")).toBe(width);
  await expectSelected(page, "A1");
});

// ---- 行・列の挿入と削除 ----
// macOS の標準のコンテキストメニューは本体が出す（docs/adr/2026-11-29-table-context-menu-native.md）。画面が本体に渡す
// 項目（コマンド `table_context_menu` の `items`）でメニューの中身を確かめ、選んだことは本体が送るイベント
// `table-context-menu`（`{ id }`）で模す。OS のメニューそのものは docs/manual-tests/table.md で確かめる。

interface MenuItem {
  id: string;
  label: string;
  enabled: boolean;
  separatorBefore: boolean;
}

async function menuCalls(page: Page): Promise<MenuItem[][]> {
  return page.evaluate(() =>
    (window as unknown as { __IPC_CALLS__: { cmd: string; args: unknown }[] }).__IPC_CALLS__
      .filter((c) => c.cmd === "table_context_menu")
      .map((c) => (c.args as { items: MenuItem[] }).items),
  );
}

/** `target`（行の番号・列の見出し）を右クリックし、画面が本体に出させたメニューの項目を返す。 */
async function openMenu(page: Page, target: Locator): Promise<MenuItem[]> {
  const before = (await menuCalls(page)).length;
  await target.click({ button: "right" });
  await expect.poll(async () => (await menuCalls(page)).length).toBe(before + 1);
  return (await menuCalls(page))[before];
}

/** 最後に出したメニュー `items` で `label` の項目を選んだことにする。 */
async function chooseMenu(page: Page, items: MenuItem[], label: string): Promise<void> {
  const item = items.find((i) => i.label === label);
  if (!item) throw new Error(`メニューに ${label} がない`);
  await emitEvent(page, "table-context-menu", { id: item.id });
}

const rowHeader = (page: Page, n: string): Locator =>
  grid(page).getByRole("rowheader", { name: n, exact: true });
const columnHeader = (page: Page, name: string): Locator =>
  grid(page).getByRole("columnheader", { name, exact: true });

/** 確かめの問い（ブラウザのダイアログ・画面の dialog）が出たら記録する。 */
function watchDialogs(page: Page): () => Promise<number> {
  let browserDialogs = 0;
  page.on("dialog", (d) => {
    browserDialogs += 1;
    void d.dismiss();
  });
  return async () =>
    browserDialogs +
    (await page.getByRole("dialog").count()) +
    (await page.getByRole("alertdialog").count());
}

test("TABLE-031: 行の番号 1 の「下に 1 行挿入」で確かめの問いなしに 名前,数\\n,\\nりんご,3\\n になって A2 が選ばれ、Cmd+Z 1 回で戻る", async ({
  page,
}) => {
  const dialogs = watchDialogs(page);
  const { fake, id } = await openFruits(page);

  const items = await openMenu(page, rowHeader(page, "1"));
  await chooseMenu(page, items, "下に 1 行挿入");

  await expect.poll(() => fake.content(id)).toBe("名前,数\n,\nりんご,3\n");
  await expectSelected(page, "A2");
  expect(await dialogs()).toBe(0);

  await emitEvent(page, "menu-undo", null);
  await expect.poll(() => fake.content(id)).toBe(FRUITS);
  await expectCell(page, "A2", "りんご");
});

test("TABLE-032: 列の見出し A の「列を削除」で 数\\n3\\n になって A1 が選ばれ、そのあと A の「列を削除」は押せない", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);

  const items = await openMenu(page, columnHeader(page, "A"));
  await chooseMenu(page, items, "列を削除");

  await expect.poll(() => fake.content(id)).toBe("数\n3\n");
  await expectSelected(page, "A1");
  await expectCell(page, "A1", "数");

  const again = await openMenu(page, columnHeader(page, "A"));
  const del = again.find((i) => i.label === "列を削除");
  expect(del, "「列を削除」はメニューに出る").toBeDefined();
  expect(del!.enabled).toBe(false);
});

test("TABLE-033: 列の見出し A の「右に 1 列挿入」で 名前,,数\\nりんご,,3\\n になって B1 が選ばれる", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);

  const items = await openMenu(page, columnHeader(page, "A"));
  await chooseMenu(page, items, "右に 1 列挿入");

  await expect.poll(() => fake.content(id)).toBe("名前,,数\nりんご,,3\n");
  await expectSelected(page, "B1");
});

test("TABLE-034: 足すための行の番号 3 のメニューは挿入の 2 つだけで「行を削除」は出ず、「上に 1 行挿入」で 名前,数\\nりんご,3\\n,\\n になって A3 が選ばれる", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);

  const items = await openMenu(page, rowHeader(page, "3"));
  expect(items.map((i) => i.label)).toEqual(["上に 1 行挿入", "下に 1 行挿入"]);
  await chooseMenu(page, items, "上に 1 行挿入");

  await expect.poll(() => fake.content(id)).toBe("名前,数\nりんご,3\n,\n");
  await expectSelected(page, "A3");
});

test("TABLE-034: 足すための列の見出し C のメニューは「左に 1 列挿入」「右に 1 列挿入」だけで「列を削除」は出ない", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);

  const items = await openMenu(page, columnHeader(page, "C"));
  expect(items.map((i) => i.label)).toEqual(["左に 1 列挿入", "右に 1 列挿入"]);
  expect(fake.content(id)).toBe(FRUITS);
});

test("TABLE-035: B2 を選んで行の番号 2 の「行を削除」で 名前,数\\n になって B1 が選ばれる", async ({
  page,
}) => {
  const { fake, id } = await openFruits(page);
  await cell(page, "B2").click();
  await expectSelected(page, "B2");

  const items = await openMenu(page, rowHeader(page, "2"));
  await chooseMenu(page, items, "行を削除");

  await expect.poll(() => fake.content(id)).toBe("名前,数\n");
  await expectSelected(page, "B1");
});

// ---- エージェントの編集の見え方（表） ----
// エージェントの編集は FakeTabs の agentEdit（正本に入れ、記録のイベントを送る）とセッションのイベントで模す。
// 枠の見え方は画面のスクリーンショットの画素で確かめる（どの要素で描くかに依らない）。

const AGENT_BLUE = "#2563eb";
const AGENT_RED = "#dc2626";
const HUMAN_FRAME = "#2563eb";

function rgbOf(hex: string, alpha?: number): string {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  return alpha === undefined ? `rgb(${r}, ${g}, ${b})` : `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function rgbTuple(hex: string): number[] {
  return [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
}

/** 画面の点ごとの色（[r, g, b]）。 */
async function pixels(page: Page, points: [number, number][]): Promise<number[][]> {
  const png = (await page.screenshot()).toString("base64");
  return page.evaluate(
    async ({ png, points }) => {
      const blob = await (await fetch(`data:image/png;base64,${png}`)).blob();
      const bitmap = await createImageBitmap(blob);
      const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
      const ctx = canvas.getContext("2d")!;
      ctx.drawImage(bitmap, 0, 0);
      const scale = bitmap.width / window.innerWidth;
      return points.map(([x, y]) =>
        Array.from(
          ctx.getImageData(Math.floor(x * scale), Math.floor(y * scale), 1, 1).data.slice(0, 3),
        ),
      );
    },
    { png, points },
  );
}

function near(actual: number[], expected: number[], tolerance = 3): boolean {
  return actual.every((v, i) => Math.abs(v - expected[i]) <= tolerance);
}

/** セル `addr` の四辺の、外から `inset` px 内側の点（上の辺は札を避けて右寄り）。 */
async function edgePoints(page: Page, addr: string, inset: number): Promise<[number, number][]> {
  const box = (await cell(page, addr).boundingBox())!;
  const midY = box.y + box.height / 2;
  const right = box.x + box.width - 1;
  const bottom = box.y + box.height - 1;
  return [
    [box.x + inset, midY],
    [right - inset, midY],
    [box.x + box.width - 10, box.y + inset],
    [box.x + box.width / 2, bottom - inset],
  ];
}

async function startSession(page: Page, sessionId: string, name: string, minute: number) {
  await emitEvent(page, "agent-session-started", {
    sessionId,
    name,
    color: agentColor(name),
    startedAt: `2026-11-28T00:${String(minute).padStart(2, "0")}:00.000Z`,
  });
}

/** TABLE-036 の編集（claude-code が replace_text で りんご を みかん にする。Asia/Tokyo で 14:30）。 */
async function replaceApple(fake: FakeTabs, id: string): Promise<void> {
  await fake.agentEdit(id, fake.content(id).indexOf("りんご"), "りんご".length, "みかん", {
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
    tool: "replace_text",
    at: "2026-11-28T05:30:00.000Z",
  });
}

test.describe("エージェントの編集の見え方（表）", () => {
  test.use({ timezoneId: "Asia/Tokyo" });

  test("TABLE-036: replace_text で りんご を みかん にすると、A2 が強調され、2px の枠と名前の札が出て、ポインタを置くと浮かぶ枠が出る", async ({
    page,
  }) => {
    const { fake, id } = await openFruits(page);
    await startSession(page, "s1", "claude-code", 1);
    await replaceApple(fake, id);

    await expectCell(page, "A2", "みかん");
    await expect(cell(page, "A2")).toHaveCSS("background-color", rgbOf(AGENT_BLUE, 0.18));

    const label = grid(page).getByText("claude-code", { exact: true });
    await expect(label).toBeVisible();
    await expect(label).toHaveCSS("background-color", rgbOf(AGENT_BLUE));
    await expect(label).toHaveCSS("color", "rgb(255, 255, 255)");

    // 四辺の外側 2px がエージェントの色で、その内側は枠の色でない（強調の背景）。
    const blue = rgbTuple(AGENT_BLUE);
    await expect
      .poll(async () => {
        const outer = [
          ...(await pixels(page, await edgePoints(page, "A2", 0))),
          ...(await pixels(page, await edgePoints(page, "A2", 1))),
        ];
        return outer.every((p) => near(p, blue));
      })
      .toBe(true);
    const inner = await pixels(page, await edgePoints(page, "A2", 3));
    for (const p of inner) expect(near(p, blue), `枠の内側 ${p}`).toBe(false);

    await expect(page.getByText("claude-code · 14:30 · replace_text", { exact: true })).toHaveCount(
      0,
    );
    const box = (await cell(page, "A2").boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 + 4);
    await expect(
      page.getByText("claude-code · 14:30 · replace_text", { exact: true }),
    ).toBeVisible();
    await expect(page.getByRole("button", { name: "確認済みにする", exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: "取り消す", exact: true })).toBeVisible();
  });

  test("TABLE-037: TABLE-036 のあとに B1 を選び、編集の一覧で TABLE-036 の編集の行を押すと A2 が選ばれる", async ({
    page,
  }) => {
    const { fake, id } = await openFruits(page);
    await startSession(page, "s1", "claude-code", 1);
    await replaceApple(fake, id);
    await expectCell(page, "A2", "みかん");

    await cell(page, "B1").click();
    await expectSelected(page, "B1");
    await emitEvent(page, "menu-agent-edits", null);
    const side = page.getByRole("region", { name: "エージェントの編集" });
    const row = side
      .getByRole("button")
      .filter({ hasText: "みかん" })
      .filter({ hasText: "claude-code" });
    await expect(row).toHaveCount(1);
    await row.click();

    await expectSelected(page, "A2");
  });

  test("TABLE-038: 人間が B2 を選んでいるときにエージェントが 3 を空にすると、B2 は強調されず、エージェントの枠と札の内側に人間の枠が出る", async ({
    page,
  }) => {
    const { fake, id } = await openFruits(page);
    // 人間の枠（#2563eb）と見分けるため、2 番目のセッション（#dc2626）のエージェントで編集する。
    await startSession(page, "s0", "other-agent", 1);
    await startSession(page, "s1", "claude-code", 2);
    await cell(page, "B2").click();
    await expectSelected(page, "B2");
    // ポインタを表の外に出す（浮かぶ枠を出さない）。
    await page.mouse.move(990, 690);

    await fake.agentEdit(id, fake.content(id).indexOf("3"), 1, "", {
      editId: "e1",
      sessionId: "s1",
      agentName: "claude-code",
      tool: "replace_text",
      at: "2026-11-28T05:30:00.000Z",
    });
    await expect.poll(() => fake.content(id)).toBe("名前,数\nりんご,\n");
    await expectCell(page, "B2", "");
    await expectSelected(page, "B2");

    const label = grid(page).getByText("claude-code", { exact: true });
    await expect(label).toBeVisible();
    await expect(label).toHaveCSS("background-color", rgbOf(AGENT_RED));
    await expect(cell(page, "B2")).not.toHaveCSS("background-color", rgbOf(AGENT_RED, 0.18));

    const red = rgbTuple(AGENT_RED);
    const human = rgbTuple(HUMAN_FRAME);
    await expect
      .poll(async () => {
        const outer = [
          ...(await pixels(page, await edgePoints(page, "B2", 0))),
          ...(await pixels(page, await edgePoints(page, "B2", 1))),
        ];
        return outer.every((p) => near(p, red));
      })
      .toBe(true);
    // エージェントの枠のすぐ内側に人間の枠。
    const humanRing = [
      ...(await pixels(page, await edgePoints(page, "B2", 2))),
      ...(await pixels(page, await edgePoints(page, "B2", 3))),
    ];
    for (const p of humanRing) expect(near(p, human), `人間の枠 ${p}`).toBe(true);

    // 背景は強調されない: 枠より内側の色が、強調されていない空のセル C2 の中と同じ。
    const b2 = (await cell(page, "B2").boundingBox())!;
    const c2 = (await cell(page, "C2").boundingBox())!;
    const [inside, plain] = await pixels(page, [
      [b2.x + b2.width - 8, b2.y + b2.height - 8],
      [c2.x + c2.width - 8, c2.y + c2.height - 8],
    ]);
    expect(near(inside, plain), `B2 の中 ${inside}、C2 の中 ${plain}`).toBe(true);
  });
});
