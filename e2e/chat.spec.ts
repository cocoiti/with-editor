import { type BrowserContext, expect, type Locator, type Page, test } from "@playwright/test";
import { type FakeFile, FakeTabs } from "./support/fake-tabs";
import { emitEvent } from "./support/mock-ipc";
import { agentColor, resetAgentColors } from "./support/fake-agent-colors";

// 本体の色の割り当ては起動ごと。テストごとに起動し直したことにする。
test.beforeEach(() => resetAgentColors());

// 模した本体が応答のあとに投げる送り（chat-message-added）を、テストの終わりにすべて待つ（ページを閉じる前に届け切る）。
const fakeChats: FakeChat[] = [];
test.afterEach(async () => {
  await Promise.all(fakeChats.splice(0).map((chat) => chat.settle()));
});

// チャットの欄（docs/spec/chat.md の「チャットの欄」）の画面の受け入れテスト。
// 画面を Vite で起動し（入口は本番と同じ `/`、文書のウィンドウのラベル `window-1`。タブは e2e/support/fake-tabs.ts で
// 模す）、本体（チャットの履歴・送信・接続の数・欄の設定）は Node の側の FakeChat で模す。FakeChat は SPEC の振る舞いを
// まね、履歴にメッセージが入ったら `chat-message-added`、受け取り済みになったら `chat-message-received`、イベントの流れの
// 接続の数が変わったら `chat-connections-changed`、MCP のセッションが始まった・終わったら `agent-session-started`・
// `agent-session-ended` を、開いている文書のウィンドウ（ページ）に送る。
//
// 次のように読み替える。
// - 「エージェントが read_chat_messages を呼ぶ」「post_chat_message で書く」: 本体がそのときに画面に送る通知
//   （受け取り済み・メッセージが入った）を FakeChat から送る。本体がそれを知らせることは
//   crates/with-editor-core/tests/acceptance/chat.rs で確かめる
// - 「ローカルの時刻」: ブラウザの時間帯を Asia/Tokyo にし、本体の時刻（sentAt・receivedAt）を +09:00 で渡す
// - 「0.5 秒以内」: ページの時計を差し替えて止め、知らせてから 0.5 秒だけ進めて、そのあとの表示を確かめる
// - メニューの「表示」の「チャット」（Ctrl+Cmd+I）: 本体が前にある文書のウィンドウに送る `menu-chat`。「取り消す」
//   「やり直す」は `menu-undo`・`menu-redo`
// - 別の文書のウィンドウ: 同じ FakeChat につないだ別のページ
// - IME の変換中の Enter: `isComposing` の付いた keydown を送る（実際の日本語の IME は docs/manual-tests/chat.md）
// メニューの項目を押せるか・Ctrl+Cmd+I・Cmd+W・Cmd+O・ウィンドウの記録は docs/manual-tests/chat.md と
// docs/manual-tests/app.md・src-tauri/tests/webdriver.rs（CHAT-018）で確かめる。

test.use({ viewport: { width: 1200, height: 800 }, timezoneId: "Asia/Tokyo" });

type Author = { kind: "human" } | { kind: "agent"; name: string };

interface OpenDocument {
  documentId: string;
  path: string;
  name: string;
  lineCount: number;
  kind: "text" | "table";
  unsaved: boolean;
}

interface ChatMessage {
  messageId: string;
  author: Author;
  text: string;
  sentAt: string;
  openDocuments: OpenDocument[] | null;
  focusedDocumentId: string | null;
  selection: ChatSelection | null;
  receivedAt: string | null;
}

interface ChatSelection {
  startLine: number;
  startColumn: number;
  endLine: number;
  endColumn: number;
  text: string | null;
}

const MAX_HISTORY = 1000;
const NO_AGENT = "エージェントが接続していません。";

/** 開いている文書（名前から作る。ID は左から doc-1…）。 */
function documents(...names: string[]): OpenDocument[] {
  return names.map((name, i) => ({
    documentId: `doc-${i + 1}`,
    path: `/Users/u/${name}`,
    name,
    lineCount: 1,
    kind: "text",
    unsaved: false,
  }));
}

/** チャットの本体を模したもの。ページをまたいで 1 つの状態を持つ。 */
class FakeChat {
  private history: ChatMessage[] = [];
  private nextId = 1;
  private readonly pages: Page[] = [];
  /** 応答のあとに送る途中のイベント。 */
  private readonly pending = new Set<Promise<void>>();
  /** 送る入口（chat_send）に届いた文。 */
  readonly sent: string[] = [];
  /** 「エージェントに知らせる」の入口（chat_notify）に届いた文書と範囲。 */
  readonly notified: { documentId: string; selection: ChatSelection | null }[] = [];
  /** 本体が受け取った時刻（人のメッセージの sentAt）。 */
  now = "2026-11-29T10:15:30+09:00";
  /** 人が送ったときの手がかり（開いている文書と、人が選んでいる文書）。 */
  open: OpenDocument[] = [];
  focused: string | null = null;
  sessions = 0;
  connections = 0;
  /** 設定ファイルの `chatPanelOpen`・`chatPanelWidth`（新しい文書のウィンドウの欄に当てる値）。 */
  panel = { open: false, width: 360 };
  /** null でないとき、送る入口はこの説明の文で失敗する。 */
  sendError: string | null = null;

