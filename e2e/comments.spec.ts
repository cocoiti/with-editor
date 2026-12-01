import { expect, type Locator, type Page, test } from "@playwright/test";
import { FakeCanonical } from "./support/fake-canonical";
import { FakeComments, type ThreadView } from "./support/fake-comments";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { visibleLines, waitForEditorSettled } from "./support/editor-scroll";
import { emitEvent } from "./support/mock-ipc";
import { resetAgentColors } from "./support/fake-agent-colors";

// 本体の色の割り当ては起動ごと。テストごとに起動し直したことにする。
test.beforeEach(() => resetAgentColors());

// コメントの画面（docs/spec/comments.md の「画面」）と、右の欄の切り替え・メニューの「表示」の「コメント」
// （docs/spec/app.md の「ウィンドウ」、docs/spec/agent-edits.md の AGENT-038）の、文書のウィンドウの側の受け入れテスト。
// 画面を Vite で起動する。入口は e2e/fixtures/document-window.html（ラベル window-1、文書 doc-1 の a.md）で、
// タブが 2 つ要る APP-067 だけ本番と同じ `/` を使う。本体は次のように模す。
//
// - 正本と同期: e2e/support/fake-canonical.ts（タブは e2e/support/fake-tabs.ts）
// - スレッド: e2e/support/fake-comments.ts。画面のコマンド（comments_connect・comment_add・comment_reply・
//   comment_resolve・comment_reopen）を SPEC の規則で受け、スレッドが変わったらイベント comment-changed を送る。
//   MCP の `list_comments` の代わりに FakeComments の list を、`read_document` の代わりに正本の内容を見る
// - メニュー（本体のメニュー）: 「コメントを追加」（Cmd+Shift+K）とエディタのコンテキストメニューの「コメントを追加」は
//   本体がウィンドウに送る menu-add-comment、「表示」の「コメント」は menu-comments、「エージェントの編集」は
//   menu-agent-edits で模す。押せるかどうかは、画面が本体に知らせる comment_target（enabled）と
//   editor_context_menu（canComment）の引数で確かめる
// - 「エージェントが add_comment を呼んだ」: FakeComments の agentAdd（スレッドを作って comment-changed を送る）
// - 「エージェントが replace_text で消した」: 正本を書き換える（FakeCanonical の agentEdit）
// - 「0.5 秒以内」: ページの時計を差し替えて止め、知らせてから 0.5 秒だけ進めて確かめる（実時間では待たない）
//
// メニューの項目の並び・ネイティブのコンテキストメニューの並び・IME の変換中の Enter と Cmd+Enter は
// docs/manual-tests/comments.md と docs/manual-tests/app.md（APP-069）で手で確かめる。

// 時刻の文字列が決まるよう、ページのタイムゾーンを決める（FakeComments の時刻は 10:15 になる）。
test.use({ timezoneId: "Asia/Tokyo" });

const CONTENT = "一\n古い文\n三\n";
const HUMAN_TIME = "10:15";
const EMPTY = "コメントはまだありません。文字を選んで「コメントを追加」（⌘⇧K）で付けられます。";
const RANGE_GONE = "範囲がなくなりました";
const CANNOT_ADD = "範囲がなくなったため付けられません";
const TOO_MANY = "INVALID_ARGUMENT: この文書のスレッドは 500 個までです。";
// macOS の system yellow・system red（ライトの外観）。
const YELLOW = [255, 204, 0];
const RED = "rgb(255, 59, 48)";

// ---------------------------------------------------------------------------------------------
// 開く

interface Opened {
  canonical: FakeCanonical;
  comments: FakeComments;
}

/** 文書のウィンドウ（a.md、文書 doc-1）を開く。`seed` で開く前にスレッドを置ける。 */
async function openWindow(
  page: Page,
  content: string,
  seed: (comments: FakeComments) => void = () => {},
): Promise<Opened> {
  const canonical = new FakeCanonical(content);
  const comments = new FakeComments(
    () => ({ text: canonical.doc.getText("content"), path: "/Users/u/a.md" }),
    () => canonical.sent(),
  );
  seed(comments);
  const handlers = await comments.attach(page);
  await canonical.attach(page, "window-1", handlers);
  await page.goto("/e2e/fixtures/document-window.html");
  await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
  await expect(editor(page)).toContainText(content.split("\n")[0]);
  await expect.poll(() => ipcCalls(page, "comments_connect").then((c) => c.length)).toBe(1);
  return { canonical, comments };
}

/** 呼ばれた本体のコマンド `cmd` の引数（呼んだ順）。 */
function ipcCalls(page: Page, cmd: string): Promise<unknown[]> {
  return page.evaluate(
    (c) =>
      (window as unknown as { __IPC_CALLS__: { cmd: string; args: unknown }[] }).__IPC_CALLS__
        .filter((x) => x.cmd === c)
        .map((x) => x.args),
    cmd,
  );
}

