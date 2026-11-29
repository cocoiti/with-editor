import { expect, type Page, test } from "@playwright/test";
import { FakeCanonical } from "./support/fake-canonical";
import { emitEvent, mockIpc } from "./support/mock-ipc";

// ほかの開く手段（docs/spec/files.md の「ほかの開く手段」の「ドロップの印」）の画面の受け入れテスト。
// 画面を Vite で起動し、本体との IPC は e2e/support/mock-ipc.ts で模す。Finder からファイルをドラッグして入れた・
// 外に出した・ドロップしたことは、本体がウィンドウに送るイベント `drop-target`（入れている間は `{ active: true }`、外に出した・
// ドロップした・取り消したら `{ active: false }`）に読み替える（ファイルのドラッグは WebView ではなく本体のウィンドウが受ける）。ドロップしたファイルをどのウィンドウのタブにするかは本体の側
// （crates/with-editor-core/tests/acceptance/opening.rs）で、WKWebView での見た目は docs/manual-tests/files.md で確かめる。

const INITIAL = "一行目\n二行目\n三行目\n";

async function openDocumentWindow(page: Page, canonical: FakeCanonical): Promise<void> {
  await page.clock.install();
  await canonical.attach(page, "window-1");
  await page.goto("/");
  await expect(page.locator(".cm-content")).toContainText("三行目");
  await page.clock.pauseAt(Date.now() + 60_000);
}

/** ドロップの枠（エディタの場所の内側の 2px のアクセントの色の枠）。 */
function dropFrame(page: Page) {
  return page.locator(".document-drop-frame");
}

async function frameStyle(page: Page) {
  return dropFrame(page).evaluate((el) => {
    const s = getComputedStyle(el);
    const accent = getComputedStyle(document.documentElement);
    return {
      border: [s.borderTopWidth, s.borderRightWidth, s.borderBottomWidth, s.borderLeftWidth],
      outline: s.outlineWidth,
      outlineStyle: s.outlineStyle,
      boxShadow: s.boxShadow,
      accentColor: accent.accentColor,
    };
  });
}

/** 枠が、エディタの場所（`.cm-editor`）を覆う位置にあるか。 */
async function frameCoversEditor(page: Page): Promise<boolean> {
  const frame = await dropFrame(page).boundingBox();
  const editor = await page.locator(".cm-editor").boundingBox();
  if (!frame || !editor) return false;
  return (
    frame.x <= editor.x + 1 &&
    frame.y <= editor.y + 1 &&
    frame.x + frame.width >= editor.x + editor.width - 1 &&
    frame.y + frame.height >= editor.y + editor.height - 1
  );
}

test("FILE-215: ファイルをドラッグして文書のウィンドウに入れている間だけ、エディタの場所の内側に 2px の枠が出て、外に出すと消える", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);
  await expect(dropFrame(page)).toBeHidden();

  await emitEvent(page, "drop-target", { active: true });

  await expect(dropFrame(page)).toBeVisible();
  expect(await frameCoversEditor(page)).toBe(true);
  const style = await frameStyle(page);
  const twoPx =
    style.border.every((w) => w === "2px") ||
    (style.outline === "2px" && style.outlineStyle !== "none") ||
    /\b2px\b/.test(style.boxShadow);
  expect(twoPx, JSON.stringify(style)).toBe(true);

  await emitEvent(page, "drop-target", { active: false });

  await expect(dropFrame(page)).toBeHidden();
});

test("FILE-215: ファイルをドロップすると枠が消える", async ({ page }) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);

  await emitEvent(page, "drop-target", { active: true });
  await expect(dropFrame(page)).toBeVisible();

  await emitEvent(page, "drop-target", { active: false });

  await expect(dropFrame(page)).toBeHidden();
});