  /** 履歴に `messages` があるところから始める。 */
  seed(messages: { author: Author; text: string; sentAt?: string }[]): ChatMessage[] {
    return messages.map((m) => this.push(this.make(m.author, m.text, m.sentAt ?? this.now)));
  }

  messages(): ChatMessage[] {
    return [...this.history];
  }

  /**
   * 文書のウィンドウ（タブ `files`）を開き、チャットの欄を出す（隠れていればメニューの「チャット」）。送る欄が
   * 出るまで待つ。
   */
  async openWindow(
    context: BrowserContext,
    setup?: (page: Page) => Promise<void>,
    files: FakeFile[] = [{ name: "a.md", content: "エー\n" }],
  ): Promise<Page> {
    const page = await context.newPage();
    await setup?.(page);
    await page.exposeFunction("__fakeChat", (cmd: string, args: unknown) => this.handle(cmd, args));
    await page.addInitScript(() => {
      const w = window as unknown as Record<string, unknown>;
      w.__callChat = async (cmd: string, args: unknown) => {
        const result = (await (
          w.__fakeChat as (c: string, a: unknown) => Promise<{ value?: unknown; error?: string }>
        )(cmd, args)) as { value?: unknown; error?: string };
        // Tauri と同じく、失敗は文字列で投げる。
        if (result.error !== undefined) throw result.error;
        return result.value;
      };
    });
    const call = (cmd: string) =>
      new Function(
        `return (args) => window.__callChat(${JSON.stringify(cmd)}, args === undefined ? null : args)`,
      )();
    const tabs = new FakeTabs(files);
    await tabs.attach(page, {
      chat_send: call("chat_send"),
      chat_notify: call("chat_notify"),
      chat_messages: call("chat_messages"),
      chat_presence: call("chat_presence"),
      chat_panel_settings: call("chat_panel_settings"),
      chat_set_panel_settings: call("chat_set_panel_settings"),
    });
    await page.goto("/");
    await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
    this.pages.push(page);
    page.on("close", () => this.pages.splice(this.pages.indexOf(page), 1));
    if (!(await panel(page).isVisible())) await emitEvent(page, "menu-chat", null);
    await expect(input(page)).toBeVisible();
    return page;
  }

  /** エージェント `name` が post_chat_message で `text` を書いた。 */
  async postAgent(name: string, text: string, sentAt = this.now): Promise<ChatMessage> {
    const message = this.push(this.make({ kind: "agent", name }, text, sentAt));
    await this.broadcast("chat-message-added", message);
    return message;
  }

  /** エージェントが人のメッセージ `messageId` を受け取った（read_chat_messages・/events）。 */
  async receive(messageId: string, receivedAt: string): Promise<void> {
    const message = this.history.find((m) => m.messageId === messageId);
    if (!message) throw new Error(`メッセージ ${messageId} はない`);
    message.receivedAt = receivedAt;
    await this.broadcast("chat-message-received", { messageId, receivedAt });
  }

  /** イベントの流れの接続の数が変わった。 */
  async setConnections(count: number): Promise<void> {
    this.connections = count;
    await this.broadcast("chat-connections-changed", { count });
  }

  /** MCP のセッションが始まった。 */
  async startSession(sessionId: string, name: string): Promise<void> {
    this.sessions += 1;
    await this.broadcast("agent-session-started", {
      sessionId,
      name,
      color: agentColor(name),
      startedAt: "2026-11-29T01:00:00.000Z",
    });
  }

  private make(author: Author, text: string, sentAt: string): ChatMessage {
    const human = author.kind === "human";
    return {
      messageId: `msg-${this.nextId++}`,
      author,
      text,
      sentAt,
      openDocuments: human ? [...this.open] : null,
      focusedDocumentId: human ? this.focused : null,
      selection: null,
      receivedAt: null,
    };
  }

  /** 履歴に足し、1000 件を超えたら古いものから捨てる。 */
  private push(message: ChatMessage): ChatMessage {
    this.history.push(message);
    while (this.history.length > MAX_HISTORY) this.history.shift();
    return message;
  }

  constructor() {
    fakeChats.push(this);
  }

  /** 応答のあとに送る途中のイベントがすべて届くのを待つ。 */
  async settle(): Promise<void> {
    while (this.pending.size > 0) await Promise.all([...this.pending]);
  }

  /** 本体は、送る入口の応答とは別にイベントを届ける。応答を返したあとに送り、settle で待てるように控える。 */
  private broadcastAfterReply(event: string, payload: unknown): void {
    const sending = new Promise<void>((resolve) => setTimeout(resolve, 0))
      .then(() => this.broadcast(event, payload))
      .finally(() => this.pending.delete(sending));
    this.pending.add(sending);
  }

  private async broadcast(event: string, payload: unknown): Promise<void> {
    await Promise.all(this.pages.map((page) => emitEvent(page, event, payload)));
  }

