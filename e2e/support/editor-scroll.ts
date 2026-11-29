import { expect, type Page } from "@playwright/test";

// エディタ（CodeMirror）のスクロールを確かめる受け入れテストの共通の手順。
// CodeMirror は、スクロールの位置を書いたあとやタブを選び直したあとに、次のフレーム（requestAnimationFrame）で
// 行の高さを測り直し、見える範囲の行を描き直す。測り直しで高さの見積もりが変わると、スクロールの位置も
// ずれることがある。測り直しの前に位置を書いたり読んだりすると結果が揺れるので、
// 位置を書く前と読む前に {@link waitForEditorSettled} で測り直しが落ち着くのを待つ。実時間では待たない。
// フレームの数で待つので、page.clock で時計を差し替えて止めているページでは使わない。

/** エディタの見える範囲に上端から下端まで収まっている行の内容。 */
export function visibleLines(page: Page): Promise<string[]> {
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

/** エディタのスクロールの位置（`.cm-scroller` の scrollTop）。 */
export function scrollTop(page: Page): Promise<number> {
  return page.evaluate(() => {
    const scroller = document.querySelector(".cm-scroller");
    if (!scroller) throw new Error("エディタが見つからない");
    return scroller.scrollTop;
  });
}

/**
 * CodeMirror の測り直しが落ち着くまで待つ。スクロールの位置・文書の高さ・描いている行が、
 * 続けて 3 フレームの間変わらなくなったら落ち着いたとする（測り直しは requestAnimationFrame で走るので、
 * フレームの数で待つ）。ホイールのなめらかなスクロールが続いている間も、位置が変わるので待つ。
 */
export async function waitForEditorSettled(page: Page): Promise<void> {
  const settled = await page.evaluate(async () => {
    const STABLE_FRAMES = 3;
    const MAX_FRAMES = 600;
    const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    const state = () => {
      const scroller = document.querySelector(".cm-scroller");
      if (!scroller) return "";
      const lines = Array.from(document.querySelectorAll(".cm-line"));
      return [
        scroller.scrollTop,
        scroller.scrollHeight,
        lines.length,
        lines[0]?.textContent ?? "",
        lines[0]?.getBoundingClientRect().top ?? 0,
      ].join("|");
    };
    let last = state();
    let stable = 0;
    for (let i = 0; i < MAX_FRAMES; i++) {
      await frame();
      const now = state();
      stable = now === last ? stable + 1 : 0;
      last = now;
      if (stable >= STABLE_FRAMES) return true;
    }
    return false;
  });
  expect(settled, "エディタの測り直しが落ち着かない").toBe(true);
}

/**
 * 100 行目あたりがエディタの上端に来るまでスクロールする
 * （行の高さは目安なので、少し手前に合わせる）。測り直しが落ち着いてから位置を書き、書いたあとも
 * 落ち着くのを待ってから見えている行を確かめる。見積もりがずれて届かなかったときは書き直す。
 */
export async function scrollToAbout100(page: Page, line105: string): Promise<void> {
  await waitForEditorSettled(page);
  await expect(async () => {
    await page.evaluate(() => {
      const scroller = document.querySelector(".cm-scroller")!;
      // 行はどれも 1 行に収まる同じ高さなので、描かれている行の高さで位置を決める。
      const line = document.querySelector(".cm-content .cm-line")!;
      scroller.scrollTop = line.getBoundingClientRect().height * 97;
    });
    await waitForEditorSettled(page);
    expect(await visibleLines(page)).toContain(line105);
  }).toPass();
}
