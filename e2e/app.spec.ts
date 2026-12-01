import { type BrowserContext, expect, type Locator, type Page, test } from "@playwright/test";
import { FakeCanonical } from "./support/fake-canonical";
import { emitEvent, mockIpc } from "./support/mock-ipc";

// アプリの起動・設定（docs/spec/app.md）の画面の受け入れテスト。
// 画面を Vite で起動し、本体（MCP サーバの制御）は Node の側の FakeBackend で模す。FakeBackend は SPEC の
// 「ポートの変更」「トークンの作り直し」の振る舞いをまね、接続情報が変わったら開いているすべてのウィンドウ
// （ページ）に connection-info-changed を送る。本体そのものの振る舞いは
// crates/with-editor-core/tests/acceptance/app.rs で確かめる。
// アプリのメニュー・ウィンドウの数・Dock・トークンを作り直す前の確かめのシート（APP-027・APP-030・APP-117〜APP-122 の
// シートとキー）と、設定ファイル・実際の接続（APP-001・APP-002・
// APP-004・APP-006・APP-007 の本体の側）は docs/manual-tests/app.md で手で確かめる。

const INITIAL_TOKEN = "0123456789abcdef".repeat(4);
const PORT_ERROR = "1024〜65535 の整数を入力してください";
const CONNECTION_INFO_CHANGED = "connection-info-changed";

interface ConnectionInfo {
  port: number;
  token: string;
  url: string;
  command: string;
  eventsCommand: string;
  status: { state: "listening"; port: number } | { state: "failed"; port: number; reason: string };
  statusMessage: string;
  saveError: string | null;
  migrationError: string | null;
}

function urlOf(port: number): string {
  return `http://127.0.0.1:${port}/mcp`;
}

function commandOf(port: number, token: string): string {
  return `claude mcp add --transport http with-editor ${urlOf(port)} --header "Authorization: Bearer ${token}"`;
}

function eventsCommandOf(port: number, token: string): string {
  return `curl -N -H "Authorization: Bearer ${token}" http://127.0.0.1:${port}/events | grep --line-buffered "^data: "`;
}

/** 本体を模したもの。ページをまたいで 1 つの状態を持つ。トークンは決まった順に作る（乱数を使わない）。 */
class FakeBackend {
  private port = 39217;
  private token = INITIAL_TOKEN;
  private generated = 0;
  private readonly pages: Page[] = [];
  /** ポートの変更のコマンドの結果（成功したら true）。 */
  readonly changePortResults: boolean[] = [];
  /**
   * トークンを作り直す前の確かめ（本体が出すシート）で選ぶボタン。`true` なら「作り直す」、`false` なら「キャンセル」。
   * シートそのものは docs/manual-tests/app.md で確かめる。
   */
  regenerateAnswer = true;
  /** トークンを作り直す前の確かめを出した回数。 */
  confirmations = 0;
  /** 設定ファイルを書けないときの理由（`null` なら書ける）。書けないときも作り直しはメモリの値を変える。 */
  saveError: string | null = null;
  /** 起動のときに以前のデータのフォルダから引き継げなかったときの文（`null` なら引き継げた・引き継ぐものがない）。 */
  migrationError: string | null = null;

  /** `failure` を渡すと、MCP サーバを起動できなかった状態（理由は `failure`）で始める。 */
  constructor(private failure: string | null = null) {}

  info(): ConnectionInfo {
    const status: ConnectionInfo["status"] =
      this.failure === null
        ? { state: "listening", port: this.port }
        : { state: "failed", port: this.port, reason: this.failure };
    return {
      port: this.port,
      token: this.token,
      url: urlOf(this.port),
      command: commandOf(this.port, this.token),
      eventsCommand: eventsCommandOf(this.port, this.token),
      status,
      statusMessage:
        this.failure === null
          ? `待ち受け中（127.0.0.1:${this.port}）`
          : `MCP サーバを起動できません: ${this.failure}`,
      saveError: this.saveError,
      migrationError: this.migrationError,
    };
  }