  private async handle(cmd: string, args: unknown): Promise<{ value?: unknown; error?: string }> {
    const a = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      case "chat_send": {
        const raw = String(a.text);
        this.sent.push(raw);
        if (this.sendError !== null) return { error: this.sendError };
        const text = raw.replace(/\r\n/g, "\n").trim();
        if (text === "") return { error: "text は空でない文字列で指定してください。" };
        const n = [...text].length;
        if (n > 10000) return { error: `text は 10000 文字までにしてください（${n} 文字）。` };
        const message = this.push(this.make({ kind: "human" }, text, this.now));
        // 本体は、履歴に入ったことをすべてのウィンドウにも知らせる（送る入口の応答とは別に届く）。
        this.broadcastAfterReply("chat-message-added", message);
        return { value: message };
      }
      case "chat_notify": {
        const documentId = String(a.documentId);
        const selection = (a.selection ?? null) as ChatSelection | null;
        this.notified.push({ documentId, selection });
        if (this.sendError !== null) return { error: this.sendError };
        const message = this.push({
          ...this.make({ kind: "human" }, "", this.now),
          focusedDocumentId: documentId,
          selection,
        });
        this.broadcastAfterReply("chat-message-added", message);
        return { value: message };
      }
      case "chat_messages":
        return { value: this.messages() };
      case "chat_presence":
        return { value: { sessions: this.sessions, connections: this.connections } };
      case "chat_panel_settings":
        return { value: { ...this.panel } };
      case "chat_set_panel_settings":
        this.panel = { open: Boolean(a.open), width: Number(a.width) };
        return { value: null };
      default:
        return { error: `模していないコマンド: ${cmd}` };
    }
  }
}

/** 文書のウィンドウの右端のチャットの欄。 */
const panel = (page: Page): Locator => page.getByRole("complementary", { name: "チャット" });
const log = (page: Page): Locator => panel(page).getByRole("log", { name: "チャットの履歴" });
const input = (page: Page): Locator =>
  panel(page).getByRole("textbox", { name: "メッセージ", exact: true });
const sendButton = (page: Page): Locator => panel(page).getByRole("button", { name: "送信" });
const banner = (page: Page): Locator =>
  panel(page).getByRole("status").filter({ hasText: NO_AGENT });
const newMessages = (page: Page): Locator =>
  panel(page).getByRole("button", { name: "新しいメッセージ ↓" });
const editor = (page: Page): Locator => page.locator(".cm-content");

/** 履歴の一番下が `parts` をこの順に含み、最後の `parts` で終わる。 */
async function expectLast(page: Page, parts: string[]): Promise<void> {
  const pattern = parts.map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("[\\s\\S]*");
  await expect(log(page)).toHaveText(new RegExp(`${pattern}\\s*$`));
}

/** 時計を差し替えて止める（「0.5 秒以内」を実時間で待たずに確かめる）。 */
const CLOCK_START = new Date("2026-11-29T00:00:00Z");
const PAUSE_AT = new Date("2026-11-29T00:10:00Z");
function installClock(page: Page): Promise<void> {
  return page.clock.install({ time: CLOCK_START });
}

/** 履歴を縦にスクロールする要素（履歴そのもの、なければスクロールできるいちばん近い祖先）。 */
async function scroller<T>(page: Page, fn: (el: HTMLElement) => T): Promise<T> {
  return log(page).evaluate((start, source) => {
    let el: HTMLElement | null = start as HTMLElement;
    while (el) {
      const overflow = getComputedStyle(el).overflowY;
      if ((overflow === "auto" || overflow === "scroll") && el.scrollHeight > el.clientHeight) {
        break;
      }
      el = el.parentElement;
    }
    return (new Function(`return (${source})`)() as (el: HTMLElement) => T)(
      el ?? (start as HTMLElement),
    );
  }, fn.toString());
}

const atBottom = (page: Page) =>
  scroller(page, (el) => el.scrollHeight - el.scrollTop - el.clientHeight <= 1);
const scrollTop = (page: Page) => scroller(page, (el) => el.scrollTop);

/** 色が赤（macOS の system red に近い）か。 */
function isRed(color: string): boolean {
  const m = color.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/);
  if (!m) return false;
  const [r, g, b] = [m[1], m[2], m[3]].map(Number);
  return r >= 200 && g <= 110 && b <= 110;
}

test("CHAT-032: メニューの「チャット」で右端に見出し チャット の欄が出て送る欄にフォーカスがあり、もう一度で隠れてエディタに戻る。隠すボタンでも隠れる", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);
  await expect(panel(page).getByText("チャット", { exact: true })).toBeVisible();
  await expect(input(page)).toBeFocused();
  // ウィンドウの右端にある。
  const box = (await panel(page).boundingBox())!;
  expect(Math.round(box.x + box.width)).toBe(1200);

  await emitEvent(page, "menu-chat", null);
  await expect(panel(page)).toHaveCount(0);
  await expect
    .poll(() => editor(page).evaluate((el) => el.contains(document.activeElement)))
    .toBe(true);

  await emitEvent(page, "menu-chat", null);
  await expect(input(page)).toBeFocused();
  await panel(page).getByRole("button", { name: "チャットを隠す" }).click();
  await expect(panel(page)).toHaveCount(0);
});