async function lastCall(page: Page, cmd: string): Promise<unknown> {
  const calls = await ipcCalls(page, cmd);
  return calls[calls.length - 1];
}

// ---------------------------------------------------------------------------------------------
// 画面の部品

const editor = (page: Page): Locator => page.locator(".cm-content");
/** 右の欄の切り替えの `name` の tab（タブの列のタブの名前はファイル名なのでぶつからない）。 */
const switcher = (page: Page, name: "エージェントの編集" | "コメント"): Locator =>
  page.getByRole("tab", { name, exact: true });
const panel = (page: Page): Locator =>
  page.getByRole("tabpanel", { name: "コメント", exact: true });
const agentList = (page: Page): Locator =>
  page.getByRole("region", { name: "エージェントの編集", exact: true });
const newThreadBox = (page: Page): Locator =>
  page.getByRole("textbox", { name: "コメントを追加", exact: true });
const replyBox = (page: Page): Locator => page.getByRole("textbox", { name: "返信", exact: true });
const commentButton = (page: Page): Locator =>
  panel(page).getByRole("button", { name: "コメント", exact: true });
/** スレッドの札（札の中のコメントの並びの listitem は除く。札の読み上げの名前には `コメント {n} 件` が入る）。 */
const cards = (page: Page): Locator =>
  panel(page).getByRole("listitem", { name: /コメント \d+ 件/ });
/** `quote`（quotedText の 1 行目）の札。 */
const card = (page: Page, quote: string): Locator => cards(page).filter({ hasText: quote });

/** 右の欄そのもの（出ているか）。 */
function sideVisible(page: Page): Promise<boolean> {
  return page.evaluate(() => window.__documentWindow!.layout.side.checkVisibility());
}

/** 入力欄の今の文字（textarea でも contenteditable でも）。 */
function boxValue(box: Locator): Promise<string> {
  return box.evaluate((el) =>
    el instanceof HTMLTextAreaElement || el instanceof HTMLInputElement
      ? el.value
      : ((el as HTMLElement).innerText ?? ""),
  );
}

/** 人間がエディタで `from`〜`to`（UTF-16）を選ぶ。 */
async function selectRange(page: Page, from: number, to: number): Promise<void> {
  await page.evaluate(
    ([a, h]) => {
      const view = window.__documentWindow!.editor.view;
      view.dispatch({ selection: { anchor: a, head: h } });
      view.focus();
    },
    [from, to] as const,
  );
}

function selection(page: Page): Promise<{ anchor: number; head: number }> {
  return page.evaluate(() => {
    const s = window.__documentWindow!.editor.view.state.selection.main;
    return { anchor: s.anchor, head: s.head };
  });
}

async function selectText(page: Page, canonical: FakeCanonical, text: string): Promise<void> {
  const index = canonical.content().indexOf(text);
  expect(index).toBeGreaterThanOrEqual(0);
  await selectRange(page, index, index + text.length);
}

/** メニューの「コメントを追加」（Cmd+Shift+K）を選んだ（本体が前の文書のウィンドウに送る）。 */
const addCommentMenu = (page: Page) => emitEvent(page, "menu-add-comment", null);
/** メニューの「表示」の「コメント」（Cmd+Option+Shift+A）。 */
const commentsMenu = (page: Page) => emitEvent(page, "menu-comments", null);
/** メニューの「表示」の「エージェントの編集」（Cmd+Shift+E）。 */
const agentEditsMenu = (page: Page) => emitEvent(page, "menu-agent-edits", null);

/** 人の操作で `text` の範囲に `comment` のスレッドを作る（COMMENT-018 の手順）。 */
async function addViaUi(
  page: Page,
  canonical: FakeCanonical,
  text: string,
  comment: string,
): Promise<void> {
  await selectText(page, canonical, text);
  await addCommentMenu(page);
  await expect(newThreadBox(page)).toBeFocused();
  await page.keyboard.type(comment);
  await page.keyboard.press("Meta+Enter");
  await expect(newThreadBox(page)).toHaveCount(0);
}

// ---------------------------------------------------------------------------------------------
// 本文の強調

interface Mark {
  /** system yellow の背景の不透明度（強調されていなければ null）。 */
  alpha: number | null;
  /** 2px の下線があるか。 */
  underline: boolean;
}

/**
 * エディタの中で、ちょうど `text` の文字を囲む要素（と行までの祖先）の、system yellow の背景と 2px の下線。
 * 背景の色は rgba() でも color(srgb …) でも読む。
 */
