import { expect, type Locator, type Page, test } from "@playwright/test";
import { type AgentEditRecord, FakeCanonical } from "./support/fake-canonical";
import { emitEvent } from "./support/mock-ipc";
import { agentColor, resetAgentColors } from "./support/fake-agent-colors";

// 本体の色の割り当ては起動ごと。テストごとに起動し直したことにする。
test.beforeEach(() => resetAgentColors());

// エージェントの編集の見え方（docs/spec/agent-edits.md の「エージェントの色」「接続中のエージェント」「カーソル」
// 「強調」「編集の一覧」）の、文書のウィンドウの側の受け入れテスト。
// 画面を Vite で起動し、入口は e2e/fixtures/document-window.html（ラベル window-1）。本体の正本と同期は
// e2e/support/fake-canonical.ts で模し、エージェントの編集は正本に入れた変更（FakeCanonical の agentEdit）と、
// 本体が送るイベント（記録・セッションの始まりと終わり）で模す（docs/adr/2026-11-28-agent-edit-events-to-window.md）。
// メニューの「表示」の「エージェントの編集」（Cmd+Shift+E）は本体のメニューなので、本体がウィンドウに送るイベントで模す。
// メニューの項目の名前とショートカット・WKWebView での見え方は docs/manual-tests/agent-edits.md で手で確かめる。
// 本体の側（AGENT-004、記録のイベントの中身、AGENT-013 の記録の寿命）は crates/with-editor-core/tests/acceptance/agent_edits.rs。
// 時刻はページのタイムゾーンを決めて確かめ、実時間では待たない（待ちは要素の状態で待つ）。
// 状態と取り消し（AGENT-005〜010・023〜027）は画面で確かめ、取り消しのあとに本体（read_document）から見える本文は
// crates/with-editor-core/tests/acceptance/agent_edits.rs でも確かめる。正本の内容（FakeCanonical の content）を read_document の代わりにする。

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
  color: string;
  startedAt: string;
}