test("CHAT-033: 欄の幅は 360px で、境目は separator。左に 60px ドラッグで 420px、端の 640px・280px で止まり、隠して出し直すと隠す前の幅", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);
  const separator = panel(page).getByRole("separator");
  const width = async () => Math.round((await panel(page).boundingBox())!.width);
  expect(await width()).toBe(360);
  await expect(separator).toHaveAttribute("aria-orientation", "vertical");
  await expect(separator).toHaveAttribute("aria-valuenow", "360");
  await expect(separator).toHaveAttribute("aria-valuemin", "280");
  await expect(separator).toHaveAttribute("aria-valuemax", "640");

  const drag = async (dx: number) => {
    const box = (await separator.boundingBox())!;
    const x = box.x + box.width / 2;
    const y = box.y + box.height / 2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y, { steps: 4 });
    await page.mouse.up();
  };
  await drag(-60);
  expect(await width()).toBe(420);
  await drag(-400);
  expect(await width()).toBe(640);
  await drag(600);
  expect(await width()).toBe(280);
  await expect.poll(() => chat.panel).toEqual({ open: true, width: 280 });

  await emitEvent(page, "menu-chat", null);
  await emitEvent(page, "menu-chat", null);
  await expect(input(page)).toBeVisible();
  expect(await width()).toBe(280);
});

test("CHAT-018: 直して を Enter で送ると欄が空になりフォーカスが残り、履歴の一番下に あなた・時刻・直して・未受け取り が出て、受け取ると 0.5 秒以内に 受け取り済み HH:MM になる", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.seed([{ author: { kind: "agent", name: "claude-code" }, text: "前の返事" }]);
  chat.now = "2026-11-29T10:15:30+09:00";
  const page = await chat.openWindow(context, installClock);
  await page.clock.pauseAt(PAUSE_AT);

  await input(page).fill("直して");
  await input(page).press("Enter");

  await expect(input(page)).toHaveValue("");
  await expect(input(page)).toBeFocused();
  expect(chat.sent).toEqual(["直して"]);
  await expectLast(page, ["あなた", "10:15", "直して", "未受け取り", "開いていた文書: なし"]);
  // 送る入口の応答と、本体からの通知の両方が届いても 1 件だけ。
  await page.clock.runFor(500);
  await expect(log(page).getByText("直して", { exact: true })).toHaveCount(1);

  const [mine] = chat.messages().filter((m) => m.text === "直して");
  await chat.receive(mine.messageId, "2026-11-29T10:16:00+09:00");
  // 受け取りの表示はタイマーを使わず、通知を受けたその場で書き換わる（0.5 秒以内は作りで成り立つ）。
  // 待ちは IPC の往復の分だけ実時間でかかるので、既定のタイムアウトで条件を待つ。
  await page.clock.runFor(500);
  await expect(log(page).getByText("受け取り済み 10:16", { exact: true })).toBeVisible();
  await expect(log(page).getByText("未受け取り", { exact: true })).toHaveCount(0);
});

test("CHAT-019: Shift+Enter は改行を入れ、空白と改行だけのときは「送信」が押せず Enter・Cmd+Enter でも送られない。見て は Cmd+Enter で送られる", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);

  await input(page).fill("直して");
  await input(page).press("Shift+Enter");
  await expect(input(page)).toHaveValue("直して\n");
  expect(chat.sent).toEqual([]);

  await input(page).fill("  \n ");
  await expect(sendButton(page)).toBeDisabled();
  await input(page).press("Enter");
  await input(page).press("Meta+Enter");
  await expect(input(page)).toHaveValue("  \n ");
  expect(chat.sent).toEqual([]);
  await expect(log(page).getByText("あなた", { exact: true })).toHaveCount(0);

  await input(page).fill("見て");
  await expect(sendButton(page)).toBeEnabled();
  await input(page).press("Meta+Enter");
  await expect(input(page)).toHaveValue("");
  expect(chat.sent).toEqual(["見て"]);
  await expectLast(page, ["あなた", "見て", "未受け取り", "開いていた文書: なし"]);
});

test("CHAT-020: IME の変換中の Enter では送られず欄に文字が残り、続けて押した Enter で送られる", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);

  await input(page).focus();
  await input(page).evaluate((el) => {
    el.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true, data: "" }));
  });
  await input(page).fill("直して");
  const prevented = await input(page).evaluate((el) => {
    const event = new KeyboardEvent("keydown", {
      key: "Enter",
      code: "Enter",
      keyCode: 229,
      isComposing: true,
      bubbles: true,
      cancelable: true,
    });
    el.dispatchEvent(event);
    el.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: "直して" }));
    return event.defaultPrevented;
  });
  expect(prevented, "変換中の Enter は既定の動き（確定）を止めない").toBe(false);
  await expect(input(page)).toHaveValue("直して");
  expect(chat.sent).toEqual([]);

  await input(page).press("Enter");
  await expect(input(page)).toHaveValue("");
  expect(chat.sent).toEqual(["直して"]);
  await expectLast(page, ["あなた", "直して", "未受け取り", "開いていた文書: なし"]);
});

