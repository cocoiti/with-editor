import { expect, type Page, test } from "@playwright/test";
import { FakeCanonical } from "./support/fake-canonical";

// ウィンドウと正本の同期が途切れたとき（docs/spec/sync.md）の、文書のウィンドウの側の受け入れテスト。
// 画面を Vite で起動し（入口は本番と同じ `/`、ウィンドウのラベルは `doc-1`）、本体の正本と同期の窓口は
// e2e/support/fake-canonical.ts で模す。正本（MCP の `read_document` が読むもの）は FakeCanonical の content() で読む。
// 正本の側が読めないデータを受け取ったとき（SYNC-011）は、本体の側を
// crates/with-editor-core/tests/acceptance/sync.rs で確かめる。
// 1 秒のつなぎ直しは実時間で待たず、時計を差し替えて止めておき runFor で進める。

const INITIAL = "既存の行\n";
const SYNC_TROUBLE = "本体と同期できません。つなぎ直しています";

async function openDocumentWindow(page: Page, canonical: FakeCanonical): Promise<void> {
  await page.clock.install();
  await canonical.attach(page, "doc-1");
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

test("SYNC-010: 送信が 3 回続けて失敗すると同期できない帯が出て、送れるようになると帯が消え、失敗の間に打った内容が正本に入る（仮定）", async ({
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