function mark(page: Page, text: string): Promise<Mark> {
  return page.evaluate(
    ([t, yellow]) => {
      const parse = (c: string): number[] | null => {
        let m = c.match(/^rgba?\(([\d.]+),\s*([\d.]+),\s*([\d.]+)(?:,\s*([\d.]+))?\)$/);
        if (m)
          return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])];
        m = c.match(/^color\(srgb ([\d.]+) ([\d.]+) ([\d.]+)(?: \/ ([\d.]+))?\)$/);
        if (m) {
          return [
            Number(m[1]) * 255,
            Number(m[2]) * 255,
            Number(m[3]) * 255,
            m[4] === undefined ? 1 : Number(m[4]),
          ];
        }
        return null;
      };
      const isYellow = (c: number[] | null) =>
        c !== null && c[3] > 0 && c.slice(0, 3).every((v, i) => Math.abs(v - yellow[i]) <= 1);
      const underline = (el: Element) => {
        const cs = getComputedStyle(el);
        return (
          (cs.borderBottomWidth === "2px" && cs.borderBottomStyle !== "none") ||
          (cs.textDecorationLine.includes("underline") && cs.textDecorationThickness === "2px") ||
          /2px/.test(cs.boxShadow)
        );
      };
      const root = document.querySelector(".cm-content");
      let best: { alpha: number | null; underline: boolean } = { alpha: null, underline: false };
      for (const el of Array.from(root?.querySelectorAll("span, mark") ?? [])) {
        if (el.textContent !== t) continue;
        let alpha: number | null = null;
        let under = false;
        for (
          let e: Element | null = el;
          e && !e.classList.contains("cm-line");
          e = e.parentElement
        ) {
          const c = parse(getComputedStyle(e).backgroundColor);
          if (alpha === null && isYellow(c)) alpha = Math.round(c![3] * 100) / 100;
          if (underline(e)) under = true;
        }
        if (alpha !== null || under) best = { alpha, underline: under };
      }
      return best;
    },
    [text, YELLOW] as const,
  );
}

const UNMARKED: Mark = { alpha: null, underline: false };

// ---------------------------------------------------------------------------------------------

test("COMMENT-018: 古い文 を選んで Cmd+Shift+K、言い換えたい と打って Cmd+Enter で、右の欄の「コメント」に あなた・HH:MM・言い換えたい の札が出て本文が強調され、本文と未保存は変わらない", async ({
  page,
}) => {
  const { canonical, comments } = await openWindow(page, CONTENT);
  expect(await sideVisible(page)).toBe(false);
  const flushedBefore = canonical.flushed.length;

  await selectText(page, canonical, "古い文");
  await addCommentMenu(page);
  await expect(newThreadBox(page)).toBeFocused();
  await page.keyboard.type("言い換えたい");
  await page.keyboard.press("Meta+Enter");

  await expect.poll(() => sideVisible(page)).toBe(true);
  await expect(switcher(page, "コメント")).toHaveAttribute("aria-selected", "true");
  const c = card(page, "古い文");
  await expect(c).toHaveCount(1);
  await expect(c.getByText("あなた", { exact: true })).toBeVisible();
  await expect(c.getByText(HUMAN_TIME, { exact: true })).toBeVisible();
  await expect(c.getByText("言い換えたい", { exact: true })).toBeVisible();
  await expect
    .poll(async () => {
      const m = await mark(page, "古い文");
      return m.alpha !== null && m.alpha >= 0.25 && m.alpha <= 0.45 && m.underline;
    })
    .toBe(true);

  // list_comments に当たるもの。
  const threads = comments.list();
  expect(threads).toHaveLength(1);
  expect(threads[0].quotedText).toBe("古い文");
  expect(threads[0].comments).toHaveLength(1);
  expect(threads[0].comments[0].author).toEqual({ kind: "human" });
  expect(threads[0].comments[0].text).toBe("言い換えたい");
  // 本文は変わらない（人間の変更として正本に何も届かない）。
  expect(canonical.content()).toBe(CONTENT);
  expect(canonical.flushed.slice(flushedBefore).every((c) => c === CONTENT)).toBe(true);
});

