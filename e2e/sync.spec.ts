import { expect, type Page, test } from "@playwright/test";
import { FakeCanonical } from "./support/fake-canonical";

// 同時の変更の収束（docs/spec/sync.md）と人間の取り消し（docs/spec/editor.md の EDIT-004）の、文書のウィンドウの側の受け入れテスト。
// エージェントの編集は、模した正本に入れた変更（FakeCanonical の agentInsert）がウィンドウに届くことで模す。
// 画面を Vite で起動し（入口は本番と同じ `/`、ウィンドウのラベルは `window-1`）、本体の正本と同期の窓口は
// e2e/support/fake-canonical.ts で模す。正本（MCP の `read_document` が読むもの）は FakeCanonical の content() で読む。
// 正本の側が読めないデータを受け取ったとき（SYNC-011）は、本体の側を
// crates/with-editor-core/tests/acceptance/sync.rs で確かめる。
// 1 秒のつなぎ直しは実時間で待たず、時計を差し替えて止めておき runFor で進める。

const INITIAL = "既存の行\n";
const SYNC_TROUBLE = "本体と同期できません。つなぎ直しています";

async function openDocumentWindow(page: Page, canonical: FakeCanonical): Promise<void> {
  await page.clock.install();
  await canonical.attach(page, "window-1");
  await page.goto("/");
  // 正本の内容がウィンドウに届くまで待つ。
  await expect(page.locator(".cm-content")).toContainText("既存の行");
  await page.clock.pauseAt(Date.now() + 60_000);
  // 文書の末尾に打つ。
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
}

test("SYNC-009: 送信が 1 回だけ失敗する状態で あいう と打つと、ウィンドウに残り、1 秒あまりで正本にも入る", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);
  canonical.failNext(1);

  await page.keyboard.insertText("あいう");

  await expect.poll(() => canonical.failures).toBe(1);
  await expect(page.locator(".cm-content")).toContainText("あいう");
  expect(canonical.content()).not.toContain("あいう");

  await page.clock.runFor(1200);
  await expect.poll(() => canonical.content()).toBe(`${INITIAL}あいう`);
  await expect(page.locator(".cm-content")).toContainText("あいう");
});

test("SYNC-010: 送信が 3 回続けて失敗すると同期できない帯が出て、送れるようになると帯が消え、失敗の間に打った内容が正本に入る", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);
  const banner = page.getByText(SYNC_TROUBLE);
  canonical.failing = true;

  // 1 回目の失敗。まだ帯は出ない。
  const chars = ["か", "き", "く", "け", "こ"];
  let typed = chars.shift()!;
  await page.keyboard.insertText(typed);
  await expect.poll(() => canonical.failures).toBe(1);
  await expect(banner).toBeHidden();

  // 変更を送ろうとして（打って、つなぎ直しの 1 秒を進めて）、続けて 3 回まで失敗させる。
  while (canonical.failures < 3) {
    const before = canonical.failures;
    const next = chars.shift();
    if (next === undefined) throw new Error("3 回の失敗に届かない");
    typed += next;
    await page.keyboard.insertText(next);
    await page.clock.runFor(1000);
    await expect.poll(() => canonical.failures).toBeGreaterThan(before);
  }
  await expect(banner).toBeVisible();
  await expect(page.locator(".cm-content")).toContainText(typed);
  expect(canonical.content()).toBe(INITIAL);

  // 送れるようにして、つなぎ直しを待つ。
  canonical.failing = false;
  await page.clock.runFor(1200);
  await expect.poll(() => canonical.content()).toBe(`${INITIAL}${typed}`);
  await expect(banner).toBeHidden();
  await expect(page.locator(".cm-content")).toContainText(typed);
});

/** 時計を差し替えずに文書のウィンドウを開き、正本の内容が届くまで待つ。 */
async function openWithRealClock(
  page: Page,
  canonical: FakeCanonical,
  first: string,
): Promise<void> {
  await canonical.attach(page, "window-1");
  await page.goto("/");
  await expect(page.locator(".cm-content")).toContainText(first);
}

/** ウィンドウに見えている行の内容（エディタの見える範囲に上端から下端まで収まっている行だけ）。 */
async function visibleLines(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const scroller = document.querySelector(".cm-scroller");
    if (!scroller) throw new Error("エディタが見つからない");
    const view = scroller.getBoundingClientRect();
    return Array.from(document.querySelectorAll(".cm-line"))
      .filter((line) => {
        const rect = line.getBoundingClientRect();
        return rect.height > 0 && rect.top >= view.top && rect.bottom <= view.bottom;
      })
      .map((line) => line.textContent ?? "");
  });
}