test("CHAT-021: 9 時 5 分に claude-code が 直しました を書くと 0.5 秒以内に claude-code・09:05・直しました が出て、受け取りと手がかりの行は出ず、時刻のツールチップは YYYY/MM/DD HH:MM:SS", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context, installClock);
  await page.clock.pauseAt(PAUSE_AT);

  await chat.postAgent("claude-code", "直しました", "2026-11-29T09:05:00+09:00");
  await page.clock.runFor(500);

  await expectLast(page, ["claude-code", "09:05", "直しました"]);
  await expect(log(page)).not.toContainText("受け取り");
  await expect(log(page)).not.toContainText("開いていた文書");
  const time = log(page).getByText("09:05", { exact: true });
  const tooltip = await time.evaluate((el) => el.closest("[title]")?.getAttribute("title") ?? null);
  expect(tooltip).toBe("2026/11/29 09:05:00");
  await expect(log(page).getByText("claude-code", { exact: true })).toHaveCSS(
    "font-weight",
    /^(bold|[6-9]00)$/,
  );
});

test("CHAT-035: A の欄から 見て を送ると、A と B の両方の欄に 見て と手がかりが出て、受け取り済み・エージェントの返事も両方に出る。B の送る欄は空のまま", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.open = documents("a.md", "b.md", "c.md");
  chat.focused = "doc-2";
  const a = await chat.openWindow(context, undefined, [
    { name: "a.md", content: "エー\n" },
    { name: "b.md", content: "ビー\n" },
  ]);
  const b = await chat.openWindow(context, undefined, [{ name: "c.md", content: "シー\n" }]);

  await input(a).fill("見て");
  await input(a).press("Enter");

  for (const page of [a, b]) {
    await expectLast(page, [
      "あなた",
      "見て",
      "未受け取り",
      "開いていた文書: a.md、b.md、c.md（選んでいた文書: b.md）",
    ]);
  }
  expect(chat.messages().at(-1)?.focusedDocumentId).toBe("doc-2");

  const [mine] = chat.messages().filter((m) => m.text === "見て");
  await chat.receive(mine.messageId, "2026-11-29T10:16:00+09:00");
  await chat.postAgent("claude-code", "直しました");
  for (const page of [a, b]) {
    await expect(log(page).getByText("受け取り済み 10:16", { exact: true })).toBeVisible();
    await expectLast(page, ["claude-code", "直しました"]);
  }
  await expect(input(b)).toHaveValue("");
});

test("CHAT-023: 5 つ開いていると 開いていた文書: a.md、b.md、c.md ほか 2 件（選んでいた文書: e.md）、開いていないと 開いていた文書: なし、1 件もないと案内が出る", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);

  // 履歴の中央に案内が出る。
  const guide = page.getByText(/^エージェントに頼みたいことを送ると、/);
  await expect(guide).toBeVisible();
  const area = (await log(page).boundingBox())!;
  const shown = (await guide.boundingBox())!;
  const center = { x: shown.x + shown.width / 2, y: shown.y + shown.height / 2 };
  expect(center.x).toBeGreaterThan(area.x);
  expect(center.x).toBeLessThan(area.x + area.width);
  expect(center.y).toBeGreaterThan(area.y);
  expect(center.y).toBeLessThan(area.y + area.height);

  await input(page).fill("何もない");
  await input(page).press("Enter");
  await expectLast(page, ["あなた", "何もない", "未受け取り", "開いていた文書: なし"]);
  await expect(guide).toBeHidden();

  chat.open = documents("a.md", "b.md", "c.md", "d.md", "e.md");
  chat.focused = "doc-5";
  await input(page).fill("五つ");
  await input(page).press("Enter");
  await expectLast(page, [
    "あなた",
    "五つ",
    "未受け取り",
    "開いていた文書: a.md、b.md、c.md ほか 2 件（選んでいた文書: e.md）",
  ]);
});

test("CHAT-024: セッションも接続もないと帯が出て、/events につなぐと 0.5 秒以内に消え、切ると 0.5 秒以内に出る。セッションを初期化したときも 0.5 秒以内に消える", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context, installClock);
  await page.clock.pauseAt(PAUSE_AT);

  await expect(banner(page)).toBeVisible();
  await expect(banner(page)).toHaveText(
    "エージェントが接続していません。送ったメッセージは、エージェントが読みに来るまで「未受け取り」のまま残ります。",
  );

  // 帯の出し入れはタイマーを使わず、通知を受けたその場で変わる（0.5 秒以内は作りで成り立つ）。
  // 待ちは IPC の往復の分だけ実時間でかかるので、既定のタイムアウトで条件を待つ。
  await chat.setConnections(1);
  await page.clock.runFor(500);
  await expect(banner(page)).toHaveCount(0);

  await chat.setConnections(0);
  await page.clock.runFor(500);
  await expect(banner(page)).toBeVisible();

  await chat.startSession("s1", "claude-code");
  await page.clock.runFor(500);
  await expect(banner(page)).toHaveCount(0);
});