  /** `label` のウィンドウを開く。 */
  async open(
    context: BrowserContext,
    label: string,
    setup?: (page: Page) => Promise<void>,
  ): Promise<Page> {
    const page = await context.newPage();
    await setup?.(page);
    await page.exposeFunction("__fakeBackend", (cmd: string, args: unknown) =>
      this.handle(cmd, args),
    );
    await mockIpc(
      page,
      {
        connection_info: async () => unwrap(await callBackend("connection_info", {})),
        change_port: async (args) => unwrap(await callBackend("change_port", args)),
        regenerate_token: async () => unwrap(await callBackend("regenerate_token", {})),
      },
      { label },
    );
    await page.goto("/");
    await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
    this.pages.push(page);
    return page;
  }

  private async handle(cmd: string, args: unknown): Promise<{ value?: unknown; error?: string }> {
    switch (cmd) {
      case "connection_info":
        return { value: this.info() };
      case "change_port": {
        const input = String((args as { input: string }).input).trim();
        const port = /^[0-9]+$/.test(input) ? Number(input) : NaN;
        if (!Number.isInteger(port) || port < 1024 || port > 65535) {
          this.changePortResults.push(false);
          return { error: PORT_ERROR };
        }
        this.changePortResults.push(true);
        if (port !== this.port) {
          this.port = port;
          await this.broadcast();
        }
        return { value: this.info() };
      }
      case "regenerate_token": {
        this.confirmations += 1;
        if (!this.regenerateAnswer) return { value: null };
        this.generated += 1;
        this.token = this.generated.toString(16).padStart(2, "0").repeat(32);
        await this.broadcast();
        return { value: this.info() };
      }
      default:
        return { error: `模していないコマンド: ${cmd}` };
    }
  }

  private async broadcast(): Promise<void> {
    const info = this.info();
    await Promise.all(this.pages.map((page) => emitEvent(page, CONNECTION_INFO_CHANGED, info)));
  }
}

// 以下の 2 つはページの中で動く（mockIpc の handlers の中から呼ぶ）。関数の文字列にして渡されるので、
// handlers からは名前で呼べない。そのため handlers の中に同じ処理を書く代わりに、グローバルに置く。
declare function callBackend(
  cmd: string,
  args: unknown,
): Promise<{ value?: unknown; error?: string }>;
declare function unwrap(result: { value?: unknown; error?: string }): unknown;

/** ページの中に callBackend・unwrap を置く（Tauri と同じく、失敗は文字列で投げる）。 */
async function installPageHelpers(context: BrowserContext): Promise<void> {
  await context.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    w.callBackend = (cmd: string, args: unknown) =>
      (w.__fakeBackend as (c: string, a: unknown) => Promise<unknown>)(cmd, args);
    w.unwrap = (result: { value?: unknown; error?: string }) => {
      if (result.error !== undefined) throw result.error;
      return result.value;
    };
  });
}

/** 接続情報の 1 行（見出しが `heading` の行）。 */
function row(page: Page, heading: string): Locator {
  return page
    .locator("#app dl > div")
    .filter({ has: page.getByRole("term").getByText(heading, { exact: true }) });
}

function valueOf(page: Page, heading: string): Locator {
  return row(page, heading).getByRole("definition").locator("code");
}

function copyButton(page: Page, heading: string): Locator {
  return row(page, heading).getByRole("button");
}

async function expectConnectionInfo(page: Page, port: number, token: string): Promise<void> {
  await expect(valueOf(page, "URL")).toHaveText(urlOf(port));
  await expect(valueOf(page, "トークン")).toHaveText(token);
  await expect(valueOf(page, "Claude Code に登録するコマンド")).toHaveText(commandOf(port, token));
  await expect(page.getByRole("status")).toHaveText(`待ち受け中（127.0.0.1:${port}）`);
}

function portInput(page: Page): Locator {
  return page.getByLabel("ポート", { exact: true });
}

/** 設定のウィンドウに出ているトークン。 */
function settingsToken(page: Page): Locator {
  return page.locator("#app").getByText(/^[0-9a-f]{64}$/);
}

// 時計を差し替え、止めておく（2 秒を実時間で待たずに runFor で進める）。
const CLOCK_START = new Date("2026-01-01T00:00:00Z");
const PAUSE_AT = new Date("2026-01-01T01:00:00Z");
function installPausedClock(page: Page): Promise<void> {
  return page.clock.install({ time: CLOCK_START });
}

test.use({ viewport: { width: 640, height: 520 } });

test.beforeEach(async ({ context }) => {
  await installPageHelpers(context);
});