test("SYNC-002: カーソルが 5 行目の行頭にあるときにエージェントが先頭に 3 行を挿入すると、X は挿入後の 8 行目の行頭に入る", async ({
  page,
}) => {
  const initial = "一行目\n二行目\n三行目\n四行目\n五行目\n六行目\n";
  const canonical = new FakeCanonical(initial);
  await openWithRealClock(page, canonical, "五行目");
  await page.locator(".cm-line", { hasText: "五行目" }).click();
  await page.keyboard.press("Home");

  canonical.agentInsert("挿入1\n挿入2\n挿入3\n", 0);
  await expect(page.locator(".cm-content")).toContainText("挿入3");
  await page.keyboard.insertText("X");

  await expect.poll(() => canonical.content().split("\n")[7]).toBe("X五行目");
  expect(canonical.content()).toBe(`挿入1\n挿入2\n挿入3\n${initial.replace("五行目", "X五行目")}`);
});

test("SYNC-007: 100 行目あたりを見ているときにエージェントが先頭に 30 行を挿入しても、見えている行の内容が変わらない", async ({
  page,
}) => {
  const initial = Array.from({ length: 200 }, (_, i) => `元の${i + 1}行目`).join("\n") + "\n";
  const canonical = new FakeCanonical(initial);
  await openWithRealClock(page, canonical, "元の1行目");
  // 100 行目がエディタの上端あたりに来るまでスクロールする（行の高さは目安なので、少し手前に合わせる）。
  await page.evaluate(() => {
    const scroller = document.querySelector(".cm-scroller")!;
    const line = Array.from(document.querySelectorAll(".cm-line")).find(
      (el) => el.textContent === "元の1行目",
    )!;
    scroller.scrollTop = line.getBoundingClientRect().height * 97;
  });
  await expect.poll(async () => (await visibleLines(page)).includes("元の105行目")).toBe(true);
  const before = await visibleLines(page);
  const scrollHeight = () =>
    page.evaluate(() => document.querySelector(".cm-scroller")!.scrollHeight);
  const heightBefore = await scrollHeight();

  const inserted = Array.from({ length: 30 }, (_, i) => `挿入${i + 1}`).join("\n") + "\n";
  canonical.agentInsert(inserted, 0);
  // 挿入がウィンドウに届いた（文書が長くなった）のを待つ。
  await expect.poll(scrollHeight).toBeGreaterThan(heightBefore);

  await expect.poll(() => visibleLines(page)).toEqual(before);
});

test("EDIT-004: 人間が 1 行目に 人間 と打ったあとエージェントが末尾に エージェント を挿入し、Cmd+Z を押すと 人間 だけが消える", async ({
  page,
}) => {
  const canonical = new FakeCanonical("\n");
  await openWithRealClock(page, canonical, "");
  await expect.poll(() => canonical.connects).toBeGreaterThan(0);
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+Home");
  await page.keyboard.insertText("人間");
  await expect.poll(() => canonical.content()).toBe("人間\n");

  canonical.agentInsert("エージェント");
  await expect(page.locator(".cm-content")).toContainText("エージェント");
  await page.keyboard.press("ControlOrMeta+z");

  await expect.poll(() => canonical.content()).toBe("\nエージェント");
  await expect(page.locator(".cm-content")).not.toContainText("人間");
  await expect(page.locator(".cm-content")).toContainText("エージェント");
});

test("SYNC-015: 同期できない帯が出ている間に打つと、本体に送れていない変更があると知らせ、閉じる前の送り切りには送り切れなかったと返す", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);
  const banner = page.getByText(SYNC_TROUBLE);
  canonical.failing = true;

  await page.keyboard.insertText("あ");
  for (let i = 0; canonical.failures < 3 && i < 5; i += 1) {
    await page.clock.runFor(1000);
    await page.keyboard.insertText("い");
  }
  await expect(banner).toBeVisible();
  await expect
    .poll(() => ipcCalls(page, "document_unsent"))
    .toEqual([{ documentId: "doc-1", unsent: true }]);

  // Cmd+W の前の送り切り: 送れないので、送り切れなかったと返す。
  await page.evaluate(() =>
    (window as unknown as { __EMIT_EVENT__: (e: string, p: unknown) => void }).__EMIT_EVENT__(
      "document-flush",
      { documentId: "doc-1" },
    ),
  );
  await expect
    .poll(() => ipcCalls(page, "document_flushed"))
    .toEqual([{ documentId: "doc-1", complete: false }]);
  await expect(page.locator(".cm-content")).toContainText("あ");
  expect(canonical.content()).toBe(INITIAL);
});

/** 画面が呼んだコマンド `cmd` の引数（呼んだ順）。 */
async function ipcCalls(page: Page, cmd: string): Promise<unknown[]> {
  return page.evaluate(
    (name) =>
      (window as unknown as { __IPC_CALLS__: { cmd: string; args: unknown }[] }).__IPC_CALLS__
        .filter((c) => c.cmd === name)
        .map((c) => c.args),
    cmd,
  );
}
