import { type CDPSession, expect, type Locator, type Page, test } from "@playwright/test";
import { FakeCanonical } from "./support/fake-canonical";
import { FakeFolder, file } from "./support/fake-folder";
import { FakeTabs } from "./support/fake-tabs";
import { emitEvent } from "./support/mock-ipc";

// 知らせの出し方・知らせの一覧・アクセシビリティの設定（docs/spec/app.md の「知らせ」「アクセシビリティの設定」。
// APP-101〜APP-108）の、文書のウィンドウの側の受け入れテスト。
// 画面を Vite で起動し、タブが 1 つの文書のウィンドウは e2e/support/fake-canonical.ts（タブ `a.md`）、タブが 2 つの
// ウィンドウは e2e/support/fake-tabs.ts、フォルダのウィンドウは e2e/support/fake-folder.ts で模す。知らせは、本体が
// 外部の変更を取り込んだと知らせるイベント `document-imported`（タブの文書を指すときは `documentId` 付き）で出す。
// 帯は `document-save-status` の `error` で出す。視差効果を減らす・コントラストを上げるは page.emulateMedia で模す。
// 知らせが消える 3 秒は実時間で待たず、止めた時計を進める。フェード（CSS の遷移）は CDP の Animation で止めて調べる。
// VoiceOver の読み上げと macOS のシステム設定の切り替えは docs/manual-tests/app.md で手で確かめる。

test.use({ viewport: { width: 960, height: 720 }, timezoneId: "Asia/Tokyo" });

const IMPORTED = "アプリの外での変更を取り込みました";
const NO_PERMISSION = "保存できません: 書き込みの権限がありません";
const EMPTY = "知らせはありません";
/** 時計の始まり（Asia/Tokyo の 2026-11-30 09:00）。 */
const START = new Date("2026-11-30T00:00:00.000Z");
const MINUTE = 60_000;

const editor = (page: Page): Locator => page.locator(".cm-content");
const noticeButton = (page: Page, label: string): Locator =>
  page.getByRole("button", { name: label, exact: true });
const noticeList = (page: Page): Locator => page.getByRole("dialog", { name: "知らせの一覧" });
const listRows = (page: Page): Locator => noticeList(page).getByRole("listitem");
const toast = (page: Page): Locator => page.getByText(IMPORTED, { exact: true });

/** 時計を START から止めて、タブ `a.md` が 1 つの文書のウィンドウを開く。時計は START + 5 分（09:05）で止める。 */
async function openSingleWindow(page: Page): Promise<FakeCanonical> {
  await page.clock.install({ time: START });
  const canonical = new FakeCanonical("一\n二\n");
  await canonical.attach(page, "window-1");
  await page.goto("/");
  await expect(editor(page)).toContainText("一");
  await page.clock.pauseAt(new Date(START.getTime() + 5 * MINUTE));
  return canonical;
}

/** 本体が外部の変更を取り込んだと知らせる（タブが 1 つの文書のウィンドウ）。 */
async function importExternal(page: Page, canonical: FakeCanonical): Promise<void> {
  canonical.externalReplace(0, 1, canonical.content().startsWith("一") ? "壱" : "一");
  await emitEvent(page, "document-imported", null);
}

/** 知らせを出して、消える（3 秒とフェード）まで時計を進める。 */
async function importAndWait(page: Page, canonical: FakeCanonical): Promise<void> {
  await importExternal(page, canonical);
  await expect(toast(page)).toBeVisible();
  await page.clock.runFor(3_500);
  await expect(toast(page)).toBeHidden();
}

/** 行の文（新しい順）。 */
async function rowTexts(page: Page): Promise<string[]> {
  return (await listRows(page).allInnerTexts()).map((t) => t.replace(/\s+/g, " ").trim());
}

/** 要素 `el` から上の要素の opacity を掛け合わせたもの（見た目の不透明度）。 */
function effectiveOpacity(locator: Locator): Promise<number> {
  return locator.evaluate((el) => {
    let o = 1;
    for (let e: Element | null = el; e; e = e.parentElement) {
      o *= Number(getComputedStyle(e).opacity);
    }
    return o;
  });
}