test("APP-001: 開始ウィンドウの接続情報に http://127.0.0.1:39217/mcp と 64 文字の 16 進数のトークンが出る", async ({
  context,
}) => {
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");

  await expect(valueOf(start, "URL")).toHaveText("http://127.0.0.1:39217/mcp");
  await expect(valueOf(start, "トークン")).toHaveText(/^[0-9a-f]{64}$/);
  await expect(valueOf(start, "トークン")).toHaveText(INITIAL_TOKEN);
});

test("APP-003: コマンドの「コピー」で、クリップボードに SPEC のとおりの Claude Code に登録するコマンドが入る", async ({
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");

  await copyButton(start, "Claude Code に登録するコマンド").click();
  await expect
    .poll(() => start.evaluate(() => navigator.clipboard.readText()))
    .toBe(
      `claude mcp add --transport http with-editor http://127.0.0.1:39217/mcp --header "Authorization: Bearer ${INITIAL_TOKEN}"`,
    );
});

test("APP-004: 設定のウィンドウでポートを 40001 で保存すると、接続情報の URL が http://127.0.0.1:40001/mcp になる", async ({
  context,
}) => {
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");
  const settings = await backend.open(context, "settings");

  await portInput(settings).fill("40001");
  await settings.getByRole("button", { name: "保存" }).click();

  await expect(valueOf(start, "URL")).toHaveText("http://127.0.0.1:40001/mcp");
  expect(backend.changePortResults).toEqual([true]);
});

test("APP-005: ポートに 80・70000 を入れて保存すると、理由の文が出て、保存のコマンドは失敗し、URL は変わらない", async ({
  context,
}) => {
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");
  const settings = await backend.open(context, "settings");
  const input = portInput(settings);

  for (const value of ["80", "70000"]) {
    await input.fill(value);
    await settings.getByRole("button", { name: "保存" }).click();
    await expect(settings.getByText(PORT_ERROR, { exact: true })).toBeVisible();
    await expect(input).toHaveValue(value);
    await expect(valueOf(start, "URL")).toHaveText("http://127.0.0.1:39217/mcp");
  }
  await expect.poll(() => backend.changePortResults).toEqual([false, false]);
  expect(backend.info().port).toBe(39217);
});

test("APP-006: MCP サーバを起動できないとき、接続情報に「MCP サーバを起動できません」と理由が出る", async ({
  context,
}) => {
  const backend = new FakeBackend("ポート 39217 はほかのプログラムが使っています");
  const start = await backend.open(context, "main");

  await expect(start.getByRole("status")).toHaveText(
    "MCP サーバを起動できません: ポート 39217 はほかのプログラムが使っています",
  );
  // 待ち受けられていないときも、URL は設定のポートのもの。
  await expect(valueOf(start, "URL")).toHaveText("http://127.0.0.1:39217/mcp");
});

test("APP-007: 「トークンを作り直す」を押して確かめで「作り直す」を選ぶと、出ているトークンとコマンドが新しいトークンに変わる", async ({
  context,
}) => {
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");
  const settings = await backend.open(context, "settings");
  await expect(settingsToken(settings)).toHaveText(INITIAL_TOKEN);

  await settings.getByRole("button", { name: "トークンを作り直す" }).click();

  const newToken = backend.info().token;
  expect(newToken).not.toBe(INITIAL_TOKEN);
  await expect(settingsToken(settings)).toHaveText(newToken);
  await expect(valueOf(start, "トークン")).toHaveText(newToken);
  await expect(valueOf(start, "Claude Code に登録するコマンド")).toHaveText(
    commandOf(39217, newToken),
  );
});

test("APP-013: 設定ファイルを書けないときも 設定を保存できません が出て、確かめで「作り直す」を選ぶと新しいトークンになり、設定を保存できません が出たまま", async ({
  context,
}) => {
  const backend = new FakeBackend();
  backend.saveError = "設定を保存できません: Permission denied (os error 13)";
  const start = await backend.open(context, "main");
  const settings = await backend.open(context, "settings");
  await expect(start.getByRole("status")).toHaveText("待ち受け中（127.0.0.1:39217）");
  await expect(start.getByText(/^設定を保存できません: .+/)).toBeVisible();
  await expect(valueOf(start, "トークン")).toHaveText(INITIAL_TOKEN);

  backend.regenerateAnswer = true;
  await settings.getByRole("button", { name: "トークンを作り直す" }).click();

  await expect.poll(() => backend.confirmations).toBe(1);
  const newToken = backend.info().token;
  expect(newToken).not.toBe(INITIAL_TOKEN);
  await expect(settingsToken(settings)).toHaveText(newToken);
  await expect(valueOf(start, "トークン")).toHaveText(newToken);
  await expect(start.getByText(/^設定を保存できません: .+/)).toBeVisible();
});

test("APP-126: 以前のデータのフォルダから引き継げなかったときは、接続情報の下に「以前のデータを引き継げません: {理由}」が出て、トークンを作り直しても出たまま", async ({
  context,
}) => {
  const backend = new FakeBackend();
  backend.migrationError = "以前のデータを引き継げません: Permission denied (os error 13)";
  const start = await backend.open(context, "main");
  const settings = await backend.open(context, "settings");

  await expect(valueOf(start, "トークン")).toHaveText(INITIAL_TOKEN);
  await expect(start.getByRole("status")).toHaveText("待ち受け中（127.0.0.1:39217）");
  const message = start.getByText("以前のデータを引き継げません: Permission denied (os error 13)", {
    exact: true,
  });
  await expect(message).toBeVisible();
  // 接続情報の下に出る。
  const infoBox = await start.locator("#app dl").boundingBox();
  const messageBox = await message.boundingBox();
  expect(infoBox).not.toBeNull();
  expect(messageBox).not.toBeNull();
  expect(messageBox!.y).toBeGreaterThanOrEqual(infoBox!.y + infoBox!.height);

  backend.regenerateAnswer = true;
  await settings.getByRole("button", { name: "トークンを作り直す" }).click();
  const newToken = "01".repeat(32);
  await expect(valueOf(start, "トークン")).toHaveText(newToken);
  await expect(message).toBeVisible();
});

test("APP-123: 以前のデータのフォルダから引き継げたときは、接続情報の下に「以前のデータを引き継げません」が出ない", async ({
  context,
}) => {
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");

  await expect(valueOf(start, "トークン")).toHaveText(INITIAL_TOKEN);
  await expect(start.getByRole("status")).toHaveText("待ち受け中（127.0.0.1:39217）");
  await expect(start.getByText(/以前のデータを引き継げません/)).toHaveCount(0);
});

test("APP-020: 開始ウィンドウの題名が with-editor で、接続情報の 3 行が省略されずコピーのボタン付きで出て、その下に状態が出る", async ({
  context,
}) => {
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");

  await expect(start).toHaveTitle("with-editor");
  await expectConnectionInfo(start, 39217, INITIAL_TOKEN);

  const headings = ["URL", "トークン", "Claude Code に登録するコマンド"];
  let rowsBottom = 0;
  for (const heading of headings) {
    await expect(copyButton(start, heading)).toHaveText("コピー");
    const value = valueOf(start, heading);
    await expect(value).not.toContainText("…");
    // 値は `…` で切られず、横にはみ出してもいない（隠れていない）。
    const clipped = await value.evaluate((el) => {
      const style = getComputedStyle(el);
      return style.textOverflow === "ellipsis" || el.scrollWidth > el.clientWidth + 1;
    });
    expect(clipped, `${heading} の値が切れている`).toBe(false);
    // 値は人間が選べる文字で出る。
    expect(await value.evaluate((el) => getComputedStyle(el).userSelect)).not.toBe("none");
    const box = await row(start, heading).boundingBox();
    rowsBottom = Math.max(rowsBottom, box!.y + box!.height);
  }

  // 長いコマンドはウィンドウの幅で折り返す（ページを横にはみ出さない）。
  const command = valueOf(start, "Claude Code に登録するコマンド");
  const commandBox = await command.boundingBox();
  expect(commandBox!.x + commandBox!.width).toBeLessThanOrEqual(640);
  const lineHeight = await command.evaluate((el) => {
    const style = getComputedStyle(el);
    return parseFloat(style.lineHeight) || parseFloat(style.fontSize) * 1.2;
  });
  expect(commandBox!.height).toBeGreaterThan(lineHeight * 1.5);

  // 状態は 3 行の下に出る。
  const status = await start.getByRole("status").boundingBox();
  expect(status!.y).toBeGreaterThanOrEqual(rowsBottom - 1);
});

test("APP-021: URL の「コピー」でクリップボードに URL が入り、「コピーしました」になって 2 秒後に「コピー」に戻る。トークンの「コピー」ではトークンが入る", async ({
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const backend = new FakeBackend();
  const start = await backend.open(context, "main", installPausedClock);
  await start.clock.pauseAt(PAUSE_AT);
  const clipboard = () => start.evaluate(() => navigator.clipboard.readText());

  const urlButton = copyButton(start, "URL");
  await urlButton.click();
  await expect.poll(clipboard).toBe("http://127.0.0.1:39217/mcp");
  await expect(urlButton).toHaveText("コピーしました");
  await start.clock.runFor(1900);
  await expect(urlButton).toHaveText("コピーしました");
  await start.clock.runFor(100);
  await expect(urlButton).toHaveText("コピー");

  const tokenButton = copyButton(start, "トークン");
  await tokenButton.click();
  await expect.poll(clipboard).toBe(INITIAL_TOKEN);
  await expect(tokenButton).toHaveText("コピーしました");
  await start.clock.runFor(2000);
  await expect(tokenButton).toHaveText("コピー");
});

test("APP-022: クリップボードに書けないときに「コピー」を押すと、2 秒だけ「コピーできません」になり「コピー」に戻る", async ({
  context,
}) => {
  await context.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: () => Promise.reject(new DOMException("denied", "NotAllowedError")),
        readText: () => Promise.reject(new DOMException("denied", "NotAllowedError")),
      },
    });
  });
  const backend = new FakeBackend();
  const start = await backend.open(context, "main", installPausedClock);
  await start.clock.pauseAt(PAUSE_AT);

  for (const heading of ["URL", "トークン", "Claude Code に登録するコマンド"]) {
    const button = copyButton(start, heading);
    await button.click();
    await expect(button).toHaveText("コピーできません");
    await start.clock.runFor(1900);
    await expect(button).toHaveText("コピーできません");
    await start.clock.runFor(100);
    await expect(button).toHaveText("コピー");
  }
});

