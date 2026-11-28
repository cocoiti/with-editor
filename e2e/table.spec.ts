import { expect, type Page, test } from "@playwright/test";

// 表の文書（docs/spec/table.md）の画面の側の受け入れテスト。
// IPC を使わない入口 /e2e/fixtures/editor.html?name=...&content=... でエディタを開いて確かめる。
// 題名・list_documents の kind は crates/with-editor-core/tests/acceptance/table.rs で確かめる。

async function openEditor(page: Page, name: string, content: string): Promise<void> {
  const query = new URLSearchParams({ name, content }).toString();
  await page.goto(`/e2e/fixtures/editor.html?${query}`);
  await expect(page.locator("#editor")).toHaveAttribute("data-ready", "true");
}

/** 文書の表示の中の文字ごとに、その文字を囲む要素の書式（大きさ・太さ・色・字体・斜体）を返す。 */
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

test("TABLE-001: a.csv を開いたとき、テキストがそのまま（ハイライトなしで）出る", async ({
  page,
}) => {
  await openEditor(page, "a.csv", "名前,数\nりんご,3\n");

  await expect(page.locator(".cm-content .cm-line")).toHaveText(["名前,数", "りんご,3", ""]);
  const styles = await textStyles(page);
  expect(styles.map((s) => s.text).join("")).toBe("名前,数りんご,3");
  // ハイライトがなければ、どの文字も同じ書式で出る。
  expect(new Set(styles.map((s) => s.style)).size).toBe(1);
});

test("TABLE-001: a.csv では # で始まる行も見出しとしてハイライトされない", async ({ page }) => {
  await openEditor(page, "a.csv", "# 名前,数\nりんご,3\n");

  await expect(page.locator(".cm-content .cm-line").first()).toHaveText("# 名前,数");
  const styles = await textStyles(page);
  expect(new Set(styles.map((s) => s.style)).size).toBe(1);
});