test("CHAT-025: 上にスクロールしている間にエージェントのメッセージが来ても位置は変わらず「新しいメッセージ ↓」が出て、押すと一番下に移り消える。一番下にいるときは一番下までスクロールしボタンは出ない", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.seed(
    Array.from({ length: 40 }, (_, i) => ({
      author: { kind: "agent", name: "claude-code" } as Author,
      text: `返事 ${i + 1}\n二行目`,
    })),
  );
  const page = await chat.openWindow(context);
  await expect(log(page).getByText(/返事 40/)).toBeVisible();
  await expect.poll(() => atBottom(page)).toBe(true);
  await expect(newMessages(page)).toHaveCount(0);

  await scroller(page, (el) => {
    el.scrollTop = 0;
    el.dispatchEvent(new Event("scroll"));
  });
  await expect.poll(() => scrollTop(page)).toBe(0);

  await chat.postAgent("claude-code", "上にいる間の返事");
  await expect(log(page).getByText("上にいる間の返事")).toHaveCount(1);
  await expect(newMessages(page)).toBeVisible();
  expect(await scrollTop(page)).toBe(0);

  await newMessages(page).click();
  await expect.poll(() => atBottom(page)).toBe(true);
  await expect(newMessages(page)).toHaveCount(0);

  await chat.postAgent("claude-code", "下にいる間の返事");
  await expect(log(page).getByText("下にいる間の返事")).toBeVisible();
  await expect.poll(() => atBottom(page)).toBe(true);
  await expect(newMessages(page)).toHaveCount(0);
});

test("CHAT-026: 9000 文字では数が出ず、9001 文字で 9001 / 10000 が出て送れる。10001 文字では 10001 / 10000 が赤で出て送れない", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);
  const counter = (n: number) => page.getByText(`${n} / 10000`, { exact: true });

  await input(page).fill("あ".repeat(9000));
  await expect(page.getByText(/^\d+ \/ 10000$/)).toHaveCount(0);
  await expect(sendButton(page)).toBeEnabled();

  await input(page).fill("あ".repeat(9001));
  await expect(counter(9001)).toBeVisible();
  await expect(sendButton(page)).toBeEnabled();
  // 欄の右下に出る。
  const field = (await input(page).boundingBox())!;
  const shown = (await counter(9001).boundingBox())!;
  expect(shown.x + shown.width / 2).toBeGreaterThan(field.x + field.width / 2);
  expect(shown.y + shown.height / 2).toBeGreaterThan(field.y);

  await input(page).fill("");
  await input(page).focus();
  await page.evaluate((text) => {
    const data = new DataTransfer();
    data.setData("text/plain", text);
    const el = document.activeElement as HTMLTextAreaElement;
    const event = new ClipboardEvent("paste", {
      clipboardData: data,
      bubbles: true,
      cancelable: true,
    });
    if (el.dispatchEvent(event)) {
      // 画面が貼り付けを自分で扱わないときは、ブラウザと同じく文字を入れる。
      document.execCommand("insertText", false, text);
    }
  }, "あ".repeat(10001));
  await expect(input(page)).toHaveValue("あ".repeat(10001));
  await expect(counter(10001)).toBeVisible();
  expect(isRed(await counter(10001).evaluate((el) => getComputedStyle(el).color))).toBe(true);
  await expect(sendButton(page)).toBeDisabled();
  await input(page).press("Enter");
  await expect(input(page)).toHaveValue("あ".repeat(10001));
  expect(chat.sent).toEqual([]);

  await input(page).fill("あ".repeat(9001));
  await sendButton(page).click();
  await expect(input(page)).toHaveValue("");
  expect(chat.sent).toEqual(["あ".repeat(9001)]);
});

test("CHAT-027: 本体がエラーを返すと欄の内容が残り、赤で 送れませんでした: {説明} が出て履歴に足されず、1 文字打つと消える", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.sendError = "メッセージを受け付けられません。";
  const page = await chat.openWindow(context);

  await input(page).fill("直して");
  await input(page).press("Enter");

  const error = page.getByText("送れませんでした: メッセージを受け付けられません。", {
    exact: true,
  });
  await expect(error).toBeVisible();
  expect(isRed(await error.evaluate((el) => getComputedStyle(el).color))).toBe(true);
  await expect(input(page)).toHaveValue("直して");
  await expect(log(page).getByText("直して", { exact: true })).toHaveCount(0);
  // 欄の下に出る。
  const field = (await input(page).boundingBox())!;
  expect((await error.boundingBox())!.y).toBeGreaterThanOrEqual(field.y + field.height - 1);

  await input(page).press("End");
  await page.keyboard.type("!");
  await expect(error).toHaveCount(0);
  await expect(input(page)).toHaveValue("直して!");
});

test("CHAT-036: 打ちかけ と入れて欄を隠して出し直すと、履歴がそのまま出て送る欄に 打ちかけ が残り、タブは閉じない。別のウィンドウの送る欄には出ない", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.seed([
    { author: { kind: "human" }, text: "直して" },
    { author: { kind: "agent", name: "claude-code" }, text: "直しました" },
  ]);
  const first = await chat.openWindow(context);
  await expect(log(first).getByText("直しました", { exact: true })).toBeVisible();
  await input(first).fill("打ちかけ");

  await emitEvent(first, "menu-chat", null);
  await expect(panel(first)).toHaveCount(0);
  await expect(first.getByRole("tablist").first().getByRole("tab")).toHaveCount(1);
  await emitEvent(first, "menu-chat", null);
  await expect(input(first)).toHaveValue("打ちかけ");
  await expect(log(first).getByText("直して", { exact: true })).toBeVisible();
  await expectLast(first, ["claude-code", "直しました"]);

  const second = await chat.openWindow(context);
  await expect(input(second)).toHaveValue("");
});

