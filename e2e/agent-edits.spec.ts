import { expect, type Locator, type Page, test } from "@playwright/test";
import { type AgentEditRecord, FakeCanonical } from "./support/fake-canonical";
import { emitEvent } from "./support/mock-ipc";

// エージェントの編集の見え方（docs/spec/agent-edits.md の「エージェントの色」「接続中のエージェント」「カーソル」
// 「強調」「編集の一覧」）の、文書のウィンドウの側の受け入れテスト。
// 画面を Vite で起動し、入口は e2e/fixtures/document-window.html（ラベル doc-1）。本体の正本と同期は
// e2e/support/fake-canonical.ts で模し、エージェントの編集は正本に入れた変更（FakeCanonical の agentEdit）と、
// 本体が送るイベント（記録・セッションの始まりと終わり）で模す（docs/adr/2026-11-28-agent-edit-events-to-window.md）。
// メニューの「表示」の「エージェントの編集」（Cmd+Shift+E）は本体のメニューなので、本体がウィンドウに送るイベントで模す。
// メニューの項目の名前とショートカット・WKWebView での見え方は docs/manual-tests/agent-edits.md で手で確かめる。
// 本体の側（AGENT-004、記録のイベントの中身、AGENT-013 の記録の寿命）は crates/with-editor-core/tests/acceptance/agent_edits.rs。
// 時刻はページのタイムゾーンを決めて確かめ、実時間では待たない（待ちは要素の状態で待つ）。

const SESSION_STARTED = "agent-session-started";
const SESSION_ENDED = "agent-session-ended";
const EDIT_ADDED = "agent-edit-added";
const MENU_AGENT_EDITS = "menu-agent-edits";

const COLORS = [
  "#2563eb",
  "#dc2626",
  "#16a34a",
  "#9333ea",
  "#ea580c",
  "#0891b2",
  "#db2777",
  "#65a30d",
];
const BLUE = COLORS[0];
const RED = COLORS[1];
const GREEN = COLORS[2];

const NO_AGENT = "エージェントの接続なし";
const EMPTY_LIST = "エージェントの編集はまだありません";
const CONFIRM_ALL = "すべて確認済みにする";

// 時刻の文字列が決まるよう、ページのタイムゾーンを決める（AGENT-018 は別のタイムゾーンでも確かめる）。
test.use({ timezoneId: "Asia/Tokyo" });

interface SessionPayload {
  sessionId: string;
  name: string;
  startedAt: string;
}

function session(sessionId: string, name: string, minute: number): SessionPayload {
  return {
    sessionId,
    name,
    startedAt: `2026-11-28T00:${String(minute).padStart(2, "0")}:00.000Z`,
  };
}