test("APP-023: ポートに 80 を入れて保存すると理由が出て欄も URL もそのまま。40001 を入れて Enter で理由が消え、URL が 40001 になる", async ({
  context,
}) => {
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");
  const settings = await backend.open(context, "settings");

  const input = portInput(settings);
  await expect(input).toHaveValue("39217");

  await input.fill("80");
  await settings.getByRole("button", { name: "保存" }).click();
  const error = settings.getByText(PORT_ERROR, { exact: true });
  await expect(error).toBeVisible();
  // 理由は欄の下に出る。
  const [inputBox, errorBox] = await Promise.all([input.boundingBox(), error.boundingBox()]);
  expect(errorBox!.y).toBeGreaterThanOrEqual(inputBox!.y + inputBox!.height - 1);
  await expect(input).toHaveValue("80");
  await expect(valueOf(start, "URL")).toHaveText("http://127.0.0.1:39217/mcp");

  await input.fill("40001");
  await input.press("Enter");
  await expect(settings.getByText(PORT_ERROR, { exact: true })).toBeHidden();
  await expect(input).toHaveValue("40001");
  await expect(valueOf(start, "URL")).toHaveText("http://127.0.0.1:40001/mcp");
});

test("APP-121: 3 つのウィンドウを開いて「トークンを作り直す」を押すと確かめが出て、「キャンセル」では変わらず、「作り直す」で 3 つのトークンとコマンドが同じ新しいトークンになる", async ({
  context,
}) => {
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");
  const connection = await backend.open(context, "connection");
  const settings = await backend.open(context, "settings");

  // 確かめは本体のシートで出す（ブラウザの確かめの問いは出さない）。
  const dialogs: string[] = [];
  for (const page of [start, connection, settings]) {
    page.on("dialog", (dialog) => {
      dialogs.push(dialog.message());
      void dialog.dismiss();
    });
  }
  await expect(settingsToken(settings)).toHaveText(INITIAL_TOKEN);

  backend.regenerateAnswer = false;
  await settings.getByRole("button", { name: "トークンを作り直す" }).click();
  await expect.poll(() => backend.confirmations).toBe(1);
  expect(backend.info().token).toBe(INITIAL_TOKEN);
  await expect(settingsToken(settings)).toHaveText(INITIAL_TOKEN);
  for (const page of [start, connection]) {
    await expect(valueOf(page, "トークン")).toHaveText(INITIAL_TOKEN);
  }
  await expect(settings.locator(".token-error")).toBeHidden();

  backend.regenerateAnswer = true;
  await settings.getByRole("button", { name: "トークンを作り直す" }).click();

  await expect.poll(() => backend.confirmations).toBe(2);
  const newToken = backend.info().token;
  expect(newToken).not.toBe(INITIAL_TOKEN);
  await expect(settingsToken(settings)).toHaveText(newToken);
  for (const page of [start, connection]) {
    await expect(valueOf(page, "トークン")).toHaveText(newToken);
    await expect(valueOf(page, "Claude Code に登録するコマンド")).toHaveText(
      commandOf(39217, newToken),
    );
  }
  expect(dialogs).toEqual([]);
});