test("CHAT-037: 右の欄とチャットの欄は同時に出せ、エディタは 2 つの欄の左に出る", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);
  await emitEvent(page, "menu-agent-edits", null);
  const side = page.getByRole("tablist", { name: "右の欄" });
  await expect(side).toBeVisible();
  await expect(panel(page)).toBeVisible();
  const editorBox = (await editor(page).boundingBox())!;
  const sideBox = (await side.boundingBox())!;
  const panelBox = (await panel(page).boundingBox())!;
  expect(editorBox.x + editorBox.width).toBeLessThanOrEqual(sideBox.x + 1);
  expect(sideBox.x + sideBox.width).toBeLessThanOrEqual(panelBox.x + 1);
});

test("CHAT-029: 本体の履歴が 1000 件ある状態でもう 1 件入ると、いちばん古いものが消えて 1000 件が出る", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.seed(
    Array.from({ length: MAX_HISTORY }, (_, i) => ({
      author: { kind: "agent", name: "claude-code" } as Author,
      text: `m-${String(i + 1).padStart(4, "0")}`,
    })),
  );
  const page = await chat.openWindow(context);
  const items = log(page).getByText(/^m-\d{4}$/);
  await expect(items).toHaveCount(MAX_HISTORY);

  await chat.postAgent("claude-code", "m-1001");

  await expect(log(page).getByText("m-1001", { exact: true })).toHaveCount(1);
  await expect(log(page).getByText("m-0001", { exact: true })).toHaveCount(0);
  await expect(log(page).getByText("m-0002", { exact: true })).toHaveCount(1);
  await expect(items).toHaveCount(MAX_HISTORY);
});

test("CHAT-031: 履歴は role=log・aria-live=polite・名前 チャットの履歴、送る欄は メッセージ、ボタンは 送信、受け取りの表示は aria-live=off", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);

  await expect(log(page)).toHaveAttribute("aria-live", "polite");
  await expect(input(page)).toBeVisible();
  await expect(sendButton(page)).toBeVisible();

  await input(page).fill("直して");
  await input(page).press("Enter");
  const liveOf = (locator: Locator) =>
    locator.evaluate((el) => el.closest("[aria-live]")?.getAttribute("aria-live") ?? null);
  const pending = log(page).getByText("未受け取り", { exact: true });
  await expect(pending).toBeVisible();
  expect(await liveOf(pending)).toBe("off");

  const [mine] = chat.messages().filter((m) => m.text === "直して");
  await chat.receive(mine.messageId, "2026-11-29T10:16:00+09:00");
  const received = log(page).getByText("受け取り済み 10:16", { exact: true });
  await expect(received).toBeVisible();
  expect(await liveOf(received)).toBe("off");
});

test("APP-145: エディタで あいう、送る欄で かきく と打ち、送る欄で「取り消す」を選ぶと かきく だけが消え、「やり直す」で戻る。エディタで「取り消す」を選ぶと あいう が消える", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context, undefined, [{ name: "a.md", content: "" }]);

  await editor(page).click();
  await page.keyboard.insertText("あいう");
  await expect(editor(page)).toHaveText("あいう");

  await input(page).focus();
  // IME で確定した かきく が 1 度に入る。
  await page.keyboard.insertText("かきく");
  await expect(input(page)).toHaveValue("かきく");

  await emitEvent(page, "menu-undo", null);
  await expect(input(page)).toHaveValue("");
  await expect(editor(page)).toHaveText("あいう");
  await emitEvent(page, "menu-redo", null);
  await expect(input(page)).toHaveValue("かきく");

  await editor(page).click();
  await emitEvent(page, "menu-undo", null);
  await expect(editor(page)).toHaveText("");
  await expect(input(page)).toHaveValue("かきく");
  expect(chat.sent).toEqual([]);
});

test("APP-148: 右の欄とチャットの欄を出したウィンドウで、エディタから F6 を押すたびに 右の欄の tab → チャットの送る欄 → 文字コード → a.md のタブ → エディタ と移り、Shift+F6 で逆に移る", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);
  await emitEvent(page, "menu-agent-edits", null);
  const side = page
    .getByRole("tablist", { name: "右の欄" })
    .getByRole("tab", { name: "エージェントの編集", exact: true });
  await expect(side).toHaveAttribute("aria-selected", "true");
  const encoding = page.getByRole("button", { name: /^文字コード: / });
  const docTab = page.getByRole("tab", { name: "a.md", exact: true });
  const editorFocused = () =>
    editor(page).evaluate(
      (el) => el === document.activeElement || el.contains(document.activeElement),
    );

  await editor(page).click();
  await expect.poll(editorFocused).toBe(true);

  await page.keyboard.press("F6");
  await expect(side).toBeFocused();
  await page.keyboard.press("F6");
  await expect(input(page)).toBeFocused();
  await page.keyboard.press("F6");
  await expect(encoding).toBeFocused();
  await page.keyboard.press("F6");
  await expect(docTab).toBeFocused();
  await page.keyboard.press("F6");
  await expect.poll(editorFocused).toBe(true);

  await page.keyboard.press("Shift+F6");
  await expect(docTab).toBeFocused();
  await page.keyboard.press("Shift+F6");
  await expect(encoding).toBeFocused();
  await page.keyboard.press("Shift+F6");
  await expect(input(page)).toBeFocused();
  await page.keyboard.press("Shift+F6");
  await expect(side).toBeFocused();
  await page.keyboard.press("Shift+F6");
  await expect.poll(editorFocused).toBe(true);
});