test("COMMENT-019: 選択が空のときは「コメントを追加」（メニュー・右クリックのメニュー）は押せず Cmd+Shift+K でも入力欄は出ない。文字を選ぶとどちらも押せ、右クリックで選択は変わらない", async ({
  page,
}) => {
  const { canonical } = await openWindow(page, CONTENT);
  await selectRange(page, 1, 1);
  await expect.poll(() => lastCall(page, "comment_target")).toEqual({ enabled: false });

  // Cmd+Shift+K（メニューが押せないので本体は送らないが、送られても入力欄は出さない）。
  await page.keyboard.press("Meta+Shift+K");
  await addCommentMenu(page);
  await expect(newThreadBox(page)).toHaveCount(0);
  expect(await sideVisible(page)).toBe(false);

  // 右クリックのメニュー（項目の並びは本体のネイティブのメニュー。押せるかを画面が渡す）。
  const box = (await editor(page).locator(".cm-line").first().boundingBox())!;
  await page.mouse.click(box.x + 2, box.y + box.height / 2, { button: "right" });
  await expect.poll(() => lastCall(page, "editor_context_menu")).toEqual({ canComment: false });

  // 文字を選ぶと押せる。
  const index = canonical.content().indexOf("古い文");
  await selectRange(page, index, index + 3);
  await expect.poll(() => lastCall(page, "comment_target")).toEqual({ enabled: true });
  const rect = await page.evaluate((i) => {
    const view = window.__documentWindow!.editor.view;
    const c = view.coordsAtPos(i + 1)!;
    return { x: c.left + 1, y: (c.top + c.bottom) / 2 };
  }, index);
  await page.mouse.click(rect.x, rect.y, { button: "right" });
  await expect.poll(() => lastCall(page, "editor_context_menu")).toEqual({ canComment: true });
  // 右クリックしても選択は変えない。
  expect(await selection(page)).toEqual({ anchor: index, head: index + 3 });

  // 右クリックのメニューの「コメントを追加」を選ぶ（本体は menu-add-comment を送る）。
  await addCommentMenu(page);
  await expect(newThreadBox(page)).toBeFocused();
  await expect(switcher(page, "コメント")).toHaveAttribute("aria-selected", "true");
});

test("COMMENT-020: 右の欄の「コメント」を出しているときに add_comment が来ると 0.5 秒以内に札と強調が出る。札を押して 了解 と Enter で返信が届き欄が空になり、Shift+Enter は改行", async ({
  page,
}) => {
  await page.clock.install();
  const { comments } = await openWindow(page, CONTENT);
  await commentsMenu(page);
  await expect(panel(page)).toBeVisible();
  await page.clock.pauseAt(Date.now() + 60_000);

  const thread = await comments.agentAdd("doc-1", "古い文", "直しますか");
  await page.clock.runFor(500);
  const c = card(page, "古い文");
  await expect(c.getByText("claude-code", { exact: true })).toBeVisible();
  await expect(c.getByText("直しますか", { exact: true })).toBeVisible();
  await expect.poll(() => mark(page, "古い文")).toEqual({ alpha: 0.25, underline: true });
  await page.clock.resume();

  await c.getByText("直しますか", { exact: true }).click();
  await expect(replyBox(page)).toBeVisible();
  await replyBox(page).click();
  await page.keyboard.type("了解");
  await page.keyboard.press("Enter");
  await expect.poll(() => comments.list()[0]?.comments.length).toBe(2);
  const [t] = comments.list();
  expect(t.threadId).toBe(thread.threadId);
  expect(t.comments[1].author).toEqual({ kind: "human" });
  expect(t.comments[1].text).toBe("了解");
  await expect.poll(() => boxValue(replyBox(page))).toBe("");

  // Shift+Enter は送らずに改行を入れる。
  await page.keyboard.type("あ");
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.type("い");
  await expect.poll(() => boxValue(replyBox(page))).toBe("あ\nい");
  expect(comments.list()[0].comments).toHaveLength(2);
});

test("COMMENT-021: 「解決」で札が 解決済み（1） の中に移り強調が消え resolved になる。見出しを開いて「再び開く」で戻り、見出しが消え、強調が出て open になる", async ({
  page,
}) => {
  const { canonical, comments } = await openWindow(page, CONTENT);
  await addViaUi(page, canonical, "古い文", "言い換えたい");
  const c = card(page, "古い文");
  await expect(c).toBeVisible();

  await c.getByRole("button", { name: "解決", exact: true }).click();
  const heading = panel(page).getByText("解決済み（1）", { exact: true });
  await expect(heading).toBeVisible();
  // 見出しは閉じているので、中の札は見えない。
  await expect(c).toBeHidden();
  await expect.poll(() => mark(page, "古い文")).toEqual(UNMARKED);
  expect(comments.list()).toEqual([]);
  const resolved = comments.list(undefined, true);
  expect(resolved).toHaveLength(1);
  expect(resolved[0].state).toBe("resolved");

  await heading.click();
  await expect(c).toBeVisible();
  // 札は見出しより後ろ（見出しの中）に並ぶ。
  expect(
    await heading.evaluate(
      (h, cardEl) =>
        !!(h.compareDocumentPosition(cardEl as Node) & Node.DOCUMENT_POSITION_FOLLOWING),
      await c.elementHandle(),
    ),
  ).toBe(true);
  await c.getByRole("button", { name: "再び開く", exact: true }).click();

  await expect(panel(page).getByText(/解決済み（/)).toBeHidden();
  await expect(c).toBeVisible();
  await expect(c.getByRole("button", { name: "解決", exact: true })).toBeVisible();
  await expect.poll(async () => (await mark(page, "古い文")).alpha !== null).toBe(true);
  expect(comments.list().map((t) => t.state)).toEqual(["open"]);
});