/**
 * `locator` の要素か、その上の要素に掛かっている不透明度のアニメーション（CSS の遷移を含む）の長さ（ms）と、
 * 始まりと終わりの不透明度。なければ null。
 */
function opacityAnimation(
  locator: Locator,
): Promise<{ duration: number; from: number; to: number } | null> {
  return locator.evaluate((el) => {
    for (const a of document.getAnimations()) {
      const effect = a.effect as KeyframeEffect | null;
      const target = effect?.target;
      if (!effect || !(target instanceof Element) || !target.contains(el)) continue;
      if (a.playState === "finished" || a.playState === "idle") continue;
      const frames = effect.getKeyframes().filter((f) => f.opacity !== undefined);
      if (frames.length < 2) continue;
      return {
        duration: Number(effect.getTiming().duration),
        from: Number(frames[0].opacity),
        to: Number(frames[frames.length - 1].opacity),
      };
    }
    return null;
  });
}

/** ページのアニメーションの進みを止める（0）・戻す（1）。 */
async function animationRate(cdp: CDPSession, rate: number): Promise<void> {
  await cdp.send("Animation.setPlaybackRate", { playbackRate: rate });
}

/** 走っているアニメーションをすべて終わらせる。 */
async function finishAnimations(page: Page): Promise<void> {
  await page.evaluate(() => {
    for (const a of document.getAnimations()) {
      // 終わりのないもの（エディタのカーソルの点滅など）は除く。
      if (a.effect?.getComputedTiming().endTime === Infinity) continue;
      a.finish();
    }
  });
}

/**
 * `locator` の要素から上にたどって最初に背景の色がある要素（見た目の枠）の、四辺の枠線と文字の色。
 * 枠線は四辺の幅・線の種類・色がそろっているときだけ返す。
 */
function frameOf(
  locator: Locator,
): Promise<{ border: { width: string; color: string } | null; colors: string[] }> {
  return locator.evaluate((start) => {
    // 文字の色: 枠の中の文字の色か、ウィンドウのふつうの文字の色（帯の文字が赤いときなど）。
    const colors = [
      getComputedStyle(start).color,
      getComputedStyle(document.body).color,
      getComputedStyle(document.documentElement).color,
    ];
    let box: Element | null = start;
    while (box) {
      const s = getComputedStyle(box);
      const bg = s.backgroundColor;
      if (bg !== "transparent" && bg !== "rgba(0, 0, 0, 0)") break;
      box = box.parentElement;
    }
    if (!box) return { border: null, colors };
    const s = getComputedStyle(box);
    colors.push(s.color);
    const sides = ["Top", "Right", "Bottom", "Left"].map((side) => ({
      width: s.getPropertyValue(`border-${side.toLowerCase()}-width`),
      style: s.getPropertyValue(`border-${side.toLowerCase()}-style`),
      color: s.getPropertyValue(`border-${side.toLowerCase()}-color`),
    }));
    const framed = sides.every(
      (x) =>
        x.style !== "none" &&
        x.style !== "hidden" &&
        parseFloat(x.width) > 0 &&
        x.width === sides[0].width &&
        x.color === sides[0].color,
    );
    return { border: framed ? { width: sides[0].width, color: sides[0].color } : null, colors };
  });
}

/** タブの名前の文字の、見た目の不透明度（上の要素の opacity と文字の色のアルファを掛けたもの）。 */
function tabTextAlpha(tab: Locator): Promise<number> {
  return tab.evaluate((el) => {
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let textEl: Element | null = null;
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const t = (n.textContent ?? "").trim();
      if (t !== "" && t !== "×" && t !== "●") {
        textEl = n.parentElement;
        break;
      }
    }
    if (!textEl) return -1;
    const color = getComputedStyle(textEl).color;
    const m = color.match(/rgba?\(([^)]+)\)/);
    const parts = m ? m[1].split(/[ ,/]+/).filter((p) => p !== "") : [];
    let alpha = parts.length >= 4 ? Number(parts[3]) : 1;
    for (let e: Element | null = textEl; e; e = e.parentElement) {
      alpha *= Number(getComputedStyle(e).opacity);
    }
    return alpha;
  });
}

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function documentTab(page: Page, name: string): Locator {
  return page
    .getByRole("tablist")
    .first()
    .getByRole("tab", { name: new RegExp(`^${escapeRegExp(name)}( |$)`) });
}