function session(sessionId: string, name: string, minute: number): SessionPayload {
  return {
    sessionId,
    name,
    color: agentColor(name),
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
  await canonical.attach(page, "window-1", {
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
const side = (page: Page): Locator => page.getByRole("region", { name: "エージェントの編集" });

/** 下端の欄の、`name` の名前の組の `●`。 */
function presenceMark(page: Page, name: string): Locator {
  return statusBar(page)
    .locator("span", { has: page.getByText(name, { exact: true }) })
    .getByText("●", { exact: true });
}

/** 下端の欄に並ぶ名前（左から）。 */
async function presenceNames(page: Page): Promise<string[]> {
  const text = (await statusBar(page).locator(".agent-presence").innerText()).replace(/\s+/g, "");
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

/** 編集の一覧の、`text` を含む行（行そのもののボタンと、「確認済みにする」「取り消す」を含む）。 */
function listItem(page: Page, text: string): Locator {
  return side(page).getByRole("listitem").filter({ hasText: text });
}

const CONFIRM = "確認済みにする";
const REVERT = "取り消す";
const CANNOT_REVERT = "この編集のあとに範囲が変わったため取り消せません";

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

test("AGENT-003: 名前のもと（clientInfo.name）の違う 2 つのエージェントが同じ文書を編集したとき、それぞれの強調とカーソルが別の色で出る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n三\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await emitEvent(page, SESSION_STARTED, session("s2", "codex", 2));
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
    agentName: "codex",
  });

  await expect(highlight(page, "追加の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(highlight(page, "別の文")).toHaveCSS("background-color", rgb(RED, 0.18));
  await expect(cursorLine(page, "claude-code")).toHaveCSS("background-color", rgb(BLUE));
  await expect(cursorLine(page, "codex")).toHaveCSS("background-color", rgb(RED));
  await expect(cursorLabel(page, "claude-code")).toHaveCSS("background-color", rgb(BLUE));
  await expect(cursorLabel(page, "codex")).toHaveCSS("background-color", rgb(RED));
  expect(await aroundCursor(page, "claude-code")).toEqual({ before: "追加の文", after: "" });
  expect(await aroundCursor(page, "codex")).toEqual({ before: "別の文", after: "二" });
});

test("AGENT-057: claude-code のセッションが 2 つ同時にあり、それぞれが編集したとき、下端の claude-code と claude-code #2 の印、強調、カーソルが同じ色で、札が claude-code と claude-code #2 になる。その後に始めた codex には #dc2626 が付く", async ({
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
  await expect(highlight(page, "別の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(cursorLine(page, "claude-code")).toHaveCSS("background-color", rgb(BLUE));
  await expect(cursorLine(page, "claude-code #2")).toHaveCSS("background-color", rgb(BLUE));
  await expect(cursorLabel(page, "claude-code")).toHaveCSS("background-color", rgb(BLUE));
  await expect(cursorLabel(page, "claude-code #2")).toHaveCSS("background-color", rgb(BLUE));
  expect(await aroundCursor(page, "claude-code")).toEqual({ before: "追加の文", after: "" });
  expect(await aroundCursor(page, "claude-code #2")).toEqual({ before: "別の文", after: "二" });
  await expect(presenceMark(page, "claude-code")).toHaveCSS("color", rgb(BLUE));
  await expect(presenceMark(page, "claude-code #2")).toHaveCSS("color", rgb(BLUE));

  await emitEvent(page, SESSION_STARTED, session("s3", "codex", 3));
  await expect(presenceMark(page, "codex")).toHaveCSS("color", rgb(RED));
});

test("AGENT-008: 「確認済みにする」を押したとき、強調が消え、一覧の状態が 確認済み になり、「取り消す」はまだ押せる", async ({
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

  // 「取り消す」はまだ押せる（強調が消えたので、一覧の行のボタンで確かめる）。
  const item = listItem(page, "追加の文");
  const revert = item.getByRole("button", { name: REVERT, exact: true });
  await expect(revert).toBeEnabled();
  await expect(item.getByText(CANNOT_REVERT, { exact: true })).toHaveCount(0);
  await revert.click();
  await expect.poll(() => canonical.content()).toBe("一\n二\n");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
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
  // 強調と一覧の行は残る（claude-code #2 の色は claude-code と同じ）。
  await expect(highlight(page, "別の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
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

test("AGENT-055: アプリを起動してから clientInfo.name がそれぞれ違うセッション 1〜9 をこの順に始めたとき、下端の印と強調の色が 1 番目は #2563eb、2 番目は #dc2626、3 番目は #16a34a、9 番目は #2563eb になる", async ({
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

test("AGENT-056: claude-code のセッション A が編集して終わった後に codex を始め、その後に名前の前後に空白のある claude-code のセッション B が編集したとき、B の下端の印・強調・カーソルが A と同じ #2563eb になり、codex は #dc2626 になる", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);

  const a = session("sa", "claude-code", 1);
  await emitEvent(page, SESSION_STARTED, a);
  await agentEdit(page, canonical, {
    index: 1,
    insert: "エーの文",
    editId: "ea",
    sessionId: "sa",
    agentName: "claude-code",
  });
  await expect(highlight(page, "エーの文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await emitEvent(page, SESSION_ENDED, a);
  await expect(statusBar(page).getByText("claude-code", { exact: true })).toHaveCount(0);

  await emitEvent(page, SESSION_STARTED, session("sc", "codex", 2));
  // 本体は名前の前後の空白を除いた claude-code を名前にして送る（MCP-030）。
  await emitEvent(page, SESSION_STARTED, session("sb", "claude-code", 3));
  await agentEdit(page, canonical, {
    index: canonical.content().indexOf("二"),
    insert: "ビーの文",
    editId: "eb",
    sessionId: "sb",
    agentName: "claude-code",
  });

  await expect(presenceMark(page, "claude-code")).toHaveCSS("color", rgb(BLUE));
  await expect(presenceMark(page, "codex")).toHaveCSS("color", rgb(RED));
  await expect(highlight(page, "ビーの文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(cursorLine(page, "claude-code")).toHaveCSS("background-color", rgb(BLUE));
});

test("AGENT-016: 文書を開く前にセッション A・B をこの順に始めていたとき、開いたウィンドウの下端に A・B の順に名前が出て、A に #2563eb、B に #dc2626 が付く。そのあと始めた C には #16a34a が付く", async ({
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

test("AGENT-017: AGENT-001 の強調の背景がエージェントの色を不透明度 0.18 にした色になり、カーソルは幅 2px のエージェントの色の線、札はエージェントの色の背景に白い文字になる", async ({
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

test("AGENT-054: コントラストを上げる設定で AGENT-001 の編集が入ったとき、強調の背景が不透明度 0.35、カーソルの線が幅 3px になり、設定を外すと開き直さずに 0.18・2px に戻る", async ({
  page,
}) => {
  await page.emulateMedia({ contrast: "more" });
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

  const line = cursorLine(page, "claude-code");
  await expect(highlight(page, "追加の文")).toHaveCSS("background-color", rgb(BLUE, 0.35));
  await expect(line).toBeVisible();
  await expect.poll(async () => (await line.boundingBox())!.width).toBe(3);
  expect(await css(line, "background-color")).toBe(rgb(BLUE));

  // 設定を外す（開き直さない）。
  await page.emulateMedia({ contrast: "no-preference" });
  await expect(highlight(page, "追加の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect.poll(async () => (await line.boundingBox())!.width).toBe(2);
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

test("AGENT-020: ウィンドウを開いたときは右の欄が出ていない。「エージェントの編集」で幅 320px の右の欄に一覧が出て、もう一度選ぶと隠れる。編集が 0 件のときは「エージェントの編集はまだありません」が出て、「すべて確認済みにする」は押せない", async ({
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

test("AGENT-021: 1 行目が 31 文字以上のテキストを入れたとき、一覧の行に先頭の 30 文字と … が出る", async ({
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

test("AGENT-021: 消しただけの編集の行には （削除）消す文 が出て、行を押すと消した位置にカーソルが置かれる", async ({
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

// --- 状態と取り消し（docs/spec/agent-edits.md の「状態」「取り消し」） -------------------------------

/** エージェントが `replace_text` で `oldText` を `newText` にしたことにする。 */
async function replaceText(
  page: Page,
  canonical: FakeCanonical,
  oldText: string,
  newText: string,
  editId: string,
): Promise<AgentEditRecord> {
  const index = canonical.content().indexOf(oldText);
  expect(index).toBeGreaterThanOrEqual(0);
  return agentEdit(page, canonical, {
    index,
    remove: oldText.length,
    insert: newText,
    editId,
    sessionId: "s1",
    agentName: "claude-code",
    tool: "replace_text",
  });
}

/** `古い文` を `新しい文` にした文書のウィンドウを、一覧を出した状態で用意する（AGENT-005 の前提）。 */
async function openWithReplacedText(
  page: Page,
  before = "一\n古い文\n二\n",
): Promise<FakeCanonical> {
  const canonical = new FakeCanonical(before);
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await replaceText(page, canonical, "古い文", "新しい文", "e1");
  await expect.poll(() => canonical.content()).toBe(before.replace("古い文", "新しい文"));
  await toggleList(page);
  await expect(listItem(page, "新しい文").getByText("未確認", { exact: true })).toBeVisible();
  return canonical;
}

/** 人間が文書のウィンドウで Cmd+Z（`redo` なら Cmd+Shift+Z）を押す。 */
async function humanUndo(page: Page, redo = false): Promise<void> {
  await editor(page).focus();
  await page.keyboard.press(redo ? "ControlOrMeta+Shift+KeyZ" : "ControlOrMeta+z");
}

const selectionOf = (page: Page) =>
  page.evaluate(() => {
    const { anchor, head } = window.__documentWindow!.editor.view.state.selection.main;
    return { anchor, head };
  });

test("AGENT-005: replace_text で 古い文 を 新しい文 にしたあと「取り消す」を押したとき、本文が 古い文 に戻り、一覧の状態が 取り消し済み になり、強調が消える", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page);
  await expect(highlight(page, "新しい文")).toHaveCSS("background-color", rgb(BLUE, 0.18));

  await highlight(page, "新しい文").hover();
  await tooltip(page).getByRole("button", { name: REVERT, exact: true }).click();

  await expect.poll(() => canonical.content()).toBe("一\n古い文\n二\n");
  await expect.poll(() => lineTexts(page)).toEqual(["一", "古い文", "二", ""]);
  const item = listItem(page, "新しい文");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
  await expect(item.getByText("未確認", { exact: true })).toHaveCount(0);
  await expect(highlight(page, "新しい文")).toHaveCount(0);
  await expect(highlight(page, "古い文")).toHaveCount(0);
});

test("AGENT-006: 編集 A・B の順に別の箇所を編集したあと、A の「取り消す」を押したとき、A だけが戻り、B はそのまま残る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("古い甲\n古い乙\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await replaceText(page, canonical, "古い甲", "新しい甲", "eA");
  await replaceText(page, canonical, "古い乙", "新しい乙", "eB");
  await expect.poll(() => canonical.content()).toBe("新しい甲\n新しい乙\n");
  await toggleList(page);

  await listItem(page, "新しい甲").getByRole("button", { name: REVERT, exact: true }).click();

  await expect.poll(() => canonical.content()).toBe("古い甲\n新しい乙\n");
  await expect(listItem(page, "新しい甲").getByText("取り消し済み", { exact: true })).toBeVisible();
  // B はそのまま（状態・強調・取り消せること）。
  const b = listItem(page, "新しい乙");
  await expect(b.getByText("未確認", { exact: true })).toBeVisible();
  await expect(b.getByRole("button", { name: REVERT, exact: true })).toBeEnabled();
  await expect(highlight(page, "新しい乙")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(highlight(page, "古い甲")).toHaveCount(0);
});

test("AGENT-007: 新しい文 の中に人間が とても と打ったとき 変更済み になり「取り消す」を押せず理由が出る。Cmd+Z で とても を消すと 未確認 に戻り取り消せる", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page);
  const item = listItem(page, "新しい文");

  await placeHumanCaret(page, canonical.content().indexOf("新しい文") + "新しい".length);
  await page.keyboard.insertText("とても");
  await expect.poll(() => canonical.content()).toBe("一\n新しいとても文\n二\n");

  await expect(item.getByText("変更済み", { exact: true })).toBeVisible();
  await highlight(page, "新しいとても文").hover();
  await expect(tooltip(page).getByRole("button", { name: REVERT, exact: true })).toBeDisabled();
  await expect(tooltip(page).getByText(CANNOT_REVERT, { exact: true })).toBeVisible();

  await humanUndo(page);
  await expect.poll(() => canonical.content()).toBe("一\n新しい文\n二\n");
  await expect(item.getByText("未確認", { exact: true })).toBeVisible();
  await expect(item.getByText("変更済み", { exact: true })).toHaveCount(0);
  await highlight(page, "新しい文").hover();
  await expect(tooltip(page).getByRole("button", { name: REVERT, exact: true })).toBeEnabled();
  await expect(tooltip(page).getByText(CANNOT_REVERT, { exact: true })).toHaveCount(0);
  await expect(item.getByRole("button", { name: REVERT, exact: true })).toBeEnabled();
  await expect(item.getByText(CANNOT_REVERT, { exact: true })).toHaveCount(0);

  // 取り消せる。
  await item.getByRole("button", { name: REVERT, exact: true }).click();
  await expect.poll(() => canonical.content()).toBe("一\n古い文\n二\n");
});

test("AGENT-009: AGENT-005 の取り消しのあとに人間が Cmd+Z を押したとき、本文が 新しい文 に戻り、状態が 未確認 に戻る", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page);
  const item = listItem(page, "新しい文");
  await item.getByRole("button", { name: REVERT, exact: true }).click();
  await expect.poll(() => canonical.content()).toBe("一\n古い文\n二\n");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();

  await humanUndo(page);

  await expect.poll(() => canonical.content()).toBe("一\n新しい文\n二\n");
  await expect(item.getByText("未確認", { exact: true })).toBeVisible();
  await expect(item.getByText("取り消し済み", { exact: true })).toHaveCount(0);
  // 未確認なので強調も戻り、また取り消せる。
  await expect(highlight(page, "新しい文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(item.getByRole("button", { name: REVERT, exact: true })).toBeEnabled();
});

test("AGENT-010: replace_text で newText を空にして 消す文 を消したとき、強調は出ず、一覧に出る。「取り消す」で消した位置に 消す文 が戻る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n前消す文後\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await replaceText(page, canonical, "消す文", "", "e1");
  await expect.poll(() => canonical.content()).toBe("一\n前後\n二\n");

  // 強調は出ない（強調の背景の要素がない）。
  await expect(editor(page).locator("span").filter({ hasText: /前|後/ })).toHaveCount(0);
  await toggleList(page);
  const item = listItem(page, "（削除）消す文");
  await expect(item).toHaveCount(1);
  await expect(item.getByText("未確認", { exact: true })).toBeVisible();

  await item.getByRole("button", { name: REVERT, exact: true }).click();
  await expect.poll(() => canonical.content()).toBe("一\n前消す文後\n二\n");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
});

test("AGENT-023: AGENT-007 で 変更済み になったとき、一覧の行の「取り消す」も押せず、ボタンの下に理由が出る。強調は 未確認 と同じ見た目で出たまま", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page);
  const item = listItem(page, "新しい文");
  const unconfirmedBackground = await css(highlight(page, "新しい文"), "background-color");
  expect(unconfirmedBackground).toBe(rgb(BLUE, 0.18));

  await placeHumanCaret(page, canonical.content().indexOf("新しい文") + "新しい".length);
  await page.keyboard.insertText("とても");
  await expect.poll(() => canonical.content()).toBe("一\n新しいとても文\n二\n");
  await expect(item.getByText("変更済み", { exact: true })).toBeVisible();

  const revert = item.getByRole("button", { name: REVERT, exact: true });
  await expect(revert).toBeDisabled();
  const reason = item.getByText(CANNOT_REVERT, { exact: true });
  await expect(reason).toBeVisible();
  const buttonBox = (await revert.boundingBox())!;
  const reasonBox = (await reason.boundingBox())!;
  expect(reasonBox.y).toBeGreaterThanOrEqual(buttonBox.y + buttonBox.height - 1);
  // 「確認済みにする」も押せない（未確認のときだけ押せる）。
  await expect(item.getByRole("button", { name: CONFIRM, exact: true })).toBeDisabled();
  // 強調は未確認と同じ見た目。
  await expect(highlight(page, "新しいとても文")).toHaveCSS(
    "background-color",
    unconfirmedBackground,
  );
});

test("AGENT-024: AGENT-005 で取り消した編集の行には「確認済みにする」「取り消す」が出ない。戻った 古い文 の中に打っても 取り消し済み のまま", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page);
  const item = listItem(page, "新しい文");
  await item.getByRole("button", { name: REVERT, exact: true }).click();
  await expect.poll(() => canonical.content()).toBe("一\n古い文\n二\n");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
  await expect(item.getByRole("button", { name: CONFIRM, exact: true })).toHaveCount(0);
  await expect(item.getByRole("button", { name: REVERT, exact: true })).toHaveCount(0);

  await placeHumanCaret(page, canonical.content().indexOf("古い文") + "古い".length);
  await page.keyboard.insertText("とても");
  await expect.poll(() => canonical.content()).toBe("一\n古いとても文\n二\n");

  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
  await expect(item.getByText("変更済み", { exact: true })).toHaveCount(0);
  await expect(item.getByRole("button", { name: CONFIRM, exact: true })).toHaveCount(0);
  await expect(item.getByRole("button", { name: REVERT, exact: true })).toHaveCount(0);
  await expect(highlight(page, "古いとても文")).toHaveCount(0);
});

test("AGENT-025: AGENT-009 の Cmd+Z のあとに Cmd+Shift+Z を押したとき、本文が 古い文 に戻り、取り消し済み になって強調が消える", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page);
  const item = listItem(page, "新しい文");
  await item.getByRole("button", { name: REVERT, exact: true }).click();
  await expect.poll(() => canonical.content()).toBe("一\n古い文\n二\n");
  await humanUndo(page);
  await expect.poll(() => canonical.content()).toBe("一\n新しい文\n二\n");
  await expect(highlight(page, "新しい文")).toHaveCSS("background-color", rgb(BLUE, 0.18));

  await humanUndo(page, true);

  await expect.poll(() => canonical.content()).toBe("一\n古い文\n二\n");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
  await expect(highlight(page, "新しい文")).toHaveCount(0);
  await expect(highlight(page, "古い文")).toHaveCount(0);
});

test("AGENT-025: 確認済み にした編集を取り消してから Cmd+Z を押したとき、状態が 確認済み に戻り、強調は出ない", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page);
  const item = listItem(page, "新しい文");
  await item.getByRole("button", { name: CONFIRM, exact: true }).click();
  await expect(item.getByText("確認済み", { exact: true })).toBeVisible();
  await expect(highlight(page, "新しい文")).toHaveCount(0);
  await item.getByRole("button", { name: REVERT, exact: true }).click();
  await expect.poll(() => canonical.content()).toBe("一\n古い文\n二\n");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();

  await humanUndo(page);

  await expect.poll(() => canonical.content()).toBe("一\n新しい文\n二\n");
  await expect(item.getByText("確認済み", { exact: true })).toBeVisible();
  await expect(item.getByText("未確認", { exact: true })).toHaveCount(0);
  await expect.poll(() => lineTexts(page)).toEqual(["一", "新しい文", "二", ""]);
  await expect(highlight(page, "新しい文")).toHaveCount(0);
});

test("AGENT-026: newText を空にして 消す文 を消したあと、人間がその位置に文字を打っても 未確認 のままで「取り消す」を押せ、押すと消した位置に 消す文 が戻る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n前消す文後\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await replaceText(page, canonical, "消す文", "", "e1");
  await expect.poll(() => canonical.content()).toBe("一\n前後\n二\n");
  await toggleList(page);
  const item = listItem(page, "（削除）消す文");

  await placeHumanCaret(page, "一\n前".length);
  await page.keyboard.insertText("人");
  await expect.poll(() => canonical.content()).toBe("一\n前人後\n二\n");

  await expect(item.getByText("未確認", { exact: true })).toBeVisible();
  await expect(item.getByText("変更済み", { exact: true })).toHaveCount(0);
  const revert = item.getByRole("button", { name: REVERT, exact: true });
  await expect(revert).toBeEnabled();
  await expect(item.getByText(CANNOT_REVERT, { exact: true })).toHaveCount(0);

  await revert.click();
  // 消した位置（「前」と「後」の間。打った「人」のどちら側かは決めていない）に戻る。人間の文字は残る。
  await expect.poll(() => canonical.content()).toMatch(/^一\n前(人消す文|消す文人)後\n二\n$/);
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
});

test("AGENT-027: AGENT-005 の取り消しのあとにエージェントが read_document を呼んだとき、古い文 を含む本文が返り、編集の一覧の件数は取り消しの前と変わらない", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page);
  const rows = side(page).getByRole("listitem");
  const before = await rows.count();
  expect(before).toBe(1);

  await listItem(page, "新しい文").getByRole("button", { name: REVERT, exact: true }).click();
  await expect(listItem(page, "新しい文").getByText("取り消し済み", { exact: true })).toBeVisible();

  // read_document が読む正本の内容。
  await expect.poll(() => canonical.content()).toBe("一\n古い文\n二\n");
  expect(canonical.content()).toContain("古い文");
  await expect(rows).toHaveCount(before);
});

test("AGENT-008・AGENT-024（振る舞いの本文）: 一覧の行の「確認済みにする」は 未確認 のときだけ押せ、行のボタンを押しても行のスクロール・選択はしない", async ({
  page,
}) => {
  const filler = Array.from({ length: 80 }, (_, i) => `埋め${i + 1}`).join("\n");
  const canonical = new FakeCanonical(`一\n${filler}\n古い甲\n古い乙\n`);
  await page.setViewportSize({ width: 1000, height: 400 });
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await replaceText(page, canonical, "古い甲", "新しい甲", "eA");
  await replaceText(page, canonical, "古い乙", "新しい乙", "eB");
  await expect.poll(() => canonical.content()).toContain("新しい甲\n新しい乙");
  await toggleList(page);

  await placeHumanCaret(page, 0);
  const scrollTop = () => page.locator(".cm-scroller").evaluate((e) => e.scrollTop);
  await expect.poll(() => selectionOf(page)).toEqual({ anchor: 0, head: 0 });
  const top = await scrollTop();
  await expect(editor(page).getByText("新しい甲", { exact: true })).not.toBeInViewport();

  const a = listItem(page, "新しい甲");
  const confirm = a.getByRole("button", { name: CONFIRM, exact: true });
  await expect(confirm).toBeEnabled();
  await confirm.click();
  await expect(a.getByText("確認済み", { exact: true })).toBeVisible();
  // 確認済みの行の「確認済みにする」は押せない。
  await expect(confirm).toBeDisabled();
  expect(await selectionOf(page)).toEqual({ anchor: 0, head: 0 });
  expect(await scrollTop()).toBe(top);

  const b = listItem(page, "新しい乙");
  await b.getByRole("button", { name: REVERT, exact: true }).click();
  await expect.poll(() => canonical.content()).toContain("新しい甲\n古い乙");
  expect(await selectionOf(page)).toEqual({ anchor: 0, head: 0 });
  expect(await scrollTop()).toBe(top);
  await expect(editor(page).getByText("古い乙", { exact: true })).not.toBeInViewport();
});

test("AGENT-009・AGENT-027（振る舞いの本文）: 取り消し 1 回は Cmd+Z 1 回で戻り、前後に打った文字とはまとめない。取り消しは記録に入らず、まとめての取り消しはない", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page);
  const item = listItem(page, "新しい文");

  // 間をあけずに、打つ → 取り消す → 打つ。
  await placeHumanCaret(page, 0);
  await page.keyboard.insertText("前");
  await item.getByRole("button", { name: REVERT, exact: true }).click();
  await placeHumanCaret(page, "前一".length);
  await page.keyboard.insertText("後");
  await expect.poll(() => canonical.content()).toBe("前一後\n古い文\n二\n");
  // 取り消しは記録（一覧）に入らない。
  await expect(side(page).getByRole("listitem")).toHaveCount(1);

  await humanUndo(page);
  await expect.poll(() => canonical.content()).toBe("前一\n古い文\n二\n");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();

  await humanUndo(page);
  await expect.poll(() => canonical.content()).toBe("前一\n新しい文\n二\n");
  await expect(item.getByText("未確認", { exact: true })).toBeVisible();

  await humanUndo(page);
  await expect.poll(() => canonical.content()).toBe("一\n新しい文\n二\n");

  // 複数の編集をまとめて取り消すボタンはない。
  await expect(page.getByRole("button", { name: /すべて取り消/ })).toHaveCount(0);
});

test("AGENT-028: 1 回の set_cells で 2 行 2 列と 3 行 2 列を書き換えたとき、編集の一覧に set_cells の 1 件だけが出て、「取り消す」で 2 つのセルが元の値に戻る", async ({
  page,
}) => {
  // 表の文書もテキストの文書と同じ画面（テキストの表示）で、エージェントの編集の見え方は同じ（docs/spec/table.md）。
  const before = "名前,数\nりんご,3\nみかん,5\n";
  const canonical = new FakeCanonical(before);
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  const b2 = before.indexOf("3");
  const b3 = before.indexOf("5");
  const record = canonical.agentChanges(
    [
      { index: b2, remove: 1, insert: "4" },
      { index: b3, remove: 1, insert: "6" },
    ],
    {
      editId: "e1",
      sessionId: "s1",
      agentName: "claude-code",
      tool: "set_cells",
      at: "2026-11-28T00:05:00.000Z",
    },
  );
  await emitEvent(page, EDIT_ADDED, record);
  await expect.poll(() => canonical.content()).toBe("名前,数\nりんご,4\nみかん,6\n");
  await expect(editor(page)).toContainText("みかん,6");

  await toggleList(page);
  // 編集の一覧には set_cells の 1 件だけが出る。
  await expect(side(page).getByRole("listitem")).toHaveCount(1);
  const item = side(page).getByRole("listitem").first();
  await expect(item.getByText("未確認", { exact: true })).toBeVisible();
  await expect(item).toContainText("set_cells");

  await item.getByRole("button", { name: REVERT, exact: true }).click();
  await expect.poll(() => canonical.content()).toBe(before);
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
});

// ---- アプリの外の編集（docs/spec/agent-edits.md の「アプリの外の編集」。AGENT-032〜AGENT-034・AGENT-036・AGENT-037 の画面の側） ----
// 未保存でない文書への取り込みは、本体が正本に入れた変更と、本体が送る記録（名前 アプリの外・ツール名 ファイルの変更・
// セッションなし・editId ext-{番号}・external）で模す。差分をまとまりに分けること（AGENT-034 の 1 行の中の 2 語・
// AGENT-035）と、取り消しのあとの題名・タブの ●（AGENT-033）は本体が決めるので
// crates/with-editor-core/tests/acceptance/external.rs で確かめる。

const EXTERNAL = "アプリの外";
const EXTERNAL_TOOL = "ファイルの変更";
const GRAY = "#4b5563";

/** アプリの外での変更を本体が取り込み、アプリの外の編集として記録を画面に送ったことにする。 */
async function externalEdit(
  page: Page,
  canonical: FakeCanonical,
  args: { index: number; remove: number; insert: string; editId: string; at?: string },
): Promise<AgentEditRecord> {
  const record = canonical.agentEdit(args.index, args.remove, args.insert, {
    editId: args.editId,
    sessionId: null,
    agentName: EXTERNAL,
    tool: EXTERNAL_TOOL,
    at: args.at ?? "2026-11-28T00:05:00.000Z",
    external: true,
  });
  await emitEvent(page, EDIT_ADDED, record);
  return record;
}

/** `一\n二\n三\n` の 2 行目を別のプログラムが `変更済み` に書き換え、本体が取り込んだ文書（AGENT-032 の前提）。 */
async function openWithExternalLine2(page: Page): Promise<FakeCanonical> {
  const canonical = new FakeCanonical("一\n二\n三\n");
  await openWindow(page, canonical);
  await externalEdit(page, canonical, {
    index: canonical.content().indexOf("二"),
    remove: 1,
    insert: "変更済み",
    editId: "ext-1",
  });
  await expect.poll(() => canonical.content()).toBe("一\n変更済み\n三\n");
  return canonical;
}

test("AGENT-032: 未保存の変更がない a.md の 2 行目を別のプログラムが 変更済み に書き換えたとき、一覧に アプリの外・ファイルの変更・変更済み・未確認 の 1 件が出て、#4b5563 を不透明度 0.18 にした背景で強調され、下端の欄とカーソルの札には アプリの外 が出ない", async ({
  page,
}) => {
  await openWithExternalLine2(page);
  await toggleList(page);

  const rows = side(page).getByRole("listitem");
  await expect(rows).toHaveCount(1);
  const row = rows.first();
  await expect(row).toContainText(EXTERNAL);
  await expect(row).toContainText(EXTERNAL_TOOL);
  await expect(row.locator(".agent-edits-text")).toHaveText("変更済み");
  await expect(row.getByText("未確認", { exact: true })).toBeVisible();
  // 状態は 変更済み ではない（行の中の 変更済み はテキストの 1 つだけ）。
  await expect(row.getByText("変更済み", { exact: true })).toHaveCount(1);

  await expect(highlight(page, "変更済み")).toHaveCSS("background-color", rgb(GRAY, 0.18));
  expect(await lineTexts(page)).toEqual(["一", "変更済み", "三", ""]);

  await expect(statusBar(page).getByText(NO_AGENT, { exact: true })).toBeVisible();
  await expect(statusBar(page).getByText(EXTERNAL)).toHaveCount(0);
  await expect(cursorLabel(page, EXTERNAL)).toHaveCount(0);
});

test("AGENT-033: AGENT-032 の件の「取り消す」を押したとき、2 行目が 二 に戻り、取り消し済み になり、強調が消える。続けて Cmd+Z で 変更済み・未確認 に戻る", async ({
  page,
}) => {
  const canonical = await openWithExternalLine2(page);
  await toggleList(page);
  const row = side(page).getByRole("listitem").first();
  await expect(row.getByText("未確認", { exact: true })).toBeVisible();

  await highlight(page, "変更済み").hover();
  await tooltip(page).getByRole("button", { name: REVERT, exact: true }).click();

  await expect.poll(() => canonical.content()).toBe("一\n二\n三\n");
  await expect.poll(() => lineTexts(page)).toEqual(["一", "二", "三", ""]);
  await expect(row.getByText("取り消し済み", { exact: true })).toBeVisible();
  await expect(row.getByText("未確認", { exact: true })).toHaveCount(0);
  await expect(highlight(page, "変更済み")).toHaveCount(0);
  await expect(highlight(page, "二")).toHaveCount(0);

  await humanUndo(page);

  await expect.poll(() => canonical.content()).toBe("一\n変更済み\n三\n");
  await expect(row.getByText("未確認", { exact: true })).toBeVisible();
  await expect(row.getByText("取り消し済み", { exact: true })).toHaveCount(0);
  await expect(highlight(page, "変更済み")).toHaveCSS("background-color", rgb(GRAY, 0.18));
});

test("AGENT-034: 10 行の a.md の 2 行目と 8 行目を書き換えたとき、アプリの外 の 2 件が出て、8 行目の件だけを取り消すと 8 行目だけが戻る", async ({
  page,
}) => {
  const lines = Array.from({ length: 10 }, (_, i) => `行${i + 1}`);
  const canonical = new FakeCanonical(`${lines.join("\n")}\n`);
  await openWindow(page, canonical);
  // 1 回の取り込みの件は、文書の中の前から順に記録される。
  await externalEdit(page, canonical, {
    index: canonical.content().indexOf("行2\n"),
    remove: "行2".length,
    insert: "書き換え2",
    editId: "ext-1",
  });
  await externalEdit(page, canonical, {
    index: canonical.content().indexOf("行8\n"),
    remove: "行8".length,
    insert: "書き換え8",
    editId: "ext-2",
  });
  const changed = lines.map((l) => (l === "行2" ? "書き換え2" : l === "行8" ? "書き換え8" : l));
  await expect.poll(() => canonical.content()).toBe(`${changed.join("\n")}\n`);
  await toggleList(page);

  const rows = side(page).getByRole("listitem").filter({ hasText: EXTERNAL });
  await expect(rows).toHaveCount(2);

  await listItem(page, "書き換え8").getByRole("button", { name: REVERT, exact: true }).click();

  const expected = lines.map((l) => (l === "行2" ? "書き換え2" : l));
  await expect.poll(() => canonical.content()).toBe(`${expected.join("\n")}\n`);
  await expect(
    listItem(page, "書き換え8").getByText("取り消し済み", { exact: true }),
  ).toBeVisible();
  const line2 = listItem(page, "書き換え2");
  await expect(line2.getByText("未確認", { exact: true })).toBeVisible();
  await expect(highlight(page, "書き換え2")).toHaveCSS("background-color", rgb(GRAY, 0.18));
});

for (const { timezoneId, at } of [
  { timezoneId: "Asia/Tokyo", at: "2026-11-28T00:05:00.000Z" },
  { timezoneId: "UTC", at: "2026-11-28T09:05:00.000Z" },
]) {
  test.describe(`アプリの外の編集のタイムゾーン ${timezoneId}`, () => {
    test.use({ timezoneId });

    test(`AGENT-036: ローカルの時刻の 9 時 5 分に取り込んだアプリの外の編集の強調の上にポインタを置いたとき、アプリの外 · 09:05 · ファイルの変更 と「確認済みにする」「取り消す」が出る（${timezoneId}）`, async ({
      page,
    }) => {
      const canonical = new FakeCanonical("一\n二\n三\n");
      await openWindow(page, canonical);
      await externalEdit(page, canonical, {
        index: canonical.content().indexOf("二"),
        remove: 1,
        insert: "変更済み",
        editId: "ext-1",
        at,
      });

      await expect(page.getByText(`${EXTERNAL} · 09:05 · ${EXTERNAL_TOOL}`)).toHaveCount(0);
      await highlight(page, "変更済み").hover();
      await expect(
        tooltip(page).getByText(`${EXTERNAL} · 09:05 · ${EXTERNAL_TOOL}`, { exact: true }),
      ).toBeVisible();
      await expect(tooltip(page).getByRole("button", { name: CONFIRM, exact: true })).toBeVisible();
      await expect(tooltip(page).getByRole("button", { name: REVERT, exact: true })).toBeVisible();
    });
  });
}

test("AGENT-037: 文書を開いたあとに外部の変更を取り込み、そのあとセッション A を始めたとき、A には #2563eb が付く", async ({
  page,
}) => {
  const canonical = await openWithExternalLine2(page);
  await expect(highlight(page, "変更済み")).toHaveCSS("background-color", rgb(GRAY, 0.18));

  await emitEvent(page, SESSION_STARTED, session("sa", "agent-a", 10));

  await expect(presenceMark(page, "agent-a")).toHaveCSS("color", rgb(BLUE));
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "エーの文",
    editId: "edit-1",
    sessionId: "sa",
    agentName: "agent-a",
  });
  await expect(highlight(page, "エーの文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
  await expect(highlight(page, "変更済み")).toHaveCSS("background-color", rgb(GRAY, 0.18));
  await expect.poll(() => presenceNames(page)).toEqual(["agent-a"]);
});

test("EDIT-005: アプリの外の編集として記録された外部の変更で 2 行目が変わったあとに Cmd+Z を押しても、2 行目の変更は戻らず、一覧の件は 未確認 のまま", async ({
  page,
}) => {
  const canonical = await openWithExternalLine2(page);
  await toggleList(page);
  const row = side(page).getByRole("listitem").first();
  await expect(row.getByText("未確認", { exact: true })).toBeVisible();

  await humanUndo(page);

  await expect.poll(() => lineTexts(page)).toEqual(["一", "変更済み", "三", ""]);
  expect(canonical.content()).toBe("一\n変更済み\n三\n");
  await expect(row.getByText("未確認", { exact: true })).toBeVisible();
  await expect(highlight(page, "変更済み")).toHaveCSS("background-color", rgb(GRAY, 0.18));
});

// ---- キーボードと読み上げ（docs/spec/agent-edits.md の「キーボードと読み上げ」。AGENT-044〜AGENT-053 の画面の側） ----
// メニューの「編集」の「エージェントの編集」の項目（Cmd+Option+]・Cmd+Option+[・Cmd+Option+Return・Cmd+Option+Delete）は
// 本体のメニューなので、本体が前にある文書のウィンドウに送るイベント `menu-agent-edit-next`・`menu-agent-edit-previous`・
// `menu-agent-edit-confirm`・`menu-agent-edit-revert` で模す。項目を押せるかは、画面が本体に知らせる
// `agent_edit_target`（`target` の `next`・`confirm`・`revert`）で確かめる。OS のメニューの並び・灰色の見た目と、
// VoiceOver が実際に読むことは docs/manual-tests/app.md・docs/manual-tests/agent-edits.md で手で確かめる。
// 読み上げの要素に入った文は、要素の変化を見張って控える（同じ文を続けて入れても数えられる）。2 秒の待ちは
// ページの時計を止めて進め、実時間では待たない。

const NEXT = "menu-agent-edit-next";
const PREVIOUS = "menu-agent-edit-previous";
const MENU_CONFIRM = "menu-agent-edit-confirm";
const MENU_REVERT = "menu-agent-edit-revert";

/** 読み上げの要素（見えない `aria-live="polite"` の `status`）。 */
const live = (page: Page): Locator => page.locator('[role="status"][aria-live="polite"]');

/** 読み上げの要素に入った文を、ページの中で控え始める（空にしたときは数えない）。 */
async function watchLive(page: Page): Promise<void> {
  await expect(live(page)).toHaveCount(1);
  await live(page).evaluate((el) => {
    const w = window as unknown as { __LIVE_LOG__: string[] };
    w.__LIVE_LOG__ = [];
    let last = el.textContent ?? "";
    new MutationObserver(() => {
      const now = el.textContent ?? "";
      if (now !== last && now !== "") w.__LIVE_LOG__.push(now);
      last = now;
    }).observe(el, { childList: true, characterData: true, subtree: true });
  });
}

/** 控え始めてから読み上げの要素に入った文（入った順）。 */
function liveLog(page: Page): Promise<string[]> {
  return page.evaluate(() => (window as unknown as { __LIVE_LOG__: string[] }).__LIVE_LOG__);
}

/** 画面が本体に最後に知らせた、メニューの項目を押せるか。 */
function menuTarget(page: Page): Promise<unknown> {
  return page.evaluate(() => {
    const calls = (
      window as unknown as { __IPC_CALLS__: { cmd: string; args: unknown }[] }
    ).__IPC_CALLS__.filter((c) => c.cmd === "agent_edit_target");
    const last = calls[calls.length - 1];
    return last === undefined ? null : (last.args as { target: unknown }).target;
  });
}

async function menu(page: Page, event: string): Promise<void> {
  await emitEvent(page, event, null);
}

const editorFocused = (page: Page): Promise<boolean> =>
  page.evaluate(() => window.__documentWindow!.editor.view.hasFocus);

test("AGENT-044: 追加の文 の中で Cmd+Option+Return を押すと強調が消えて 確認済み になり 確認済みにしました が入る。もう一度押しても何も変わらず、Cmd+Option+Delete では取り消せる", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await watchLive(page);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await toggleList(page);
  const item = listItem(page, "追加の文");
  await expect(item.getByText("未確認", { exact: true })).toBeVisible();
  await expect(highlight(page, "追加の文")).toHaveCSS("background-color", rgb(BLUE, 0.18));

  await placeHumanCaret(page, canonical.content().indexOf("追加の文") + 2);
  await expect.poll(() => menuTarget(page)).toMatchObject({ confirm: true, revert: true });
  await menu(page, MENU_CONFIRM);

  await expect(item.getByText("確認済み", { exact: true })).toBeVisible();
  await expect(highlight(page, "追加の文")).toHaveCount(0);
  await expect(live(page)).toHaveText("確認済みにしました");
  await expect.poll(() => liveLog(page)).toEqual(["確認済みにしました"]);

  // 「確認済みにする」はもう押せない。押しても何も変わらない（読み上げも増えない）。
  await expect.poll(() => menuTarget(page)).toMatchObject({ confirm: false, revert: true });
  await menu(page, MENU_CONFIRM);
  await expect(item.getByText("確認済み", { exact: true })).toBeVisible();
  expect(canonical.content()).toBe("一\n二\n追加の文");
  expect(await liveLog(page)).toEqual(["確認済みにしました"]);

  // Cmd+Option+Delete では取り消せる。
  await menu(page, MENU_REVERT);
  await expect.poll(() => canonical.content()).toBe("一\n二\n");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
  await expect.poll(() => liveLog(page)).toEqual(["確認済みにしました", "取り消しました"]);
});

test("AGENT-045: 新しい文 の中で Cmd+Option+Delete を押すと 古い文 に戻り 取り消し済み になって強調が消え 取り消しました が入る。Cmd+Z で 新しい文・未確認 に戻る", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page);
  await watchLive(page);
  const item = listItem(page, "新しい文");
  await expect(highlight(page, "新しい文")).toHaveCSS("background-color", rgb(BLUE, 0.18));

  await placeHumanCaret(page, canonical.content().indexOf("新しい文") + 1);
  await expect.poll(() => menuTarget(page)).toMatchObject({ revert: true });
  await menu(page, MENU_REVERT);

  await expect.poll(() => canonical.content()).toBe("一\n古い文\n二\n");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
  await expect(highlight(page, "新しい文")).toHaveCount(0);
  await expect(highlight(page, "古い文")).toHaveCount(0);
  await expect(live(page)).toHaveText("取り消しました");

  await humanUndo(page);
  await expect.poll(() => canonical.content()).toBe("一\n新しい文\n二\n");
  await expect(item.getByText("未確認", { exact: true })).toBeVisible();
  await expect(highlight(page, "新しい文")).toHaveCSS("background-color", rgb(BLUE, 0.18));
});

test("AGENT-046: 3 行目と 10 行目の編集を Cmd+Option+] で前から順に回り、Cmd+Option+[ で後ろに回る。3 行目を確認済みにすると 10 行目だけを選ぶ", async ({
  page,
}) => {
  const lines = Array.from({ length: 12 }, (_, i) => `行${i + 1}`);
  const canonical = new FakeCanonical(`${lines.join("\n")}\n`);
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  // 10 行目を先に、3 行目を後に編集する（記録の順と本文の中の順を違えておく）。
  await agentEdit(page, canonical, {
    index: canonical.content().indexOf("行10"),
    insert: "乙の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await agentEdit(page, canonical, {
    index: canonical.content().indexOf("行3"),
    insert: "甲の文",
    editId: "e2",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await expect.poll(() => canonical.content()).toContain("甲の文行3");
  await expect.poll(() => canonical.content()).toContain("乙の文行10");
  const content = canonical.content();
  const third = { anchor: content.indexOf("甲の文"), head: content.indexOf("甲の文") + 3 };
  const tenth = { anchor: content.indexOf("乙の文"), head: content.indexOf("乙の文") + 3 };

  await placeHumanCaret(page, 0);
  await expect.poll(() => menuTarget(page)).toMatchObject({ next: true });
  await menu(page, NEXT);
  await expect.poll(() => selectionOf(page)).toEqual(third);
  expect(await editorFocused(page)).toBe(true);
  await menu(page, NEXT);
  await expect.poll(() => selectionOf(page)).toEqual(tenth);
  await menu(page, NEXT);
  await expect.poll(() => selectionOf(page)).toEqual(third);

  await placeHumanCaret(page, 0);
  await menu(page, PREVIOUS);
  await expect.poll(() => selectionOf(page)).toEqual(tenth);
  expect(await editorFocused(page)).toBe(true);

  // 3 行目の編集を確認済みにする（強調が消え、次・前の対象から外れる）。
  await placeHumanCaret(page, third.anchor + 1);
  await menu(page, MENU_CONFIRM);
  await expect(highlight(page, "甲の文")).toHaveCount(0);

  await placeHumanCaret(page, 0);
  await menu(page, NEXT);
  await expect.poll(() => selectionOf(page)).toEqual(tenth);
  await menu(page, NEXT);
  await expect.poll(() => selectionOf(page)).toEqual(tenth);
});

test("AGENT-047: 変更済み の 新しい文 の中では「確認済みにする」「取り消す」を押せず、Cmd+Option+Delete で本文は変わらず 取り消せません が入る。編集のない行ではどちらも押せない", async ({
  page,
}) => {
  const canonical = await openWithReplacedText(page, "一\n古い文\n二\n三\n");
  await watchLive(page);
  const item = listItem(page, "新しい文");

  await placeHumanCaret(page, canonical.content().indexOf("新しい文") + "新しい".length);
  await page.keyboard.insertText("とても");
  await expect.poll(() => canonical.content()).toBe("一\n新しいとても文\n二\n三\n");
  await expect(item.getByText("変更済み", { exact: true })).toBeVisible();

  await placeHumanCaret(page, canonical.content().indexOf("とても"));
  await expect.poll(() => menuTarget(page)).toMatchObject({ confirm: false, revert: false });

  await menu(page, MENU_REVERT);
  await expect(live(page)).toHaveText(CANNOT_REVERT);
  expect(canonical.content()).toBe("一\n新しいとても文\n二\n三\n");
  await expect(item.getByText("変更済み", { exact: true })).toBeVisible();

  // どの編集の範囲にもない行（4 行目の 三）。
  await placeHumanCaret(page, canonical.content().indexOf("三") + 1);
  await expect.poll(() => menuTarget(page)).toMatchObject({ confirm: false, revert: false });
});

test("AGENT-048: claude-code の 一二三四 の中の 二三 を codex が 五六 にしたあと、五六 の中で Cmd+Option+Delete を押すと codex の編集だけが取り消されて 一二三四 に戻り、claude-code の編集は 未確認 に戻る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("前\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await emitEvent(page, SESSION_STARTED, session("s2", "codex", 2));
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "一二三四",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await agentEdit(page, canonical, {
    index: canonical.content().indexOf("二三"),
    remove: 2,
    insert: "五六",
    editId: "e2",
    sessionId: "s2",
    agentName: "codex",
    tool: "replace_text",
  });
  await expect.poll(() => canonical.content()).toBe("前\n一五六四");
  await toggleList(page);
  const claude = side(page).getByRole("listitem").filter({ hasText: "claude-code" });
  const codex = side(page).getByRole("listitem").filter({ hasText: "codex" });
  await expect(claude.getByText("変更済み", { exact: true })).toBeVisible();
  await expect(codex.getByText("未確認", { exact: true })).toBeVisible();

  await placeHumanCaret(page, canonical.content().indexOf("五六") + 1);
  await expect.poll(() => menuTarget(page)).toMatchObject({ revert: true });
  await menu(page, MENU_REVERT);

  await expect.poll(() => canonical.content()).toBe("前\n一二三四");
  await expect(codex.getByText("取り消し済み", { exact: true })).toBeVisible();
  await expect(claude.getByText("未確認", { exact: true })).toBeVisible();
  await expect(claude.getByRole("button", { name: REVERT, exact: true })).toBeEnabled();
});

test("AGENT-049: 5 行目の始まりに 1 件入れると 1.9 秒後は空で 2 秒後に claude-code が 5 行目を編集しました が入る。1 秒の間の 3 件は 2 秒後に 3 件入りました を 1 回だけ、そのあとの 1 件は 1 行目の文を入れる", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n三\n四\n五\n六\n");
  await page.clock.install();
  await openWindow(page, canonical);
  await page.clock.pauseAt(Date.now() + 60_000);
  await watchLive(page);
  await expect(live(page)).toHaveText("");
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));

  const edit = async (editId: string, index: number) => {
    await agentEdit(page, canonical, {
      index,
      insert: "追加",
      editId,
      sessionId: "s1",
      agentName: "claude-code",
    });
    await expect(highlight(page, "追加").first()).toBeVisible();
  };

  await edit("e1", canonical.content().indexOf("五"));
  await page.clock.runFor(1_900);
  await expect(live(page)).toHaveText("");
  expect(await liveLog(page)).toEqual([]);
  await page.clock.runFor(100);
  await expect(live(page)).toHaveText("claude-code が 5 行目を編集しました");
  expect(await liveLog(page)).toEqual(["claude-code が 5 行目を編集しました"]);

  // 1 秒の間に 3 回。
  await edit("e2", canonical.content().length);
  await page.clock.runFor(500);
  await edit("e3", canonical.content().length);
  await page.clock.runFor(500);
  await edit("e4", canonical.content().length);
  await page.clock.runFor(999);
  expect(await liveLog(page)).toEqual(["claude-code が 5 行目を編集しました"]);
  await page.clock.runFor(1);
  await expect
    .poll(() => liveLog(page))
    .toEqual(["claude-code が 5 行目を編集しました", "エージェントの編集が 3 件入りました"]);
  // 1 回だけ（あとから 1 件ずつ読まない）。
  await page.clock.runFor(5_000);
  expect(await liveLog(page)).toEqual([
    "claude-code が 5 行目を編集しました",
    "エージェントの編集が 3 件入りました",
  ]);

  await edit("e5", 0);
  await page.clock.runFor(1_999);
  expect((await liveLog(page)).length).toBe(2);
  await page.clock.runFor(1);
  await expect
    .poll(() => liveLog(page))
    .toEqual([
      "claude-code が 5 行目を編集しました",
      "エージェントの編集が 3 件入りました",
      "claude-code が 1 行目を編集しました",
    ]);
});

test("AGENT-051: 9 時 5 分の claude-code の insert_text の行と浮かぶ枠の読み上げの名前が claude-code、09:05、insert_text、未確認 になり、確認済みにすると行が 確認済み になる", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  // 2026-11-28T00:05Z は Asia/Tokyo の 09:05。
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
    at: "2026-11-28T00:05:00.000Z",
  });
  await toggleList(page);
  const unconfirmed = "claude-code、09:05、insert_text、未確認";
  await expect(side(page).getByRole("listitem", { name: unconfirmed, exact: true })).toHaveCount(1);
  // 行の中の文字として、テキストの 1 行目が読める。
  await expect(side(page).getByRole("listitem", { name: unconfirmed, exact: true })).toContainText(
    "追加の文",
  );

  await highlight(page, "追加の文").hover();
  const group = page.getByRole("group", { name: unconfirmed, exact: true });
  await expect(group).toBeVisible();
  await expect(group.getByRole("button", { name: CONFIRM, exact: true })).toBeVisible();
  await group.getByRole("button", { name: CONFIRM, exact: true }).focus();
  await expect(group.getByRole("button", { name: CONFIRM, exact: true })).toBeFocused();
  await group.getByRole("button", { name: CONFIRM, exact: true }).click();

  await expect(
    side(page).getByRole("listitem", {
      name: "claude-code、09:05、insert_text、確認済み",
      exact: true,
    }),
  ).toHaveCount(1);
});

test("AGENT-052: 編集が 2 件のとき Cmd+Shift+E で一覧が出て最初の行にフォーカスが移り、↓・Return・Esc で行を移って範囲を選びエディタに戻る。もう一度で隠れてエディタにフォーカスがある", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await agentEdit(page, canonical, {
    index: 0,
    insert: "古い方",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
    at: "2026-11-28T00:01:00.000Z",
  });
  await agentEdit(page, canonical, {
    index: canonical.content().indexOf("二"),
    insert: "新しい方",
    editId: "e2",
    sessionId: "s1",
    agentName: "claude-code",
    at: "2026-11-28T00:02:00.000Z",
  });
  await expect.poll(() => canonical.content()).toBe("古い方一\n新しい方二\n");
  await placeHumanCaret(page, canonical.content().length);
  expect(await editorFocused(page)).toBe(true);

  await toggleList(page);
  const list = side(page).getByRole("list", { name: "エージェントの編集", exact: true });
  await expect(list).toBeVisible();
  const items = list.getByRole("listitem");
  await expect(items).toHaveCount(2);
  await expect(items.nth(0)).toContainText("新しい方");
  await expect(items.nth(0)).toBeFocused();

  await page.keyboard.press("ArrowDown");
  await expect(items.nth(1)).toBeFocused();
  await expect(items.nth(1)).toContainText("古い方");
  await page.keyboard.press("Enter");
  await expect.poll(() => selectionOf(page)).toEqual({ anchor: 0, head: "古い方".length });
  await expect(items.nth(1)).toBeFocused();

  await page.keyboard.press("Escape");
  await expect.poll(() => editorFocused(page)).toBe(true);
  await expect(side(page)).toBeVisible();

  await toggleList(page);
  await expect(side(page)).toBeHidden();
  await expect.poll(() => editorFocused(page)).toBe(true);
});

test("AGENT-052: 編集が 1 件もない文書で Cmd+Shift+E を押したときは、フォーカスはエディタのまま", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await placeHumanCaret(page, 1);
  expect(await editorFocused(page)).toBe(true);

  await toggleList(page);
  await expect(side(page).getByText(EMPTY_LIST, { exact: true })).toBeVisible();
  await expect.poll(() => editorFocused(page)).toBe(true);
});

test("AGENT-053: 未確認の行で Tab で「確認済みにする」に移り Return で 確認済み になって 確認済みにしました が入りフォーカスは行の中に残る。Tab で「取り消す」に移り Space で取り消して 取り消しました が入る", async ({
  page,
}) => {
  const canonical = new FakeCanonical("一\n二\n");
  await openWindow(page, canonical);
  await watchLive(page);
  await emitEvent(page, SESSION_STARTED, session("s1", "claude-code", 1));
  await agentEdit(page, canonical, {
    index: canonical.content().length,
    insert: "追加の文",
    editId: "e1",
    sessionId: "s1",
    agentName: "claude-code",
  });
  await placeHumanCaret(page, 0);
  await toggleList(page);
  const item = listItem(page, "追加の文");
  await expect(item).toBeFocused();
  await expect(item.getByText("未確認", { exact: true })).toBeVisible();

  await page.keyboard.press("Tab");
  await expect(item.getByRole("button", { name: CONFIRM, exact: true })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(item.getByText("確認済み", { exact: true })).toBeVisible();
  await expect(live(page)).toHaveText("確認済みにしました");
  expect(
    await item.evaluate(
      (el) => el === document.activeElement || el.contains(document.activeElement),
    ),
  ).toBe(true);

  await page.keyboard.press("Tab");
  await expect(item.getByRole("button", { name: REVERT, exact: true })).toBeFocused();
  await page.keyboard.press("Space");
  await expect.poll(() => canonical.content()).toBe("一\n二\n");
  await expect(item.getByText("取り消し済み", { exact: true })).toBeVisible();
  await expect.poll(() => liveLog(page)).toEqual(["確認済みにしました", "取り消しました"]);
});