test("COMMENT-022: 古い文 をすべて消すと札に 範囲がなくなりました が出て強調が消え、範囲のある open のスレッドの後ろに並び、押してもエディタはスクロールしない", async ({
  page,
}) => {
  const lines = Array.from({ length: 97 }, (_, i) => `行${i + 4}。`);
  const content = `${CONTENT}${lines.join("\n")}\n`;
  const { canonical, comments } = await openWindow(page, content);
  await addViaUi(page, canonical, "古い文", "言い換えたい");
  await comments.agentAdd("doc-1", "三", "ここも");
  await expect(card(page, "三")).toBeVisible();
  // 範囲の始まりの順: 古い文（2 行目）・三（3 行目）。
  await expect(cards(page).first()).toContainText("古い文");

  // 人間が 古い文 をすべて消す。
  await selectText(page, canonical, "古い文");
  await page.keyboard.press("Backspace");
  await expect.poll(() => canonical.content().includes("古い文")).toBe(false);

  const gone = card(page, "古い文");
  await expect(gone.getByText(RANGE_GONE, { exact: true })).toBeVisible();
  await expect(cards(page).nth(0)).toContainText("ここも");
  await expect(cards(page).nth(1)).toContainText("古い文");
  await expect.poll(() => comments.list("doc-1")[1]?.rangeDeleted).toBe(true);
  // 残りの強調は 三 だけ。
  await expect.poll(async () => (await mark(page, "三")).alpha).toBe(0.25);

  // エディタを下までスクロールしてから札を押しても、スクロールしない。
  await waitForEditorSettled(page);
  await page.evaluate(() => {
    const s = document.querySelector(".cm-scroller")!;
    s.scrollTop = s.scrollHeight;
  });
  await waitForEditorSettled(page);
  const before = await page.evaluate(() => document.querySelector(".cm-scroller")!.scrollTop);
  expect(before).toBeGreaterThan(0);
  await gone.getByText(RANGE_GONE, { exact: true }).click();
  await waitForEditorSettled(page);
  expect(await page.evaluate(() => document.querySelector(".cm-scroller")!.scrollTop)).toBe(before);
});

/** 100 行の本文（n 行目は `行n。`）。 */
const HUNDRED = `${Array.from({ length: 100 }, (_, i) => `行${i + 1}。`).join("\n")}\n`;
/** 札を縦に長くする、50 行のコメント。 */
const TALL = Array.from({ length: 50 }, (_, i) => `長いコメントの${i + 1}行目`).join("\n");

test("COMMENT-023: 90 行目の札が見えない位置で本文の 90 行目の強調を押すと、その札が選ばれて（強調が濃くなり返信の欄が出る）見え、カーソルが押した位置に置かれる。右の欄が隠れていれば「コメント」で出る", async ({
  page,
}) => {
  const { comments } = await openWindow(page, HUNDRED, (c) => {
    c.seed("doc-1", "行2。", [{ author: { kind: "agent", name: "claude-code" }, text: TALL }]);
    c.seed("doc-1", "行90。", [{ author: { kind: "agent", name: "claude-code" }, text: "九十" }]);
  });
  expect(comments.list()).toHaveLength(2);
  await commentsMenu(page);
  const c90 = card(page, "行90。");
  await expect(c90).toHaveCount(1);
  await expect(c90).not.toBeInViewport();

  // エディタを 90 行目までスクロールし、強調を押す。
  await page.evaluate(() => {
    const view = window.__documentWindow!.editor.view;
    const pos = view.state.doc.line(90).from;
    const EditorView = view.constructor as unknown as {
      scrollIntoView: (pos: number, o: { y: string }) => unknown;
    };
    view.dispatch({ effects: EditorView.scrollIntoView(pos, { y: "center" }) as never });
  });
  await waitForEditorSettled(page);
  await expect.poll(() => mark(page, "行90。")).toEqual({ alpha: 0.25, underline: true });
  const point = await page.evaluate(() => {
    const view = window.__documentWindow!.editor.view;
    const from = view.state.doc.line(90).from;
    const a = view.coordsAtPos(from + 1)!;
    const b = view.coordsAtPos(from + 2)!;
    return { x: (a.left + b.left) / 2, y: (a.top + a.bottom) / 2 };
  });
  await page.mouse.click(point.x, point.y);

  await expect(c90).toBeInViewport();
  await expect(replyBox(page)).toBeVisible();
  await expect.poll(async () => (await mark(page, "行90。")).alpha).toBe(0.45);
  const expected = await page.evaluate(
    (p) => window.__documentWindow!.editor.view.posAtCoords(p),
    point,
  );
  expect(await selection(page)).toEqual({ anchor: expected, head: expected });

  // 右の欄が隠れているときに強調を押すと、「コメント」で出る。
  await commentsMenu(page);
  await expect.poll(() => sideVisible(page)).toBe(false);
  await page.mouse.click(point.x, point.y);
  await expect.poll(() => sideVisible(page)).toBe(true);
  await expect(switcher(page, "コメント")).toHaveAttribute("aria-selected", "true");
  await expect(panel(page)).toBeVisible();
});