test("APP-101: 外部の変更を 2 回取り込むと 知らせ（2） のボタンが出て、押すと枠に 2 行（新しい方が上）が出てボタンが 知らせ に戻り、開いたまま 3 回目を取り込むといちばん上に行が足される", async ({
  page,
}) => {
  const canonical = await openSingleWindow(page);
  await expect(noticeButton(page, "知らせ")).toBeVisible();

  // 09:05 に 1 回目、消えてから 09:06 に 2 回目。
  await importAndWait(page, canonical);
  await page.clock.runFor(MINUTE - 3_500);
  await importAndWait(page, canonical);

  const button = noticeButton(page, "知らせ（2）");
  await expect(button).toBeVisible();
  await expect(button).toHaveAttribute("aria-expanded", "false");
  // 下端の欄の、接続中のエージェントと 行 1、列 1 の間。
  const buttonBox = (await button.boundingBox())!;
  const agentsBox = (await page
    .getByText("エージェントの接続なし", { exact: true })
    .boundingBox())!;
  const lineColBox = (await page.getByText(/^行 \d+、列 \d+/).boundingBox())!;
  expect(buttonBox.x).toBeGreaterThanOrEqual(agentsBox.x + agentsBox.width);
  expect(buttonBox.x + buttonBox.width).toBeLessThanOrEqual(lineColBox.x);

  await button.click();

  const list = noticeList(page);
  await expect(list).toBeVisible();
  const listBox = (await list.boundingBox())!;
  expect(listBox.width).toBeCloseTo(320, 0);
  expect(listBox.y + listBox.height).toBeLessThanOrEqual(buttonBox.y + 1);
  await expect.poll(() => rowTexts(page)).toEqual([`09:06 ${IMPORTED}`, `09:05 ${IMPORTED}`]);
  const opened = noticeButton(page, "知らせ");
  await expect(opened).toBeVisible();
  await expect(opened).toHaveAttribute("aria-expanded", "true");

  // 開いたまま 09:07 に 3 回目。
  await page.clock.runFor(MINUTE - 3_500);
  await importExternal(page, canonical);

  await expect
    .poll(() => rowTexts(page))
    .toEqual([`09:07 ${IMPORTED}`, `09:06 ${IMPORTED}`, `09:05 ${IMPORTED}`]);
  await expect(noticeButton(page, "知らせ")).toBeVisible();
  await expect(noticeButton(page, "知らせ")).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByRole("button", { name: /^知らせ（/ })).toHaveCount(0);
});

test("APP-102: タブが 0 個のフォルダのウィンドウに 知らせ のボタンがあり、押すと 知らせの一覧 の dialog に 知らせはありません が出てフォーカスが枠に移り、Esc で閉じてボタンに戻り、エディタの場所を押しても閉じる", async ({
  page,
}) => {
  const root = "/Users/u/notes";
  const tabs = new FakeTabs([]);
  const fake = new FakeFolder(tabs, root, "notes", { [root]: [file("a.md")] });
  await fake.attach(page);
  await page.goto("/");
  await expect(page.getByRole("tree", { name: "notes" })).toBeVisible();
  const placeholder = page.getByText("サイドバーからファイルを選んでください", { exact: true });
  await expect(placeholder).toBeVisible();

  const button = noticeButton(page, "知らせ");
  await expect(button).toBeVisible();
  await expect(button).toHaveAttribute("aria-expanded", "false");
  await button.click();

  const list = noticeList(page);
  await expect(list).toBeVisible();
  await expect(list.getByText(EMPTY, { exact: true })).toBeVisible();
  await expect(button).toHaveAttribute("aria-expanded", "true");
  await expect
    .poll(() =>
      list.evaluate((el) => el === document.activeElement || el.contains(document.activeElement)),
    )
    .toBe(true);

  await page.keyboard.press("Escape");
  await expect(list).toBeHidden();
  await expect(button).toBeFocused();
  await expect(button).toHaveAttribute("aria-expanded", "false");

  // もう一度開いて、エディタの場所を押す。
  await button.click();
  await expect(list).toBeVisible();
  await placeholder.click();
  await expect(list).toBeHidden();
  await expect(button).toHaveAttribute("aria-expanded", "false");
});

