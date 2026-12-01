import { type BrowserContext, expect, type Locator, type Page, test } from "@playwright/test";
import { emitEvent, mockIpc } from "./support/mock-ipc";
import { agentColor, resetAgentColors } from "./support/fake-agent-colors";

// 本体の色の割り当ては起動ごと。テストごとに起動し直したことにする。
test.beforeEach(() => resetAgentColors());

// チャットのウィンドウ（docs/spec/chat.md の「チャットのウィンドウ」）の画面の受け入れテスト。
// 画面を Vite で起動し（入口は本番と同じ `/`、ラベル `chat`）、本体（チャットの履歴・送信・接続の数・打ちかけの
// 文字）は Node の側の FakeChat で模す。FakeChat は SPEC の振る舞いをまね、履歴にメッセージが入ったら
// `chat-message-added`、受け取り済みになったら `chat-message-received`、イベントの流れの接続の数が変わったら
// `chat-connections-changed`、MCP のセッションが始まった・終わったら `agent-session-started`・`agent-session-ended`
// を、開いているチャットのウィンドウ（ページ）に送る。
//
// 次のように読み替える。
// - 「エージェントが read_chat_messages を呼ぶ」「post_chat_message で書く」: 本体がそのときに画面に送る通知
//   （受け取り済み・メッセージが入った）を FakeChat から送る。本体がそれを知らせることは
//   crates/with-editor-core/tests/acceptance/chat.rs で確かめる
// - 「ローカルの時刻」: ブラウザの時間帯を Asia/Tokyo にし、本体の時刻（sentAt・receivedAt）を +09:00 で渡す
// - 「0.5 秒以内」: ページの時計を差し替えて止め、知らせてから 0.5 秒だけ進めて、そのあとの表示を確かめる
// - 「チャットのウィンドウを閉じて開き直す」: ページを閉じ、同じ FakeChat で新しいページを開く
// - 「前面になる」: 本体がウィンドウに送る `tauri://focus`。メニューの「取り消す」「やり直す」は `menu-undo`・
//   `menu-redo`
// - IME の変換中の Enter: `isComposing` の付いた keydown を送る（実際の日本語の IME は docs/manual-tests/chat.md）
// OS のウィンドウ（題名・大きさ・位置・1 つだけ）・メニュー・Cmd+W・Cmd+O は docs/manual-tests/chat.md と
// docs/manual-tests/app.md で確かめる。

test.use({ viewport: { width: 400, height: 600 }, timezoneId: "Asia/Tokyo" });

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
  receivedAt: string | null;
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
  /** 送る入口（chat_send）に届いた文。 */
  readonly sent: string[] = [];
  /** 本体が受け取った時刻（人のメッセージの sentAt）。 */
  now = "2026-11-29T10:15:30+09:00";
  /** 人が送ったときの手がかり（開いている文書と、人が選んでいる文書）。 */
  open: OpenDocument[] = [];
  focused: string | null = null;
  sessions = 0;
  connections = 0;
  draft = "";
  /** null でないとき、送る入口はこの説明の文で失敗する。 */
  sendError: string | null = null;

  /** 履歴に `messages` があるところから始める。 */
  seed(messages: { author: Author; text: string; sentAt?: string }[]): ChatMessage[] {
    return messages.map((m) => this.push(this.make(m.author, m.text, m.sentAt ?? this.now)));
  }

  messages(): ChatMessage[] {
    return [...this.history];
  }

  /** チャットのウィンドウを開く。送る欄が出るまで待つ。 */
  async openWindow(context: BrowserContext, setup?: (page: Page) => Promise<void>): Promise<Page> {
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
    await mockIpc(
      page,
      {
        chat_send: call("chat_send"),
        chat_messages: call("chat_messages"),
        chat_presence: call("chat_presence"),
        chat_draft: call("chat_draft"),
        chat_set_draft: call("chat_set_draft"),
      },
      { label: "chat" },
    );
    await page.goto("/");
    await expect(page.locator("#app")).toHaveAttribute("data-ready", "true");
    this.pages.push(page);
    page.on("close", () => this.pages.splice(this.pages.indexOf(page), 1));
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
      receivedAt: null,
    };
  }

  /** 履歴に足し、1000 件を超えたら古いものから捨てる。 */
  private push(message: ChatMessage): ChatMessage {
    this.history.push(message);
    while (this.history.length > MAX_HISTORY) this.history.shift();
    return message;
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
        setTimeout(() => void this.broadcast("chat-message-added", message), 0);
        return { value: message };
      }
      case "chat_messages":
        return { value: this.messages() };
      case "chat_presence":
        return { value: { sessions: this.sessions, connections: this.connections } };
      case "chat_draft":
        return { value: this.draft };
      case "chat_set_draft":
        this.draft = String(a.text);
        return { value: null };
      default:
        return { error: `模していないコマンド: ${cmd}` };
    }
  }
}