// ---- 「エージェントに知らせる」（CHAT-039〜CHAT-041。Cmd+Shift+Enter はネイティブのメニューの項目なので、本体が前にある
// 文書のウィンドウに送る `menu-notify-agent` で模す）----

const NOTE = "一\n古い文\n三\n";

/** エディタで 2 行目の `古い文` を前向きに選ぶ。 */
async function selectFurui(page: Page): Promise<void> {
  await expect(editor(page)).toContainText("古い文");
  await editor(page).click();
  for (let i = 0; i < 4; i++) await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowDown");
  for (let i = 0; i < 3; i++) await page.keyboard.press("Shift+ArrowRight");
}

/** 履歴の一番下が、人の 知らせました: a.md（2 行目を選択）・未受け取り のメッセージ（下の手がかりの行は付いてよい）。 */
async function expectNotifiedLast(page: Page): Promise<void> {
  await expect(log(page)).toHaveText(
    /あなた[\s\S]*知らせました: a\.md（2 行目を選択）[\s\S]*未受け取り(?:(?!あなた|claude)[\s\S])*$/,
  );
}

const domSelection = (page: Page) => page.evaluate(() => window.getSelection()?.toString() ?? "");

test("CHAT-040: 欄を出して打ちかけを入れ、古い文を選んで知らせると、履歴の一番下に あなた・知らせました・未受け取り が出て、フォーカス・選択・打ちかけは変わらない", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.open = documents("a.md");
  const page = await chat.openWindow(context, undefined, [{ name: "a.md", content: NOTE }]);
  await input(page).fill("打ちかけ");
  await selectFurui(page);
  await expect.poll(() => domSelection(page)).toBe("古い文");

  await emitEvent(page, "menu-notify-agent", null);

  await expectNotifiedLast(page);
  expect(chat.notified.map((n) => n.selection)).toEqual([
    { startLine: 2, startColumn: 1, endLine: 2, endColumn: 4, text: "古い文" },
  ]);
  await expect
    .poll(() => editor(page).evaluate((el) => el.contains(document.activeElement)))
    .toBe(true);
  expect(await domSelection(page)).toBe("古い文");
  await expect(input(page)).toHaveValue("打ちかけ");
});

test("CHAT-039: 後ろ向きの選択は前の端を start にし、カーソルだけなら selection は null", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.open = documents("a.md");
  const page = await chat.openWindow(context, undefined, [{ name: "a.md", content: NOTE }]);
  await expect(editor(page)).toContainText("古い文");
  await editor(page).click();
  await page.keyboard.press("Control+End");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("End");
  for (let i = 0; i < 5; i++) await page.keyboard.press("Shift+ArrowLeft");
  await expect.poll(() => domSelection(page)).toBe("古い文\n三");

  await emitEvent(page, "menu-notify-agent", null);
  await expect.poll(() => chat.notified.length).toBe(1);
  expect(chat.notified[0].selection).toEqual({
    startLine: 2,
    startColumn: 1,
    endLine: 3,
    endColumn: 2,
    text: "古い文\n三",
  });

  await page.keyboard.press("ArrowRight");
  await emitEvent(page, "menu-notify-agent", null);
  await expect.poll(() => chat.notified.length).toBe(2);
  expect(chat.notified[1].selection).toBeNull();
});

test("CHAT-040: 欄を隠しているときは欄を出さず通知 エージェントに知らせました を出し、あとで欄を出すと履歴の一番下にある", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.open = documents("a.md");
  const page = await chat.openWindow(context, undefined, [{ name: "a.md", content: NOTE }]);
  await emitEvent(page, "menu-chat", null);
  await expect(panel(page)).toHaveCount(0);
  await selectFurui(page);

  await emitEvent(page, "menu-notify-agent", null);

  await expect(page.getByText("エージェントに知らせました", { exact: true })).toBeVisible();
  await expect(panel(page)).toHaveCount(0);
  await emitEvent(page, "menu-chat", null);
  await expectNotifiedLast(page);
});

test("CHAT-041: 本体がエラーを返すと 知らせられませんでした: {理由} が出て、履歴に足されない", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.open = documents("a.md");
  chat.sendError = "文書が開いていません。";
  const page = await chat.openWindow(context, undefined, [{ name: "a.md", content: NOTE }]);
  await selectFurui(page);

  await emitEvent(page, "menu-notify-agent", null);

  await expect(
    page.getByText("知らせられませんでした: 文書が開いていません。", { exact: true }),
  ).toBeVisible();
  await expect(log(page).getByText(/知らせました/)).toHaveCount(0);
  expect(chat.messages().filter((m) => m.author.kind === "human")).toEqual([]);
});