test("COMMENT-024: 1 行目にカーソルがあるときに 90 行目のスレッドの札を押すと、エディタが 90 行目の範囲が見える位置までスクロールし、カーソルと選択は変わらない", async ({
  page,
}) => {
  await openWindow(page, HUNDRED, (c) => {
    c.seed("doc-1", "行90。", [{ author: { kind: "agent", name: "claude-code" }, text: "九十" }]);
  });
  await selectRange(page, 0, 0);
  await commentsMenu(page);
  await waitForEditorSettled(page);
  expect(await visibleLines(page)).not.toContain("行90。");

  await card(page, "行90。").getByText("九十", { exact: true }).click();

  await expect(async () => {
    await waitForEditorSettled(page);
    expect(await visibleLines(page)).toContain("行90。");
  }).toPass();
  expect(await selection(page)).toEqual({ anchor: 0, head: 0 });
});

test("COMMENT-025: スレッドのない文書で右の欄の「コメント」を出すと、空のときの文が出る", async ({
  page,
}) => {
  await openWindow(page, CONTENT);
  await commentsMenu(page);
  await expect(panel(page).getByText(EMPTY, { exact: true })).toBeVisible();
});

test("COMMENT-026: 空白と改行だけでは付かず、Enter は改行。4501 文字で 4501 / 5000、5001 文字で赤くなり押せない。Esc で閉じて仮の強調が消え、スレッドは増えない", async ({
  page,
}) => {
  const { canonical, comments } = await openWindow(page, CONTENT);
  await selectText(page, canonical, "古い文");
  await addCommentMenu(page);
  const box = newThreadBox(page);
  await expect(box).toBeFocused();
  // 入力している間は仮に強調する。
  await expect.poll(async () => (await mark(page, "古い文")).alpha !== null).toBe(true);

  // 空白と改行だけ。
  await page.keyboard.type("  ");
  await page.keyboard.press("Enter");
  await page.keyboard.type(" ");
  await expect.poll(() => boxValue(box)).toBe("  \n ");
  await expect(commentButton(page)).toBeDisabled();
  await page.keyboard.press("Meta+Enter");
  await expect(box).toBeVisible();
  expect(comments.list()).toEqual([]);

  // 文字があっても Enter は改行を入れるだけ。
  await box.fill("直して");
  await box.press("End");
  await page.keyboard.press("Enter");
  await expect.poll(() => boxValue(box)).toBe("直して\n");
  await expect(box).toBeVisible();
  expect(comments.list()).toEqual([]);

  // 上限。
  await box.fill("あ".repeat(4501));
  const n4501 = panel(page).getByText("4501 / 5000", { exact: true });
  await expect(n4501).toBeVisible();
  await expect(commentButton(page)).toBeEnabled();
  await box.fill("あ".repeat(5001));
  const n5001 = panel(page).getByText("5001 / 5000", { exact: true });
  await expect(n5001).toBeVisible();
  await expect(n5001).toHaveCSS("color", RED);
  await expect(commentButton(page)).toBeDisabled();
  await box.press("Meta+Enter");
  expect(comments.list()).toEqual([]);

  // Esc で閉じる。
  await box.press("Escape");
  await expect(newThreadBox(page)).toHaveCount(0);
  await expect.poll(() => mark(page, "古い文")).toEqual(UNMARKED);
  expect(comments.list(undefined, true)).toEqual([]);
});