/** `#rrggbb` を、計算されたスタイルの形（`rgb(r, g, b)` / `rgba(r, g, b, a)`）にする。 */
function rgb(hex: string, alpha?: number): string {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  return alpha === undefined ? `rgb(${r}, ${g}, ${b})` : `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

/**
 * 文書のウィンドウを開く。本体につないだとき（開いたとき）に、`snapshot` の接続中のセッションと記録を受け取る。
 */
async function openWindow(
  page: Page,
  canonical: FakeCanonical,
  snapshot: { sessions: SessionPayload[]; edits: AgentEditRecord[] } = { sessions: [], edits: [] },
): Promise<void> {
  await page.addInitScript((s) => {
    (window as unknown as Record<string, unknown>).__AGENT_SNAPSHOT__ = s;
  }, snapshot);
  await canonical.attach(page, "doc-1", {
    agent_edits_connect: () => (window as unknown as Record<string, unknown>).__AGENT_SNAPSHOT__,
  });
  await page.goto("/e2e/fixtures/document-window.html");
  await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
  await expect(editor(page)).toContainText(canonical.content().split("\n")[0]);
  // 本体につなぎ終わる（つないだときの受け取りを呼ぶ）まで待つ。
  await expect
    .poll(() =>
      page.evaluate(() =>
        (window as unknown as { __IPC_CALLS__: { cmd: string }[] }).__IPC_CALLS__.some(
          (c) => c.cmd === "agent_edits_connect",
        ),
      ),
    )
    .toBe(true);
}

const editor = (page: Page): Locator => page.getByRole("textbox");
const statusBar = (page: Page): Locator => page.locator(".document-status");
const side = (page: Page): Locator => page.getByLabel("エージェントの編集");

/** 下端の欄の、`name` の名前の組の `●`。 */
function presenceMark(page: Page, name: string): Locator {
  return statusBar(page)
    .locator("span", { has: page.getByText(name, { exact: true }) })
    .getByText("●", { exact: true });
}

/** 下端の欄に並ぶ名前（左から）。 */
async function presenceNames(page: Page): Promise<string[]> {
  const text = (await statusBar(page).innerText()).replace(/\s+/g, "");
  return text
    .split("●")
    .map((s) => s.trim())
    .filter((s) => s !== "");
}

/** エディタの中で `text` がちょうど強調されている部分。 */
function highlight(page: Page, text: string): Locator {
  return editor(page)
    .locator("span")
    .filter({ hasText: new RegExp(`^${text}$`) })
    .first();
}

/** エディタの中の `name` の札。 */
function cursorLabel(page: Page, name: string): Locator {
  return editor(page).getByText(name, { exact: true });
}

/** エディタの中の `name` のカーソル（札を載せた縦の線）。 */
function cursorLine(page: Page, name: string): Locator {
  return cursorLabel(page, name).locator("..");
}

const css = (locator: Locator, property: string): Promise<string> =>
  locator.evaluate((el, p) => getComputedStyle(el).getPropertyValue(p), property);

/** `name` のカーソルがある行の、カーソルより前のテキスト（札の文字は数えない）と後ろのテキスト。 */
function aroundCursor(page: Page, name: string): Promise<{ before: string; after: string }> {
  return cursorLine(page, name).evaluate((cursor) => {
    const line = cursor.closest(".cm-line");
    if (!line) throw new Error("カーソルが行の中にない");
    const before = document.createRange();
    before.setStart(line, 0);
    before.setEndBefore(cursor);
    const after = document.createRange();
    after.setStartAfter(cursor);
    after.setEnd(line, line.childNodes.length);
    return { before: before.toString(), after: after.toString() };
  });
}

/** エディタの行の中身（エージェントのカーソルの札の文字は除く）。 */
async function lineTexts(page: Page): Promise<string[]> {
  return editor(page)
    .locator(".cm-line")
    .evaluateAll((lines) =>
      lines.map((line) => {
        const copy = line.cloneNode(true) as HTMLElement;
        copy.querySelectorAll("[contenteditable=false]").forEach((e) => e.remove());
        return copy.textContent ?? "";
      }),
    );
}

/** エージェントが編集したことにする（正本に入れ、記録を画面に送る）。 */
async function agentEdit(
  page: Page,
  canonical: FakeCanonical,
  args: {
    index: number;
    remove?: number;
    insert: string;
    editId: string;
    sessionId: string;
    agentName: string;
    tool?: string;
    at?: string;
  },
): Promise<AgentEditRecord> {
  const record = canonical.agentEdit(args.index, args.remove ?? 0, args.insert, {
    editId: args.editId,
    sessionId: args.sessionId,
    agentName: args.agentName,
    tool: args.tool ?? "insert_text",
    at: args.at ?? "2026-11-28T00:05:00.000Z",
  });
  await emitEvent(page, EDIT_ADDED, record);
  return record;
}

/** ウィンドウの中の、人間の入力の位置を `index`（UTF-16）に置く。 */
async function placeHumanCaret(page: Page, index: number): Promise<void> {
  await editor(page).click();
  await page.evaluate((i) => {
    const view = window.__documentWindow!.editor.view;
    view.dispatch({ selection: { anchor: i } });
    view.focus();
  }, index);
}

/** 強調の上に浮かぶ枠（一覧の行にも同じ名前のボタンがあるので、浮かぶ枠のボタンはこの中で探す）。 */
const tooltip = (page: Page): Locator => page.locator(".agent-edit-tooltip");

async function toggleList(page: Page): Promise<void> {
  await emitEvent(page, MENU_AGENT_EDITS, null);
}

// ---------------------------------------------------------------------------------------------

test("AGENT-001: claude-code が接続して insert_text で 追加の文 を入れたとき、追加の文 がエージェントの色の背景で強調され、その終わりに claude-code の札のカーソルが出て、下端に claude-code が出る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await expect(statusBar(page).getByText("claude-code", { exact: true })).toBeVisible();
  await expect(presenceMark(page, "claude-code")).toHaveCSS("color", rgb(BLUE));

  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
    tool: "insert_text",
  });

  await expect(highlight(page, "追加の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(cursorLabel(page, "claude-code")).toBeVisible();
  expect(await aroundCursor(page, "claude-code")).toEqual({ before: "追加の文", after: "" });
  await expect(statusBar(page).getByText("claude-code", { exact: true })).toBeVisible();
});

test("AGENT-002: AGENT-001 の強調の上にポインタを置いたとき、claude-code・時刻・insert_text と、「確認済みにする」「取り消す」が出る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
    tool: "insert_text",
    // Asia/Tokyo で 14:30。
    at: "2026-11-28T05:30:00.000Z",
  });

  await expect(page.getByText("claude-code · 14:30 · insert_text")).toHaveCount(0);
  await highlight(page, "追加の文").hover();
  await expect(page.getByText("claude-code · 14:30 · insert_text", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "確認済みにする", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "取り消す", exact: true })).toBeVisible();
});

test("AGENT-003: 2 つのエージェントが同じ文書を編集したとき、それぞれの強調とカーソルが別の色で出る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n三\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await emitEvent(page, SESSION_STARTED, session("s2", "claude-code #2", 2));
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await agentEdit(page, canonical, {
    index: canonical.content().indexOf("二"),
    insert: "別の文",
    editId: "e2",
    sessionId: "s2",
    agentName: "claude-code #2",
  });

  await expect(highlight(page, "追加の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(highlight(page, "別の文")).toHaveCSS("background-color", rgb(RED, 0.18));
  await expect(cursorLine(page, "claude-code")).toHaveCSS("background-color", rgb(BLUE));
  await expect(cursorLine(page, "claude-code #2")).toHaveCSS("background-color", rgb(RED));
  await expect(cursorLabel(page, "claude-code")).toHaveCSS("background-color", rgb(BLUE));
  await expect(cursorLabel(page, "claude-code #2")).toHaveCSS("background-color", rgb(RED));
  expect(await aroundCursor(page, "claude-code")).toEqual({ before: "追加の文", after: "" });
  expect(await aroundCursor(page, "claude-code #2")).toEqual({ before: "別の文", after: "二" });
});

test("AGENT-008: 「確認済みにする」を押したとき、強調が消え、一覧の状態が 確認済み になる", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await toggleList(page);
  await expect(side(page).getByText("未確認", { exact: true })).toHaveCount(1);
  await expect(highlight(page, "追加の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));

  await highlight(page, "追加の文").hover();
  await tooltip(page).getByRole("button", { name: "確認済みにする", exact: true }).click();

  await expect(side(page).getByText("確認済み", { exact: true })).toHaveCount(1);
  await expect(side(page).getByText("未確認", { exact: true })).toHaveCount(0);
  // 強調が消える（本文とカーソルは残る）。
  await expect(highlight(page, "追加の文")).toHaveCount(0);
  expect(await lineTexts(page)).toEqual(["一", "二", "追加の文"]);
  await expect(cursorLabel(page, "claude-code")).toBeVisible();
});

test("AGENT-011: 編集の一覧に 3 件あるとき、新しい順に並び、行を押すとその範囲が選ばれる。「すべて確認済みにする」で 未確認 の 3 件がすべて 確認済み になる", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n三\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  const texts = ["甲の文", "乙の文", "丙の文"];
  for (const [i, text] of texts.entries()) {
    await agentEdit(page, canonical, {
      index: canonical.content().indexOf(["一", "二", "三"][i]),
      insert: text,
      editId: `e${i + 1}`,
      sessionId: "s1",
      agentName: "claude-code",
      at: `2026-11-28T00:0${i + 1}:00.000Z`,
    });
  }
  await expect.poll(() => canonical.content()).toBe("甲の文一\n乙の文二\n丙の文三\n");
  await toggleList(page);

  const rows = side(page).getByRole("button").filter({ hasText: "claude-code" });
  await expect(rows).toHaveCount(3);
  await expect
    .poll(() => rows.locator(".agent-edits-text").allInnerTexts())
    .toEqual(["丙の文", "乙の文", "甲の文"]);
  await expect(side(page).getByText("未確認", { exact: true })).toHaveCount(3);

  const selection = () =>
    page.evaluate(() => {
      const { from, to } = window.__documentWindow!.editor.view.state.selection.main;
      return { from, to };
    });
  const content = canonical.content();
  for (const text of texts) {
    await rows.filter({ hasText: text }).click();
    const from = content.indexOf(text);
    await expect.poll(selection).toEqual({ from, to: from + text.length });
  }

  await side(page).getByRole("button", { name: CONFIRM_ALL }).click();
  await expect(side(page).getByText("確認済み", { exact: true })).toHaveCount(3);
  await expect(side(page).getByText("未確認", { exact: true })).toHaveCount(0);
  for (const text of texts) await expect(highlight(page, text)).toHaveCount(0);
});

test("AGENT-012: エージェントのセッションが終わったとき、そのエージェントのカーソルと下端の名前が消え、強調と編集の一覧は残る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  const s1 = session("s1", "claude-code", 1);
  const s2 = session("s2", "claude-code #2", 2);
  await emitEvent(page, SESSION_STARTED, s1);
  await emitEvent(page, SESSION_STARTED, s2);
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await agentEdit(page, canonical, {
    index: canonical.content().indexOf("二"),
    insert: "別の文",
    editId: "e2",
    sessionId: "s2",
    agentName: "claude-code #2",
  });
  await toggleList(page);
  await expect(cursorLabel(page, "claude-code #2")).toBeVisible();
  await expect(statusBar(page).getByText("claude-code #2", { exact: true })).toBeVisible();

  await emitEvent(page, SESSION_ENDED, s2);

  await expect(statusBar(page).getByText("claude-code #2", { exact: true })).toHaveCount(0);
  await expect(cursorLabel(page, "claude-code #2")).toHaveCount(0);
  // 強調と一覧の行は残る。
  await expect(highlight(page, "別の文")).toHaveCSS("background-color", rgb(RED, 0.18));
  await expect(side(page).getByRole("button").filter({ hasText: "別の文" })).toHaveCount(1);
  // 終わっていないエージェントはそのまま。
  await expect(statusBar(page).getByText("claude-code", { exact: true })).toBeVisible();
  await expect(cursorLabel(page, "claude-code")).toBeVisible();
  await expect(highlight(page, "追加の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
});

test("AGENT-013: エージェントの編集があるウィンドウを閉じて同じファイルを開き直したとき、強調と編集の一覧は出ない", async ({
  page,
  context,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await expect(highlight(page, "追加の文")).toBeVisible();
  await expect.poll(() => canonical.content()).toBe("一\n二\n追加の文");
  await page.close();

  // 同じファイルを開き直す。本体の記録は文書を閉じたときに消えるので、つないだときの記録は空
  // （crates/with-editor-core/tests/acceptance/agent_edits.rs の agent_013_...）。セッションはまだ続いている。
  const reopened = await context.newPage();
  const again = new FakeCanonical(canonical.content());
  await openWindow(reopened, again, { sessions: [session("s1", "claude-code", 1)], edits: [] });

  await expect(editor(reopened)).toContainText("追加の文");
  await expect(highlight(reopened, "追加の文")).toHaveCount(0);
  await expect(cursorLabel(reopened, "claude-code")).toHaveCount(0);
  await toggleList(reopened);
  await expect(side(reopened).getByText(EMPTY_LIST, { exact: true })).toBeVisible();
  await expect(side(reopened).getByRole("button").filter({ hasText: "追加の文" })).toHaveCount(0);
});

test("MCP-016: clientInfo.name が claude-code のセッションが 2 つ同時にあるとき、下端に claude-code と claude-code #2 が出る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await emitEvent(page, SESSION_STARTED, session("s2", "claude-code #2", 2));

  await expect.poll(() => presenceNames(page)).toEqual(["claude-code", "claude-code#2"]);
  await expect(statusBar(page).getByText("claude-code", { exact: true })).toBeVisible();
  await expect(statusBar(page).getByText("claude-code #2", { exact: true })).toBeVisible();
});

test("AGENT-014: エージェントが接続していないとき、文書のウィンドウの下端に「エージェントの接続なし」が出る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);

  await expect(statusBar(page)).toBeVisible();
  await expect(statusBar(page).getByText(NO_AGENT, { exact: true })).toBeVisible();
  // 下端の欄はウィンドウの下端にある。
  const bar = await statusBar(page).boundingBox();
  const viewport = page.viewportSize()!;
  expect(bar!.y + bar!.height).toBe(viewport.height);

  // 接続すると消え、セッションが終わってだれもいなくなると、また出る。
  const s1 = session("s1", "claude-code", 1);
  await emitEvent(page, SESSION_STARTED, s1);
  await expect(statusBar(page).getByText("claude-code", { exact: true })).toBeVisible();
  await expect(statusBar(page).getByText(NO_AGENT)).toHaveCount(0);
  await emitEvent(page, SESSION_ENDED, s1);
  await expect(statusBar(page).getByText(NO_AGENT, { exact: true })).toBeVisible();
});

test("AGENT-015: 文書を開いている間にセッション 1〜9 をこの順に始めたとき、下端の印と強調の色が 1 番目は #2563eb、2 番目は #dc2626、3 番目は #16a34a、9 番目は #2563eb になる", async ({
  page,
}) => {
  const lines = Array.from({ length: 9 }, (_, i) => `行${i + 1}`);
  const canonical = new FakeCanonical(`${lines.join("\n")}\n`);
  await openWindow(page, canonical);

  for (let i = 1; i <= 9; i++) {
    await emitEvent(page, SESSION_STARTED, session(`s${i}`, `agent-${i}`, i));
    await expect(statusBar(page).getByText(`agent-${i}`, { exact: true })).toBeVisible();
  }
  for (let i = 1; i <= 9; i++) {
    await agentEdit(page, canonical, {
      index: canonical.content().indexOf(`行${i}\n`) + `行${i}`.length,
      insert: `文${i}`,
      editId: `e${i}`,
      sessionId: `s${i}`,
      agentName: `agent-${i}`,
    });
  }

  // 下端は始まった順に並ぶ。
  await expect.poll(() => presenceNames(page)).toEqual(lines.map((_, i) => `agent-${i + 1}`));
  for (let i = 1; i <= 9; i++) {
    const color = COLORS[(i - 1) % COLORS.length];
    await expect(highlight(page, `文${i}`)).toBeVisible();
    expect(await css(presenceMark(page, `agent-${i}`), "color"), `${i} 番目の印`).toBe(rgb(color));
    expect(await css(highlight(page, `文${i}`), "background-color"), `${i} 番目の強調`).toBe(
      rgb(color, 0.18),
    );
  }
  // SPEC が挙げる 1・2・3・9 番目。
  expect(await css(presenceMark(page, "agent-1"), "color")).toBe(rgb(BLUE));
  expect(await css(presenceMark(page, "agent-2"), "color")).toBe(rgb(RED));
  expect(await css(presenceMark(page, "agent-3"), "color")).toBe(rgb(GREEN));
  expect(await css(presenceMark(page, "agent-9"), "color")).toBe(rgb(BLUE));
  expect(await css(highlight(page, "文9"), "background-color")).toBe(rgb(BLUE, 0.18));
});

test("AGENT-015: 別の文書のウィンドウでセッション A・B を始め、B が終わった後に B と同じ名前のセッション C を始めたとき、C には #dc2626 ではなく #16a34a が付く（仮定）", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);

  const a = session("sa", "agent-a", 1);
  const b = session("sb", "agent-b", 2);
  const c = session("sc", "agent-b", 3);
  await emitEvent(page, SESSION_STARTED, a);
  await emitEvent(page, SESSION_STARTED, b);
  await expect(presenceMark(page, "agent-b")).toHaveCSS("color", rgb(RED));
  await emitEvent(page, SESSION_ENDED, b);
  await expect(statusBar(page).getByText("agent-b", { exact: true })).toHaveCount(0);

  await emitEvent(page, SESSION_STARTED, c);
  await expect(statusBar(page).getByText("agent-b", { exact: true })).toBeVisible();
  await expect(presenceMark(page, "agent-b")).toHaveCSS("color", rgb(GREEN));
  await expect(presenceMark(page, "agent-a")).toHaveCSS("color", rgb(BLUE));

  // C の編集の強調も C の色になる。
  await agentEdit(page, canonical, {
    index: 1,
    insert: "シーの文",
    editId: "ec",
    sessionId: "sc",
    agentName: "agent-b",
  });
  await expect(highlight(page, "シーの文")).toHaveCSS("background-color", rgb(GREEN, 0.18));
});

test("AGENT-016: 文書を開く前にセッション A・B をこの順に始めていたとき、開いたウィンドウの下端に A・B の順に名前が出て、A に #2563eb、B に #dc2626 が付く。そのあと始めた C には #16a34a が付く（仮定）", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical, {
    sessions: [session("sa", "agent-a", 1), session("sb", "agent-b", 2)],
    edits: [],
  });

  await expect(presenceMark(page, "agent-a")).toHaveCSS("color", rgb(BLUE));
  await expect(presenceMark(page, "agent-b")).toHaveCSS("color", rgb(RED));
  await expect.poll(() => presenceNames(page)).toEqual(["agent-a", "agent-b"]);
  await expect(statusBar(page).getByText(NO_AGENT)).toHaveCount(0);

  await emitEvent(page, SESSION_STARTED, session("sc", "agent-c", 3));
  await expect(presenceMark(page, "agent-c")).toHaveCSS("color", rgb(GREEN));
  await expect.poll(() => presenceNames(page)).toEqual(["agent-a", "agent-b", "agent-c"]);
});

test("AGENT-017: AGENT-001 の強調の背景がエージェントの色を不透明度 0.18 にした色になり、カーソルは幅 2px のエージェントの色の線、札はエージェントの色の背景に白い文字になる（仮定）", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });

  // 強調。
  await expect(highlight(page, "追加の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  // カーソル: 幅 2px のエージェントの色の縦の線。
  const line = cursorLine(page, "claude-code");
  await expect(line).toBeVisible();
  const box = await line.boundingBox();
  expect(box!.width).toBe(2);
  expect(box!.height).toBeGreaterThan(box!.width);
  expect(await css(line, "background-color")).toBe(rgb(BLUE));
  // 札: エージェントの色の背景に白い文字で名前。線の上に出る。
  const label = cursorLabel(page, "claude-code");
  await expect(label).toBeVisible();
  expect(await css(label, "background-color")).toBe(rgb(BLUE));
  expect(await css(label, "color")).toBe("rgb(255, 255, 255)");
  const labelBox = await label.boundingBox();
  expect(labelBox!.y).toBeLessThan(box!.y);
  // カーソルは `追加の文` の終わりにある。
  expect(await aroundCursor(page, "claude-code")).toEqual({ before: "追加の文", after: "" });
});

for (const { timezoneId, at } of [
  { timezoneId: "Asia/Tokyo", at: "2026-11-28T00:05:00.000Z" },
  { timezoneId: "UTC", at: "2026-11-28T09:05:00.000Z" },
]) {
  test.describe(`タイムゾーン ${timezoneId}`, () => {
    test.use({ timezoneId });

    test(`AGENT-018: ローカルの時刻の 9 時 5 分に claude-code が insert_text で編集したとき、浮かぶ枠に claude-code · 09:05 · insert_text が出る（${timezoneId}）`, async ({
      page,
    }) => {
      const canonical = new FakeCanonical("一\n二\n");
      await openWindow(page, canonical);
      await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
      await agentEdit(page, canonical, {
        index: canonical.content().length,
        insert: "追加の文",
        editId: "e1",
        sessionId: "s1",
        agentName: "claude-code",
        tool: "insert_text",
        at,
      });

      await highlight(page, "追加の文").hover();
      await expect(
        page.getByText("claude-code · 09:05 · insert_text", { exact: true }),
      ).toBeVisible();
      await expect(page.getByRole("button", { name: "確認済みにする", exact: true })).toBeVisible();
      await expect(page.getByRole("button", { name: "取り消す", exact: true })).toBeVisible();
    });
  });
}

test("AGENT-019: AGENT-001 のあとに人間が 追加の文 より前に文字を打ったとき、強調は 追加の文 の上に、カーソルは 追加の文 の直後に留まる", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await expect(highlight(page, "追加の文")).toBeVisible();
  expect(await aroundCursor(page, "claude-code")).toEqual({ before: "追加の文", after: "" });

  // 前の行に打つ。
  await placeHumanCaret(page, 0);
  await page.keyboard.insertText("人間の");
  await expect.poll(() => canonical.content()).toBe("人間の一\n二\n追加の文");
  // 範囲のすぐ前（同じ行の行頭）に打つ。範囲には入らない。
  await placeHumanCaret(page, "人間の一\n二\n".length);
  await page.keyboard.insertText("前置き");
  await expect.poll(() => canonical.content()).toBe("人間の一\n二\n前置き追加の文");

  await expect(highlight(page, "追加の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(
    editor(page)
      .locator("span")
      .filter({ hasText: /前置き/ }),
  ).toHaveCount(0);
  expect(await lineTexts(page)).toEqual(["人間の一", "二", "前置き追加の文"]);
  expect(await aroundCursor(page, "claude-code")).toEqual({
    before: "前置き追加の文",
    after: "",
  });
  // 見た目でも、カーソルは強調の右端にある。
  const mark = await highlight(page, "追加の文").boundingBox();
  const cursor = await cursorLine(page, "claude-code").boundingBox();
  expect(Math.abs(cursor!.x - (mark!.x + mark!.width))).toBeLessThanOrEqual(2);
  expect(cursor!.y).toBeLessThan(mark!.y + mark!.height);
  expect(cursor!.y + cursor!.height).toBeGreaterThan(mark!.y);
});

test("AGENT-019: replace_text で newText を空にして 消す文 を消したとき、消した位置にカーソルが出る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n前消す文後\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await agentEdit(page, canonical, {
    index: canonical.content().indexOf("消す文"),
    remove: 3,
    insert: "",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
    tool: "replace_text",
  });

  await expect(cursorLabel(page, "claude-code")).toBeVisible();
  await expect.poll(() => lineTexts(page)).toEqual(["一", "前後", "二", ""]);
  expect(await aroundCursor(page, "claude-code")).toEqual({ before: "前", after: "後" });
});

test("AGENT-020: ウィンドウを開いたときは右の欄が出ていない。「エージェントの編集」で幅 320px の右の欄に一覧が出て、もう一度選ぶと隠れる。編集が 0 件のときは「エージェントの編集はまだありません」が出て、「すべて確認済みにする」は押せない（仮定）", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  const sideVisible = () =>
    page.evaluate(() => window.__documentWindow!.layout.side.checkVisibility());

  // 開いたときは出ていない。エディタが右端まで届く。
  expect(await sideVisible()).toBe(false);
  await expect(side(page)).toBeHidden();
  const viewport = page.viewportSize()!;
  const before = await page.locator(".cm-editor").boundingBox();
  expect(before!.x + before!.width).toBe(viewport.width);

  // 出す。
  await toggleList(page);
  await expect(side(page)).toBeVisible();
  await expect.poll(sideVisible).toBe(true);
  const box = await page.evaluate(() => {
    const r = window.__documentWindow!.layout.side.getBoundingClientRect();
    return { left: r.left, right: r.right, width: r.width };
  });
  // 一覧の幅は 320px（エディタとの境の線は数えない）で、ウィンドウの右端に付く。
  const list = await side(page).boundingBox();
  expect(list!.width).toBe(320);
  expect(list!.x + list!.width).toBe(viewport.width);
  expect(box.right).toBe(viewport.width);
  expect(box.width).toBeLessThanOrEqual(321);
  // エディタは右の欄の左までを使う。
  const during = await page.locator(".cm-editor").boundingBox();
  expect(during!.x + during!.width).toBe(box.left);
  await expect(side(page).getByText(EMPTY_LIST, { exact: true })).toBeVisible();
  await expect(side(page).getByRole("button", { name: CONFIRM_ALL })).toBeDisabled();

  // もう一度選ぶと隠れる。
  await toggleList(page);
  await expect.poll(sideVisible).toBe(false);
  await expect(side(page)).toBeHidden();
  const after = await page.locator(".cm-editor").boundingBox();
  expect(after!.x + after!.width).toBe(viewport.width);
});

test("AGENT-021: 1 行目が 31 文字以上のテキストを入れたとき、一覧の行に先頭の 30 文字と … が出る（仮定）", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  const thirtyOne = "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほま";
  expect(thirtyOne).toHaveLength(31);
  const thirty = thirtyOne.slice(0, 30);
  const long = `${"0123456789".repeat(4)}\n二行目`;
  await agentEdit(page, canonical, {
    index: 0,
    insert: `${thirtyOne}\n`,
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await agentEdit(page, canonical, {
    index: 0,
    insert: `${long}\n`,
    editId: "e2",
    sessionId: "s1",
    agentName: "claude-code",
  });
  // 30 文字ちょうどなら切らない。
  await agentEdit(page, canonical, {
    index: 0,
    insert: `${"ア".repeat(30)}\n`,
    editId: "e3",
    sessionId: "s1",
    agentName: "claude-code",
  });

  await toggleList(page);
  await expect(side(page)).toBeVisible();
  await expect(side(page).getByText(`${thirty}…`, { exact: true })).toBeVisible();
  await expect(side(page).getByText(`${"0123456789".repeat(3)}…`, { exact: true })).toBeVisible();
  await expect(side(page).getByText("ア".repeat(30), { exact: true })).toBeVisible();
  await expect(side(page).getByText(thirtyOne)).toHaveCount(0);
  await expect(side(page).getByText("二行目")).toHaveCount(0);
});

test("AGENT-021: 消しただけの編集の行には （削除）消す文 が出て、行を押すと消した位置にカーソルが置かれる（仮定）", async ({
  page,
}) => {
  const filler = Array.from({ length: 80 }, (_, i) => `埋め${i + 1}`).join("\n");
  const canonical = new FakeCanonical(`一\n${filler}\n前消す文後\n`);
  await page.setViewportSize({ width: 1000, height: 400 });
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  const index = canonical.content().indexOf("消す文");
  await agentEdit(page, canonical, {
    index,
    remove: 3,
    insert: "",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
    tool: "replace_text",
  });
  // 先頭に入れた別の編集。
  await agentEdit(page, canonical, {
    index: 0,
    insert: "先頭の文",
    editId: "e2",
    sessionId: "s1",
    agentName: "claude-code",
  });
  const deletedAt = index + "先頭の文".length;
  await expect.poll(() => canonical.content()).toContain("前後");

  await toggleList(page);
  const row = side(page).getByRole("button").filter({ hasText: "（削除）消す文" });
  await expect(row.getByText("（削除）消す文", { exact: true })).toBeVisible();
  await expect(row).toHaveCount(1);

  // 押す前は、消した位置は見えていない。
  await expect(editor(page).getByText("前後", { exact: true })).not.toBeInViewport();
  await row.click();
  const selection = () =>
    page.evaluate(() => {
      const { anchor, head } = window.__documentWindow!.editor.view.state.selection.main;
      return { anchor, head };
    });
  await expect.poll(selection).toEqual({ anchor: deletedAt, head: deletedAt });
  await expect(editor(page).getByText("前後", { exact: true })).toBeInViewport();
});

test("AGENT-022: 一覧の編集がすべて確認済みのとき、「すべて確認済みにする」は押せない", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await agentEdit(page, canonical, {
    index: 0,
    insert: "甲の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "乙の文",
    editId: "e2",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await toggleList(page);
  const confirmAll = side(page).getByRole("button", { name: CONFIRM_ALL });
  await expect(confirmAll).toBeEnabled();

  // 浮かぶ枠の「確認済みにする」で 1 件ずつ確認済みにする。1 件残っている間は押せる。
  await highlight(page, "甲の文").hover();
  await tooltip(page).getByRole("button", { name: "確認済みにする", exact: true }).click();
  await expect(side(page).getByText("確認済み", { exact: true })).toHaveCount(1);
  await expect(confirmAll).toBeEnabled();

  await highlight(page, "乙の文").hover();
  await tooltip(page).getByRole("button", { name: "確認済みにする", exact: true }).click();
  await expect(side(page).getByText("確認済み", { exact: true })).toHaveCount(2);
  await expect(side(page).getByText("未確認", { exact: true })).toHaveCount(0);
  await expect(confirmAll).toBeDisabled();
});

test("AGENT-022: 「すべて確認済みにする」ですべて確認済みにしたあと、「すべて確認済みにする」は押せない", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  for (const [i, text] of ["甲の文", "乙の文", "丙の文"].entries()) {
    await agentEdit(page, canonical, {
      index: 0,
      insert: text,
      editId: `e${i}`,
      sessionId: "s1",
      agentName: "claude-code",
    });
  }
  await toggleList(page);
  const confirmAll = side(page).getByRole("button", { name: CONFIRM_ALL });
  await expect(side(page).getByText("未確認", { exact: true })).toHaveCount(3);
  await expect(confirmAll).toBeEnabled();

  await confirmAll.click();
  await expect(side(page).getByText("確認済み", { exact: true })).toHaveCount(3);
  await expect(confirmAll).toBeDisabled();
});