const log = (page: Page): Locator => page.getByRole("log", { name: "チャットの履歴" });
const input = (page: Page): Locator => page.getByRole("textbox", { name: "メッセージ" });
const sendButton = (page: Page): Locator => page.getByRole("button", { name: "送信" });
const banner = (page: Page): Locator => page.getByRole("status").filter({ hasText: NO_AGENT });
const newMessages = (page: Page): Locator =>
  page.getByRole("button", { name: "新しいメッセージ ↓" });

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

test("CHAT-017: チャットのウィンドウを開くと送る欄にフォーカスがあり、前面に出し直したときも送る欄にフォーカスがある", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);

  await expect(input(page)).toBeFocused();

  await input(page).evaluate((el) => (el as HTMLElement).blur());
  await expect(input(page)).not.toBeFocused();
  await emitEvent(page, "tauri://focus", null);
  await expect(input(page)).toBeFocused();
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

test("CHAT-022: a.md・b.md を開いて b.md を選んでいるときに 見て を送ると、その下に 開いていた文書: a.md、b.md（選んでいた文書: b.md） が出る", async ({
  context,
}) => {
  const chat = new FakeChat();
  chat.open = documents("a.md", "b.md");
  chat.focused = "doc-2";
  const page = await chat.openWindow(context);

  await input(page).fill("見て");
  await input(page).press("Enter");

  await expectLast(page, [
    "あなた",
    "見て",
    "未受け取り",
    "開いていた文書: a.md、b.md（選んでいた文書: b.md）",
  ]);
  expect(chat.messages().at(-1)?.focusedDocumentId).toBe("doc-2");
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

test("CHAT-028: 人とエージェントのメッセージがあり 打ちかけ と入れた状態で閉じて開き直すと、履歴がそのまま出て送る欄に 打ちかけ が残る", async ({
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
  // 本体が覚えるまで待ってから閉じる（Cmd+W で本体がウィンドウを閉じる）。
  await expect.poll(() => chat.draft).toBe("打ちかけ");
  await first.close();

  const second = await chat.openWindow(context);
  await expect(input(second)).toHaveValue("打ちかけ");
  await expect(log(second).getByText("直して", { exact: true })).toBeVisible();
  await expect(log(second).getByText("直しました", { exact: true })).toBeVisible();
  await expectLast(second, ["claude-code", "直しました"]);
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

test("APP-065: チャットのウィンドウで かきく と打ってメニューの「取り消す」を選ぶと送る欄から消え、「やり直す」で戻る", async ({
  context,
}) => {
  const chat = new FakeChat();
  const page = await chat.openWindow(context);

  await input(page).focus();
  // IME で確定した かきく が 1 度に入る。
  await page.keyboard.insertText("かきく");
  await expect(input(page)).toHaveValue("かきく");

  await emitEvent(page, "menu-undo", null);
  await expect(input(page)).toHaveValue("");
  await emitEvent(page, "menu-redo", null);
  await expect(input(page)).toHaveValue("かきく");
  expect(chat.sent).toEqual([]);
});