test("APP-103: タブ a.md・b.md で a.md を選んでいるときに a.md と b.md に外部の変更を取り込むと、知らせ（1） になり、a.md: 付きの 1 行だけが出る", async ({
  page,
}) => {
  await page.clock.install({ time: START });
  const tabs = new FakeTabs(
    [
      { name: "a.md", content: "一\n" },
      { name: "b.md", content: "二\n" },
    ],
    0,
  );
  await tabs.attach(page);
  await page.goto("/");
  await expect(editor(page)).toContainText("一");
  await expect(documentTab(page, "a.md")).toHaveAttribute("aria-selected", "true");
  await page.clock.pauseAt(new Date(START.getTime() + 5 * MINUTE));
  const [a, b] = tabs.ids();
  await tabs.sent();

  tabs.doc(a).doc.transact(() => tabs.doc(a).text.insert(0, "外"), "disk");
  await tabs.sent();
  await emitEvent(page, "document-imported", { documentId: a });
  await expect(toast(page)).toBeVisible();
  tabs.doc(b).doc.transact(() => tabs.doc(b).text.insert(0, "外"), "disk");
  await tabs.sent();
  await emitEvent(page, "document-imported", { documentId: b });

  const button = noticeButton(page, "知らせ（1）");
  await expect(button).toBeVisible();
  await button.click();
  await expect(noticeList(page)).toBeVisible();
  await expect.poll(() => rowTexts(page)).toEqual([`09:05 a.md: ${IMPORTED}`]);
});

test("APP-104: 知らせを 21 回出すと 知らせ（21） になり、枠に 20 行（最初の知らせはない）が出て高さ 240px で縦にスクロールでき、閉じてから 100 回出すと 知らせ（99+） になる", async ({
  page,
}) => {
  await page.setViewportSize({ width: 960, height: 1000 });
  await page.clock.install({ time: START });
  const canonical = new FakeCanonical("一\n二\n");
  await canonical.attach(page, "window-1");
  await page.goto("/");
  await expect(editor(page)).toContainText("一");
  // 1 回目を 10:00 に出し、1 分ずつずらす（10:00〜10:20）。
  await page.clock.pauseAt(new Date(START.getTime() + 60 * MINUTE));

  for (let i = 0; i < 21; i++) {
    await importExternal(page, canonical);
    await expect(toast(page)).toBeVisible();
    await page.clock.runFor(MINUTE);
  }

  const button = noticeButton(page, "知らせ（21）");
  await expect(button).toBeVisible();
  await button.click();
  const list = noticeList(page);
  await expect(list).toBeVisible();
  await expect(listRows(page)).toHaveCount(20);
  const texts = await rowTexts(page);
  const expected = Array.from(
    { length: 20 },
    (_, k) => `10:${String(20 - k).padStart(2, "0")} ${IMPORTED}`,
  );
  expect(texts).toEqual(expected);
  expect(texts.some((t) => t.startsWith("10:00 "))).toBe(false);

  // 枠の高さは 240px で、枠の中を縦にスクロールできる。
  const box = (await list.boundingBox())!;
  expect(Math.round(box.height)).toBe(240);
  const scrollable = await list.evaluate((el) => {
    const all = [el, ...Array.from(el.querySelectorAll("*"))];
    return all.some((e) => {
      const oy = getComputedStyle(e).overflowY;
      return (oy === "auto" || oy === "scroll") && e.scrollHeight > e.clientHeight;
    });
  });
  expect(scrollable).toBe(true);

  await page.keyboard.press("Escape");
  await expect(list).toBeHidden();
  await expect(noticeButton(page, "知らせ")).toBeVisible();

  for (let i = 0; i < 100; i++) {
    await importExternal(page, canonical);
  }
  await expect(noticeButton(page, "知らせ（99+）")).toBeVisible();
});