test("COMMENT-027: 入力欄を開いて 直して と打っている間に古い文がエージェントに消されると、「コメント」で付かずに 範囲がなくなったため付けられません が赤で出て、入力が残る", async ({
  page,
}) => {
  const { canonical, comments } = await openWindow(page, CONTENT);
  await selectText(page, canonical, "古い文");
  await addCommentMenu(page);
  await expect(newThreadBox(page)).toBeFocused();
  await page.keyboard.type("直して");

  canonical.agentEdit(canonical.content().indexOf("古い文"), 3, "", {
    editId: "e1",
    sessionId: null,
    agentName: "claude-code",
    tool: "replace_text",
    at: "2026-11-29T01:15:00.000Z",
  });
  await expect(editor(page)).not.toContainText("古い文");

  await commentButton(page).click();
  const error = panel(page).getByText(CANNOT_ADD, { exact: true });
  await expect(error).toBeVisible();
  await expect(error).toHaveCSS("color", RED);
  await expect.poll(() => boxValue(newThreadBox(page))).toBe("直して");
  expect(comments.list(undefined, true)).toEqual([]);
});

test("COMMENT-028: スレッドが 500 個の文書で付けると上限のエラーが赤で出て入力が残る。返信が本体に届かないと 送れませんでした: と理由が出て入力が残り、1 文字打つと消える @heavy", async ({
  page,
}) => {
  const content = "一\n古い文\n三\n";
  const { canonical, comments } = await openWindow(page, content, (c) => {
    for (let i = 0; i < 500; i++) {
      c.seed("doc-1", "一", [{ author: { kind: "agent", name: "claude-code" }, text: `既存${i}` }]);
    }
  });
  expect(comments.list()).toHaveLength(500);
  await selectText(page, canonical, "古い文");
  await addCommentMenu(page);
  await expect(newThreadBox(page)).toBeFocused();
  await page.keyboard.type("追加");
  await page.keyboard.press("Meta+Enter");

  const error = panel(page).getByText(TOO_MANY, { exact: true });
  await expect(error).toBeVisible();
  await expect(error).toHaveCSS("color", RED);
  await expect.poll(() => boxValue(newThreadBox(page))).toBe("追加");
  expect(comments.list()).toHaveLength(500);

  // 返信が本体に届かない。
  await newThreadBox(page).press("Escape");
  await expect(newThreadBox(page)).toHaveCount(0);
  comments.failReplies = true;
  await card(page, "既存0").getByText("既存0", { exact: true }).click();
  await replyBox(page).click();
  await page.keyboard.type("了解");
  await page.keyboard.press("Enter");
  const failure = panel(page).getByText(`送れませんでした: ${comments.sendFailure}`, {
    exact: true,
  });
  await expect(failure).toBeVisible();
  await expect(failure).toHaveCSS("color", RED);
  await expect.poll(() => boxValue(replyBox(page))).toBe("了解");
  await page.keyboard.type("ね");
  await expect(failure).toHaveCount(0);
});

test("COMMENT-029: 右の欄の切り替えは tablist で 2 つの tab を持ち、「コメント」の中身は名前 コメント の tabpanel、並びは list。札の名前に 古い文・コメント 2 件・未解決 が入る", async ({
  page,
}) => {
  await openWindow(page, CONTENT, (c) => {
    c.seed("doc-1", "古い文", [
      { author: { kind: "agent", name: "claude-code" }, text: "直しますか" },
      { author: { kind: "human" }, text: "了解" },
    ]);
  });
  await commentsMenu(page);
  const tablist = page.getByRole("tablist").filter({ has: switcher(page, "コメント") });
  await expect(tablist).toHaveCount(1);
  await expect(tablist.getByRole("tab")).toHaveText(["エージェントの編集", "コメント"]);
  await expect(panel(page)).toBeVisible();
  const c = cards(page);
  await expect(c).toHaveCount(1);
  // 札はスレッドの並び（list）の項目。
  expect(
    await c.evaluate((el) => {
      const list = el.parentElement!;
      return list.getAttribute("role") ?? list.tagName.toLowerCase();
    }),
  ).toMatch(/^(list|ul|ol)$/);
  await expect(c).toHaveAccessibleName(/古い文/);
  await expect(c).toHaveAccessibleName(/コメント 2 件/);
  await expect(c).toHaveAccessibleName(/未解決/);
});

// ---------------------------------------------------------------------------------------------
// 右の欄の切り替えとメニューの「表示」（docs/spec/app.md・docs/spec/agent-edits.md）

test("APP-068: 右の欄が隠れているときに「表示」の「コメント」で「コメント」が選ばれて出て、もう一度で隠れる。「エージェントの編集」を出しているときは隠れずに「コメント」に切り替わる", async ({
  page,
}) => {
  await openWindow(page, CONTENT);
  expect(await sideVisible(page)).toBe(false);

  await commentsMenu(page);
  await expect.poll(() => sideVisible(page)).toBe(true);
  await expect(switcher(page, "コメント")).toHaveAttribute("aria-selected", "true");
  await expect(panel(page)).toBeVisible();

  await commentsMenu(page);
  await expect.poll(() => sideVisible(page)).toBe(false);

  await agentEditsMenu(page);
  await expect.poll(() => sideVisible(page)).toBe(true);
  await expect(switcher(page, "エージェントの編集")).toHaveAttribute("aria-selected", "true");
  await commentsMenu(page);
  expect(await sideVisible(page)).toBe(true);
  await expect(switcher(page, "コメント")).toHaveAttribute("aria-selected", "true");
  await expect(panel(page)).toBeVisible();
});