test("APP-025: 開始ウィンドウと接続情報のウィンドウを開いてポートを 40001 に変えると、両方の URL・コマンド・状態が 40001 になる", async ({
  context,
}) => {
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");
  const connection = await backend.open(context, "connection");
  const settings = await backend.open(context, "settings");
  await expectConnectionInfo(start, 39217, INITIAL_TOKEN);
  await expectConnectionInfo(connection, 39217, INITIAL_TOKEN);

  await expect(portInput(settings)).toHaveValue("39217");
  await portInput(settings).fill("40001");
  await settings.getByRole("button", { name: "保存" }).click();
  await expect(portInput(settings)).toHaveValue("40001");

  await expectConnectionInfo(start, 40001, INITIAL_TOKEN);
  await expectConnectionInfo(connection, 40001, INITIAL_TOKEN);
});

test("APP-028: ポートの欄で Cmd+A・Cmd+C で値をコピーし Cmd+V で貼り付けられ、接続情報のトークンを選んで Cmd+C でコピーできる", async ({
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const backend = new FakeBackend();
  const settings = await backend.open(context, "settings");
  const input = portInput(settings);
  await expect(input).toHaveValue("39217");

  await input.focus();
  await settings.keyboard.press("ControlOrMeta+a");
  await settings.keyboard.press("ControlOrMeta+c");
  await expect.poll(() => settings.evaluate(() => navigator.clipboard.readText())).toBe("39217");
  await settings.keyboard.press("Backspace");
  await expect(input).toHaveValue("");
  await settings.keyboard.press("ControlOrMeta+v");
  await expect(input).toHaveValue("39217");

  const connection = await backend.open(context, "connection");
  const token = valueOf(connection, "トークン");
  // 人間がトークンの文字を選ぶ（トークンは 1 語なので、2 回押すとトークンだけが選ばれる）。
  await token.dblclick();
  await expect
    .poll(() => connection.evaluate(() => window.getSelection()?.toString()))
    .toBe(INITIAL_TOKEN);
  await connection.keyboard.press("ControlOrMeta+c");
  await expect
    .poll(() => connection.evaluate(() => navigator.clipboard.readText()))
    .toBe(INITIAL_TOKEN);
});

test("APP-029: 文書のウィンドウで あいう と打ち、メニューの「取り消す」で消え「やり直す」で戻る。エージェントの編集は「取り消す」で戻らない", async ({
  page,
}) => {
  await mockIpc(page, {}, { label: "window-1" });
  await page.goto("/e2e/fixtures/document.html?name=a.md&content=");
  await expect(page.locator("#editor")).toHaveAttribute("data-ready", "true");
  const text = () => page.evaluate(() => window.__editor!.text());

  await page.locator(".cm-content").click();
  await page.keyboard.insertText("あいう");
  await expect.poll(text).toBe("あいう");

  await emitEvent(page, "menu-undo", null);
  await expect.poll(text).toBe("");
  await emitEvent(page, "menu-redo", null);
  await expect.poll(text).toBe("あいう");

  // エージェントの編集（エディタの入力ではない出どころの変更）を入れて、「取り消す」を選ぶ。
  await page.evaluate(() => {
    const { ytext } = window.__editor!;
    ytext.doc!.transact(() => ytext.insert(ytext.length, "AGENT"), "agent");
  });
  await expect.poll(text).toBe("あいうAGENT");
  await emitEvent(page, "menu-undo", null);
  // 人間の あいう が消え、エージェントの AGENT は残る。
  await expect.poll(text).toBe("AGENT");
  await emitEvent(page, "menu-undo", null);
  await expect.poll(text).toBe("AGENT");
});

test.describe("文書のウィンドウの枠", () => {
  // 文書のウィンドウの大きさは SPEC で決めていないので、800×600 で確かめる。
  const WIDTH = 800;
  const HEIGHT = 600;
  test.use({ viewport: { width: WIDTH, height: HEIGHT } });

  interface Rect {
    top: number;
    bottom: number;
    left: number;
    right: number;
    height: number;
    width: number;
  }

  /** 文書のウィンドウの枠の部品の位置（fixtures/document-window.html の window.__documentWindow から）。 */
  function layoutRects(page: Page) {
    return page.evaluate(() => {
      const rect = (el: Element): Rect => {
        const r = el.getBoundingClientRect();
        return {
          top: r.top,
          bottom: r.bottom,
          left: r.left,
          right: r.right,
          height: r.height,
          width: r.width,
        };
      };
      const layout = window.__documentWindow!.layout;
      return {
        tabBar: rect(layout.tabBar),
        banners: rect(layout.banners),
        bannerItems: Array.from(layout.banners.children).map(rect),
        editor: rect(layout.editor),
        cmEditor: rect(document.querySelector(".cm-editor")!),
        side: rect(layout.side),
        sideVisible: layout.side.checkVisibility(),
        statusBar: rect(layout.statusBar),
        statusBarVisible: layout.statusBar.checkVisibility(),
        scrollHeight: document.documentElement.scrollHeight,
        scrollWidth: document.documentElement.scrollWidth,
      };
    });
  }

  async function openFixture(page: Page): Promise<void> {
    const canonical = new FakeCanonical("一\n二\n");
    await canonical.attach(page, "window-1");
    await page.goto("/e2e/fixtures/document-window.html");
    await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
    await expect(page.locator(".cm-content")).toContainText("一");
  }

  test("APP-049: 帯のない文書のウィンドウ（本番の入口）では、エディタがタブの列（36px）の直下から下端の欄（24px）の上までを横いっぱいに使う", async ({
    page,
  }) => {
    const canonical = new FakeCanonical("一\n二\n");
    await canonical.attach(page, "window-1");
    await page.goto("/");
    await expect(page.locator(".cm-content")).toContainText("一");

    const editor = await page.locator(".cm-editor").boundingBox();
    expect(editor).not.toBeNull();
    // 上端の 36px はタブの列（tablist と、その下の境の線）。
    const tabBar = await page.getByRole("tablist").boundingBox();
    expect(tabBar!.y).toBe(0);
    expect(tabBar!.height).toBeGreaterThanOrEqual(35);
    expect(tabBar!.height).toBeLessThanOrEqual(36);
    expect(editor!.y).toBe(36);
    expect(editor!.x).toBe(0);
    // 右の欄は出ていない（エディタが右端まで届く）。
    expect(editor!.x + editor!.width).toBe(WIDTH);
    // 最下段の 24px は下端の欄。
    expect(editor!.y + editor!.height).toBe(HEIGHT - 24);
    const scroll = await page.evaluate(() => ({
      height: document.documentElement.scrollHeight,
      width: document.documentElement.scrollWidth,
    }));
    expect(scroll).toEqual({ height: HEIGHT, width: WIDTH });
  });

  test("APP-049: 帯のない文書のウィンドウでは、上端に高さ 36px のタブの列があり、エディタがその直下から始まり、右の欄は出ず、最下段に高さ 24px の下端の欄がある", async ({
    page,
  }) => {
    await openFixture(page);
    const r = await layoutRects(page);

    expect(r.tabBar.top).toBe(0);
    expect(r.tabBar.height).toBe(36);
    expect(r.tabBar.width).toBe(WIDTH);
    expect(r.banners.height).toBe(0);
    expect(r.editor.top).toBe(36);
    expect(r.cmEditor.top).toBe(36);
    expect(r.sideVisible).toBe(false);
    expect(r.editor.right).toBe(WIDTH);
    expect(r.statusBarVisible).toBe(true);
    expect(r.statusBar.height).toBe(24);
    expect(r.statusBar.bottom).toBe(HEIGHT);
    expect(r.statusBar.left).toBe(0);
    expect(r.statusBar.right).toBe(WIDTH);
    expect(r.editor.bottom).toBe(r.statusBar.top);
    expect({ height: r.scrollHeight, width: r.scrollWidth }).toEqual({
      height: HEIGHT,
      width: WIDTH,
    });
  });

  test("APP-049: 帯を 2 つ出すと、2 つの帯がタブの列とエディタの間に縦に並び、エディタはその下から始まる", async ({
    page,
  }) => {
    await openFixture(page);
    await page.evaluate(() => {
      const layout = window.__documentWindow!.layout;
      layout.showBanner("e2e-first", "一つ目の帯");
      layout.showBanner("e2e-second", "二つ目の帯");
    });
    await expect(page.getByText("一つ目の帯")).toBeVisible();
    await expect(page.getByText("二つ目の帯")).toBeVisible();

    const first = await page.getByText("一つ目の帯").boundingBox();
    const second = await page.getByText("二つ目の帯").boundingBox();
    expect(first).not.toBeNull();
    expect(second).not.toBeNull();
    // 縦に並ぶ（1 つ目の下に 2 つ目）。
    expect(second!.y).toBeGreaterThanOrEqual(first!.y + first!.height);

    const r = await layoutRects(page);
    expect(r.bannerItems).toHaveLength(2);
    expect(r.banners.top).toBe(36);
    expect(r.bannerItems[0].top).toBe(36);
    expect(r.bannerItems[1].top).toBeGreaterThanOrEqual(r.bannerItems[0].bottom);
    // エディタは帯の下から始まる。
    expect(r.editor.top).toBeGreaterThanOrEqual(r.bannerItems[1].bottom);
    expect(r.editor.top).toBe(r.banners.bottom);
    expect(r.cmEditor.top).toBe(r.editor.top);
    // 右の欄は出ず、下端の欄は 24px のまま最下段にある。
    expect(r.sideVisible).toBe(false);
    expect(r.statusBar.height).toBe(24);
    expect(r.statusBar.bottom).toBe(HEIGHT);
    expect(r.editor.bottom).toBe(r.statusBar.top);
  });
});

test("APP-063: 開始ウィンドウと接続情報のウィンドウに「イベントの流れ（SSE）」の行がコマンドの行の下に「コピー」付きで出て、ポート・トークンを変えると値が変わり、状態はその下に出る", async ({
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const backend = new FakeBackend();
  const start = await backend.open(context, "main");
  const connection = await backend.open(context, "connection");
  const settings = await backend.open(context, "settings");
  const heading = "イベントの流れ（SSE）";

  for (const page of [start, connection]) {
    await expect(valueOf(page, heading)).toHaveText(eventsCommandOf(39217, INITIAL_TOKEN));
    await expect(copyButton(page, heading)).toHaveText("コピー");
    const command = await row(page, "Claude Code に登録するコマンド").boundingBox();
    const events = await row(page, heading).boundingBox();
    expect(events!.y).toBeGreaterThanOrEqual(command!.y + command!.height - 1);
    const status = await page.getByRole("status").boundingBox();
    expect(status!.y).toBeGreaterThanOrEqual(events!.y + events!.height - 1);
  }

  await copyButton(start, heading).click();
  await expect
    .poll(() => start.evaluate(() => navigator.clipboard.readText()))
    .toBe(
      `curl -N -H "Authorization: Bearer ${INITIAL_TOKEN}" http://127.0.0.1:39217/events | grep --line-buffered "^data: "`,
    );

  await portInput(settings).fill("40001");
  await settings.getByRole("button", { name: "保存" }).click();
  for (const page of [start, connection]) {
    await expect(valueOf(page, heading)).toHaveText(eventsCommandOf(40001, INITIAL_TOKEN));
  }

  await settings.getByRole("button", { name: "トークンを作り直す" }).click();
  await expect.poll(() => backend.info().token).not.toBe(INITIAL_TOKEN);
  const newToken = backend.info().token;
  for (const page of [start, connection]) {
    await expect(valueOf(page, heading)).toHaveText(eventsCommandOf(40001, newToken));
  }
});