test("APP-105: 知らせの一覧に行がある文書のウィンドウを閉じて同じファイルを開き直すと、ボタンが 知らせ で、押すと 知らせはありません が出る", async ({
  page,
  context,
}) => {
  const canonical = await openSingleWindow(page);
  await importAndWait(page, canonical);
  await expect(noticeButton(page, "知らせ（1）")).toBeVisible();
  await page.close();

  // 同じファイルを開き直した新しいウィンドウ（同じブラウザの記憶を使う）。
  const reopened = await context.newPage();
  const again = new FakeCanonical(canonical.content());
  await again.attach(reopened, "window-1");
  await reopened.goto("/");
  await expect(editor(reopened)).toContainText("二");

  const button = noticeButton(reopened, "知らせ");
  await expect(button).toBeVisible();
  await expect(reopened.getByRole("button", { name: /^知らせ（/ })).toHaveCount(0);
  await button.click();
  await expect(noticeList(reopened).getByText(EMPTY, { exact: true })).toBeVisible();
  await expect(listRows(reopened)).toHaveCount(0);
});

test("APP-106: 知らせ アプリの外での変更を取り込みました の要素が role=status を持ち、帯 保存できません: 書き込みの権限がありません の要素が role=alert を持つ", async ({
  page,
}) => {
  const canonical = await openSingleWindow(page);

  await importExternal(page, canonical);
  await expect(page.getByRole("status").filter({ hasText: IMPORTED })).toBeVisible();

  // 書き込みの権限を外した a.md で Cmd+S を押し、本体が書けなかったと知らせる。
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+s");
  await emitEvent(page, "document-save-status", { dirty: true, error: NO_PERMISSION });
  await expect(page.getByText(NO_PERMISSION, { exact: true })).toBeVisible();
  await expect(page.getByRole("alert").filter({ hasText: NO_PERMISSION })).toBeVisible();
});

test("APP-107: ふだんの設定では知らせの不透明度が 200 ms かけて 0 から 1 になり、3 秒たってから 200 ms かけて 0 になって消える", async ({
  page,
}) => {
  const canonical = await openSingleWindow(page);
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Animation.enable");
  await animationRate(cdp, 0);

  await importExternal(page, canonical);
  await expect(toast(page)).toBeAttached();
  // 出るとき: 0 から 1 へ 200 ms。止めてあるので始まりの 0 のまま。
  await expect.poll(() => opacityAnimation(toast(page))).toEqual({ duration: 200, from: 0, to: 1 });
  expect(await effectiveOpacity(toast(page))).toBeCloseTo(0, 2);
  await finishAnimations(page);
  await expect.poll(() => effectiveOpacity(toast(page))).toBeCloseTo(1, 2);

  // 2.9 秒では、まだ消え始めていない。
  await page.clock.runFor(2_900);
  expect(await opacityAnimation(toast(page))).toBeNull();
  expect(await effectiveOpacity(toast(page))).toBeCloseTo(1, 2);

  // 3 秒たってから、1 から 0 へ 200 ms。
  await page.clock.runFor(100);
  await expect.poll(() => opacityAnimation(toast(page))).toEqual({ duration: 200, from: 1, to: 0 });
  await animationRate(cdp, 1);
  await finishAnimations(page);
  await page.clock.runFor(200);
  await expect(toast(page)).toBeHidden();
});

test("APP-107: 視差効果を減らす設定では、知らせは出たときから不透明度が 1 で、3 秒たったときにすぐ消える", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const canonical = await openSingleWindow(page);
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Animation.enable");
  await animationRate(cdp, 0);

  await importExternal(page, canonical);
  await expect(toast(page)).toBeVisible();
  // 止めてあっても、出たときから 1。
  expect(await effectiveOpacity(toast(page))).toBeCloseTo(1, 2);
  expect(await opacityAnimation(toast(page))).toBeNull();

  await page.clock.runFor(2_900);
  await expect(toast(page)).toBeVisible();
  expect(await effectiveOpacity(toast(page))).toBeCloseTo(1, 2);

  // 3 秒たったときにすぐ消える（アニメーションを止めたままでも消える）。
  await page.clock.runFor(100);
  await expect(toast(page)).toBeHidden();
});