test("AGENT-038: 右の欄が「コメント」を出しているときに「エージェントの編集」を選ぶと、隠れずに「エージェントの編集」が選ばれて一覧が出る。もう一度で隠れる", async ({
  page,
}) => {
  await openWindow(page, CONTENT);
  await commentsMenu(page);
  await expect(panel(page)).toBeVisible();

  await agentEditsMenu(page);
  expect(await sideVisible(page)).toBe(true);
  await expect(switcher(page, "エージェントの編集")).toHaveAttribute("aria-selected", "true");
  await expect(agentList(page)).toBeVisible();
  await expect(agentList(page).getByText("エージェントの編集はまだありません")).toBeVisible();
  await expect(panel(page)).toBeHidden();

  await agentEditsMenu(page);
  await expect.poll(() => sideVisible(page)).toBe(false);
});

/** タブのある文書のウィンドウ（入口 `/`）を開く。 */
async function openTabs(
  page: Page,
  files: FakeFile[],
  selected: number,
  seed: (comments: FakeComments, ids: string[]) => void,
): Promise<{ tabs: FakeTabs; comments: FakeComments }> {
  const tabs = new FakeTabs(files, selected);
  const comments = new FakeComments(
    (id) => ({ text: tabs.doc(id).text, path: tabs.doc(id).path ?? "" }),
    () => tabs.sent(),
  );
  seed(comments, tabs.ids());
  const handlers = await comments.attach(page);
  await tabs.attach(page, handlers);
  await page.goto("/");
  await expect(page.locator(".document-tab-bar")).toBeVisible();
  await expect(editor(page)).toContainText(files[selected].content.split("\n")[0]);
  return { tabs, comments };
}

async function selectTab(page: Page, name: string, shown: string): Promise<void> {
  await page
    .locator(".document-tab-bar")
    .getByRole("tab", { name: new RegExp(`^${name}`) })
    .click();
  await expect(editor(page)).toContainText(shown);
}

test("APP-067: 右の欄で「コメント」を選んでから b.md・a.md のタブを選ぶと、「コメント」のままそれぞれのスレッドが出る。2 つ目の文書のウィンドウの右の欄は隠れていて、出すと「エージェントの編集」", async ({
  page,
  context,
}) => {
  let seeded: ThreadView[] = [];
  await openTabs(
    page,
    [
      { name: "a.md", content: "エーの文\n" },
      { name: "b.md", content: "ビーの文\n" },
    ],
    0,
    (c, [a, b]) => {
      seeded = [
        c.seed(a, "エーの文", [
          { author: { kind: "agent", name: "claude-code" }, text: "エーの指摘" },
        ]),
        c.seed(b, "ビーの文", [
          { author: { kind: "agent", name: "claude-code" }, text: "ビーの指摘" },
        ]),
      ];
    },
  );
  expect(seeded).toHaveLength(2);
  await agentEditsMenu(page);
  await expect(switcher(page, "エージェントの編集")).toHaveAttribute("aria-selected", "true");
  await switcher(page, "コメント").click();
  await expect(switcher(page, "コメント")).toHaveAttribute("aria-selected", "true");
  await expect(card(page, "エーの指摘")).toBeVisible();

  await selectTab(page, "b.md", "ビーの文");
  await expect(panel(page)).toBeVisible();
  await expect(switcher(page, "コメント")).toHaveAttribute("aria-selected", "true");
  await expect(card(page, "ビーの指摘")).toBeVisible();
  await expect(card(page, "エーの指摘")).toHaveCount(0);

  await selectTab(page, "a.md", "エーの文");
  await expect(card(page, "エーの指摘")).toBeVisible();
  await expect(card(page, "ビーの指摘")).toHaveCount(0);

  // 2 つ目の文書のウィンドウ（新しいページ）。
  const second = await context.newPage();
  await openTabs(second, [{ name: "c.md", content: "シーの文\n" }], 0, () => {});
  await expect(second.getByRole("tab", { name: "コメント", exact: true })).toHaveCount(0);
  await expect(panel(second)).toBeHidden();
  await agentEditsMenu(second);
  await expect(switcher(second, "エージェントの編集")).toHaveAttribute("aria-selected", "true");
  await expect(agentList(second)).toBeVisible();
});