test("FILE-215: エディタで選んだ文字をほかの行にドラッグすると、枠は出ず、文字がドロップした位置に動く", async ({
  page,
}) => {
  const canonical = new FakeCanonical(INITIAL);
  await openDocumentWindow(page, canonical);
  const lines = page.locator(".cm-line");

  const tabsBefore = await page.getByRole("tab").count();

  // 一行目の「一行目」を選ぶ（ダブルクリックでは語の切れ目が環境で変わるので、キーで選ぶ）。
  await lines.nth(0).click();
  await page.keyboard.press("Home");
  await page.keyboard.press("Shift+End");
  const from = await lines.nth(0).evaluate((line) => {
    const range = document.createRange();
    range.selectNodeContents(line);
    const r = range.getBoundingClientRect();
    return { x: r.x, y: r.y, width: r.width, height: r.height };
  });
  const to = await lines.nth(2).boundingBox();
  expect(from.width).toBeGreaterThan(0);
  expect(to).not.toBeNull();

  // エディタの中の文字のドラッグ（WebView の中の HTML のドラッグのイベント）を、選んだ文字から 3 行目の末尾へ送る。
  // このテストは DOM に DragEvent を直に送るので、macOS のドラッグの層（AppKit から WebView にドラッグを渡すか。
  // src-tauri/src/file_drop.rs）は確かめない。そこは docs/manual-tests/files.md の FILE-215 の手順 5 で確かめる。
  await page.evaluate(
    ({ from, to }) => {
      const start = document.elementFromPoint(from.x, from.y)!;
      const target = document.elementFromPoint(to.x, to.y)!;
      const data = new DataTransfer();
      const fire = (el: Element, type: string, x: number, y: number) =>
        el.dispatchEvent(
          new DragEvent(type, {
            bubbles: true,
            cancelable: true,
            clientX: x,
            clientY: y,
            dataTransfer: data,
          }),
        );
      fire(start, "dragstart", from.x, from.y);
      fire(target, "dragenter", to.x, to.y);
      fire(target, "dragover", to.x, to.y);
      fire(target, "drop", to.x, to.y);
      fire(start, "dragend", to.x, to.y);
    },
    {
      from: { x: from.x + from.width / 2, y: from.y + from.height / 2 },
      to: { x: to!.x + to!.width - 2, y: to!.y + to!.height / 2 },
    },
  );
  await expect(dropFrame(page)).toBeHidden();

  await expect.poll(() => canonical.content()).toBe("\n二行目\n三行目一行目\n");
  await expect(dropFrame(page)).toBeHidden();
  expect(await page.getByRole("tab").count()).toBe(tabsBefore);
});

test("FILE-215: 開始ウィンドウでは、ファイルをドラッグして入れている間だけ、中身の全体の内側に 2px の枠が出る", async ({
  page,
}) => {
  await mockIpc(
    page,
    {
      connection_info: () => ({
        port: 39217,
        token: "0123456789abcdef".repeat(4),
        url: "http://127.0.0.1:39217/mcp",
        command: "claude mcp add --transport http with-editor http://127.0.0.1:39217/mcp",
        status: { state: "listening", port: 39217 },
        statusMessage: "待ち受け中（127.0.0.1:39217）",
        saveError: null,
      }),
    },
    { label: "main" },
  );
  await page.goto("/");
  const app = page.locator("#app");
  await expect(app).toHaveAttribute("data-ready", "true");
  await expect(page.getByRole("button", { name: "ファイルを開く", exact: true })).toBeVisible();

  /** 開始ウィンドウの中身の全体（#app）の内側に描く枠の太さ（枠がなければ空）。 */
  const frame = () =>
    app.evaluate((el) => {
      for (const target of [el, ...Array.from(el.children)]) {
        for (const pseudo of [null, "::before", "::after"]) {
          const s = getComputedStyle(target, pseudo);
          if (pseudo && (s.content === "none" || s.display === "none")) continue;
          const widths = [
            s.borderTopWidth,
            s.borderRightWidth,
            s.borderBottomWidth,
            s.borderLeftWidth,
          ];
          if (s.borderTopStyle !== "none" && widths.every((w) => w === "2px")) return "2px";
          if (s.outlineStyle !== "none" && s.outlineWidth === "2px") return "2px";
          if (/inset[^,]*\b2px\b|\b2px\b[^,]*inset/.test(s.boxShadow)) return "2px";
        }
      }
      return "";
    });
  expect(await frame()).toBe("");

  await emitEvent(page, "drop-target", { active: true });
  await expect.poll(frame).toBe("2px");

  await emitEvent(page, "drop-target", { active: false });
  await expect.poll(frame).toBe("");
});