test("APP-108: コントラストを上げる設定で、選んでいないタブの文字の不透明度が 1、帯・知らせ・知らせの一覧の枠に文字の色の 1px の枠線、F6 のフォーカスの輪が 3px。設定を外すと開き直さずに 0.7・帯は枠線なし・知らせと一覧の枠はふだんの薄い灰色の枠線・2px に戻る", async ({
  page,
}) => {
  await page.emulateMedia({ contrast: "more" });
  await page.clock.install({ time: START });
  const tabs = new FakeTabs([
    { name: "a.md", content: "一\n" },
    { name: "b.md", content: "二\n" },
  ]);
  await tabs.attach(page);
  await page.goto("/");
  await expect(editor(page)).toContainText("二");
  await page.clock.pauseAt(new Date(START.getTime() + 5 * MINUTE));
  const [, b] = tabs.ids();
  await tabs.sent();
  await expect(documentTab(page, "b.md")).toHaveAttribute("aria-selected", "true");
  const unselected = documentTab(page, "a.md");

  // 帯・知らせ・知らせの一覧の枠を出す。
  await emitEvent(page, "document-save-status", {
    documentId: b,
    dirty: true,
    error: NO_PERMISSION,
    missing: false,
    invalidEncoding: null,
    externalChange: false,
  });
  const band = page.getByText(NO_PERMISSION, { exact: true });
  await expect(band).toBeVisible();
  await emitEvent(page, "document-imported", { documentId: b });
  await expect(toast(page)).toBeVisible();
  await noticeButton(page, "知らせ（1）").click();
  const list = noticeList(page);
  await expect(list).toBeVisible();

  const expectFramed = async (target: Locator, what: string) => {
    await expect
      .poll(async () => {
        const f = await frameOf(target);
        return f.border !== null && f.border.width === "1px" && f.colors.includes(f.border.color);
      }, what)
      .toBe(true);
  };
  const expectUnframed = async (target: Locator, what: string) => {
    await expect.poll(async () => (await frameOf(target)).border, what).toBeNull();
  };
  // ふだんの枠線: CSS の変数 `--border` の色の 1px（文字の色ではない）。
  const expectNormalFrame = async (target: Locator, what: string) => {
    await expect
      .poll(async () => {
        const f = await frameOf(target);
        const normal = await page.evaluate(() => {
          const probe = document.createElement("div");
          probe.style.color = "var(--border)";
          document.body.append(probe);
          const c = getComputedStyle(probe).color;
          probe.remove();
          return c;
        });
        return (
          f.border !== null &&
          f.border.width === "1px" &&
          f.border.color === normal &&
          !f.colors.includes(f.border.color)
        );
      }, what)
      .toBe(true);
  };

  await expect.poll(() => tabTextAlpha(unselected)).toBeCloseTo(1, 2);
  await expectFramed(band, "帯");
  await expectFramed(toast(page), "知らせ");
  await expectFramed(list, "知らせの一覧の枠");

  // F6 でタブの列に移したフォーカスの輪。
  await page.keyboard.press("Escape");
  await expect(list).toBeHidden();
  await editor(page).click();
  const ringWidth = () =>
    page.evaluate(() => getComputedStyle(document.activeElement as Element).outlineWidth);
  const selectedTab = documentTab(page, "b.md");
  for (let i = 0; i < 6; i++) {
    await page.keyboard.press("F6");
    if (await selectedTab.evaluate((el) => el === document.activeElement)) break;
  }
  await expect(selectedTab).toBeFocused();
  await expect.poll(ringWidth).toBe("3px");

  // 設定を外す（開き直さない）。
  await page.emulateMedia({ contrast: "no-preference" });
  await expect.poll(ringWidth).toBe("2px");
  await expect.poll(() => tabTextAlpha(unselected)).toBeCloseTo(0.7, 2);
  await expectUnframed(band, "帯");
  await expectNormalFrame(toast(page), "知らせ");
  await noticeButton(page, "知らせ").click();
  await expect(list).toBeVisible();
  await expectNormalFrame(list, "知らせの一覧の枠");
});
