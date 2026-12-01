import { language } from "@codemirror/language";
import { getSearchQuery, openSearchPanel } from "@codemirror/search";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  AGENT_EDIT_ADDED,
  AGENT_SESSION_ENDED,
  AGENT_SESSION_STARTED,
  MENU_AGENT_EDITS,
} from "../agent-edits/backend";
import { EDIT_ANNOUNCE_DELAY_MS } from "../agent-edits/announcer";
import {
  type AgentEditMenuState,
  MENU_AGENT_EDIT_CONFIRM,
  MENU_AGENT_EDIT_NEXT,
} from "../agent-edits/keyboard";
import { NO_AGENTS_MESSAGE } from "../agent-edits/presence";
import { agentEdit, session } from "../agent-edits/test-support";
import {
  MENU_FIND,
  MENU_FIND_NEXT,
  MENU_FIND_REPLACE,
  MENU_REDO,
  MENU_UNDO,
  MENU_USE_SELECTION_FOR_FIND,
} from "../editor/edit-menu";
import { type DocumentWindowInfo, RECONNECT_DELAY_MS } from "./sync";
import { DOCUMENT_REOPENED, REOPENED_NOTICE_MS } from "./encoding";
import { type ContextMenuItem, TABLE_CONTEXT_MENU } from "../table/context-menu";
import { MENU_VIEW_TABLE, MENU_VIEW_TEXT } from "./tab";
import { MENU_PREVIEW_ONLY, MENU_PREVIEW_SPLIT } from "../preview/preview";
import { RENDER_DEBOUNCE_MS } from "../preview/schedule";
import { fakeSyncBackend, fakeTabsBackend, fakeTimers, flush, tabInfo } from "./test-support";
import { fakeEditorDisplayBackend } from "../app/test-support";
import type { WindowRestoreState, WindowSessionBackend, WindowSessionState } from "./backend";
import { restoredPosition } from "./tab";
import { MENU_ADD_COMMENT, MENU_COMMENTS } from "../comments/backend";
import { MENU_RENAME } from "./backend";
import { DROP_TARGET } from "../app/backend";
import { MENU_PRINT } from "./print";
import { NOTICE_FADE_MS } from "./toast";
import { fakeCommentsBackend, threadPayload } from "../comments/test-support";
import { MENU_CHAT, MENU_NOTIFY_AGENT } from "../chat/backend";
import { NOTIFIED_MESSAGE, NOTIFY_NOTICE_MS } from "../chat/notify";
import { fakeChatBackend } from "../chat/test-support";
import {
  DOCUMENT_FLUSH,
  DOCUMENT_FOLLOWED,
  DOCUMENT_IMPORTED,
  DOCUMENT_SAVE_STATUS,
  DISMISS_LABEL,
  type DocumentWindow,
  type DocumentWindowOptions,
  EXTERNAL_CHANGE_BANNER_ID,
  EXTERNAL_CHANGE_MESSAGE,
  FOLLOWED_NOTICE_MS,
  followedMessage,
  IMPORTED_MESSAGE,
  IMPORTED_NOTICE_MS,
  MISSING_BANNER_ID,
  MISSING_MESSAGE,
  MIXED_LINE_ENDINGS_BANNER_ID,
  mixedLineEndingsMessage,
  RESTORED_MESSAGE,
  RESTORED_NOTICE_MS,
  NOT_TEXT_BANNER_ID,
  NOT_TEXT_MESSAGE,
  INVALID_ENCODING_BANNER_ID,
  invalidEncodingMessage,
  SAVE_AS_LABEL,
  SAVE_BANNER_ID,
  SAVE_IN_PLACE_LABEL,
  KEEP_MINE_LABEL,
  SHOW_TEXT_LABEL,
  SYNC_TROUBLE_MESSAGE,
  UNCLOSED_QUOTE_BANNER_ID,
  USE_DISK_LABEL,
  mountDocumentWindow,
  SESSION_REPORT_MS,
  unclosedQuoteMessage,
  tabShortcut,
} from "./window";

const windows: DocumentWindow[] = [];

function fakeListen() {
  const handlers = new Map<string, (payload: unknown) => void>();
  const listen = async (event: string, handler: (payload: unknown) => void) => {
    handlers.set(event, handler);
    return () => handlers.delete(event);
  };
  return {
    listen,
    send: (event: string, payload?: unknown) => handlers.get(event)?.(payload),
    has: (event: string) => handlers.has(event),
  };
}

async function setup(
  content: string,
  info: DocumentWindowInfo = { name: "a.md", path: "/tmp/a.md" },
  chat = fakeChatBackend(),
) {
  const backend = fakeSyncBackend(content, info);
  const timers = fakeTimers();
  const menu = fakeListen();
  const flushed = vi.fn(async (_documentId: string) => {});
  const fileActions = {
    saveInPlace: vi.fn(async () => {}),
    saveAs: vi.fn(async () => {}),
    useDisk: vi.fn(async () => {}),
    keepMine: vi.fn(async () => {}),
    dismissLineEndings: vi.fn(async () => {}),
    reopen: vi.fn(async (_encoding: string) => {}),
  };
  const agentEdits = { connect: vi.fn(async () => ({ sessions: [], edits: [] })) };
  const tabs = fakeTabsBackend([tabInfo("doc-1", info.name, info.path)]);
  const renameDocument = vi.fn(
    async (_documentId: string, _name: string): Promise<string | null> => null,
  );
  const root = document.createElement("div");
  document.body.append(root);
  const win = await mountDocumentWindow(root, {
    renameDocument,
    transport: () => backend.transport,
    listen: menu.listen,
    flushed,
    fileActions: () => fileActions,
    agentEdits: () => agentEdits,
    comments: () => fakeCommentsBackend(() => win.doc.getText("content")).backend,
    commentTarget: async () => {},
    agentEditTarget: async () => {},
    editorMenu: async () => {},
    tabs: tabs.backend,
    viewMenu: async () => {},
    previewMenu: async () => {},
    chat: chat.backend,
    setTimer: timers.setTimer,
  });
  windows.push(win);
  tabs.onChange((state) => void win.applyTabs(state));
  await win.synced;
  return {
    chat,
    backend,
    timers,
    menu,
    flushed,
    fileActions,
    renameDocument,
    root,
    win,
    tabs,
    view: win.editor.view,
  };
}

const banner = (win: DocumentWindow, id: string) =>
  win.layout.banners.querySelector<HTMLElement>(`[data-banner="${id}"]`);
const saveBanner = (win: DocumentWindow) => banner(win, SAVE_BANNER_ID);
const toast = (win: DocumentWindow) => win.layout.element.querySelector<HTMLElement>(".toast");

afterEach(() => {
  for (const win of windows.splice(0)) win.destroy();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

describe("mountDocumentWindow", () => {
  it("枠の中のエディタに正本の内容を出す", async () => {
    const { root, win, view } = await setup("# 見出し\n本文\n");

    expect(root.querySelector(".document-window")).toBe(win.layout.element);
    expect(win.layout.editor.contains(view.dom)).toBe(true);
    expect(view.state.doc.toString()).toBe("# 見出し\n本文\n");
    expect(win.info.name).toBe("a.md");
  });

  it("人間が打った文字は正本に入り、エージェントの編集は画面に出る", async () => {
    const { backend, view } = await setup("一\n二\n");

    view.dispatch({ changes: { from: 0, insert: "人間" }, userEvent: "input.type" });
    backend.doc.getText("content").insert(backend.text().length, "エージェント\n");
    await flush();

    expect(backend.text()).toBe("人間一\n二\nエージェント\n");
    expect(view.state.doc.toString()).toBe(backend.text());
  });

  it("メニューの「取り消す」は人間の編集だけを戻す（EDIT-004）", async () => {
    const { backend, menu, view } = await setup("");

    view.dispatch({ changes: { from: 0, insert: "人間" }, userEvent: "input.type" });
    await flush();
    backend.doc.getText("content").insert(2, "エージェント");
    await flush();
    menu.send(MENU_UNDO);
    await flush();

    expect(view.state.doc.toString()).toBe("エージェント");
    expect(backend.text()).toBe("エージェント");
    menu.send(MENU_REDO);
    await flush();
    expect(backend.text()).toBe("人間エージェント");
  });

  it("3 回続けて送れなかったら帯を出し、つながったら消す", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { backend, timers, win, view } = await setup("本文\n");
    backend.failSends(Infinity);

    for (const chunk of ["一", "二", "三"]) {
      view.dispatch({ changes: { from: 0, insert: chunk }, userEvent: "input.type" });
      await flush();
    }
    const banner = win.layout.banners.querySelector<HTMLElement>('[data-banner="sync"]');
    expect(banner?.textContent).toBe(SYNC_TROUBLE_MESSAGE);
    expect(view.state.doc.toString()).toBe("三二一本文\n");

    backend.failSends(0);
    await timers.advance(RECONNECT_DELAY_MS);

    expect(win.layout.banners.childElementCount).toBe(0);
    expect(backend.text()).toBe("三二一本文\n");
  });

  it("送り切らせるイベントで、打った文字を正本に入れてから本体に知らせる", async () => {
    const { backend, menu, flushed, view } = await setup("本文\n");

    view.dispatch({ changes: { from: 0, insert: "打った" }, userEvent: "input.type" });
    menu.send(DOCUMENT_FLUSH);
    await flush();

    expect(flushed).toHaveBeenCalledTimes(1);
    expect(flushed).toHaveBeenCalledWith("doc-1", true);
    expect(backend.text()).toBe("打った本文\n");
  });

  it("保存できないときは帯（role=alert）を出し、書けたら消す（APP-106）", async () => {
    const { menu, win } = await setup("本文\n");
    const message = "保存できません: 書き込みの権限がありません";

    menu.send(DOCUMENT_SAVE_STATUS, { dirty: true, error: message });
    expect(saveBanner(win)?.textContent).toBe(message);
    expect(saveBanner(win)?.dataset.kind).toBe("error");
    expect(saveBanner(win)?.getAttribute("role")).toBe("alert");

    menu.send(DOCUMENT_SAVE_STATUS, { dirty: true, error: message });
    expect(win.layout.banners.childElementCount).toBe(1);

    menu.send(DOCUMENT_SAVE_STATUS, { dirty: false, error: null });
    expect(saveBanner(win)).toBeNull();
  });

  it("つないだときに書けていなければ帯を出す", async () => {
    const message = "保存できません: ディスクの空きがありません";
    const { win } = await setup("本文\n", { name: "a.md", path: "/tmp/a.md", saveError: message });

    expect(saveBanner(win)?.textContent).toBe(message);
  });

  it("ファイルがなくなったら、保存のボタンのある帯を出し、戻ったら消す", async () => {
    const { menu, win, fileActions } = await setup("本文\n");

    menu.send(DOCUMENT_SAVE_STATUS, { dirty: false, error: null, missing: true });
    const missing = banner(win, MISSING_BANNER_ID);
    expect(missing?.querySelector("span")?.textContent).toBe(MISSING_MESSAGE);
    const buttons = Array.from(missing?.querySelectorAll("button") ?? []);
    expect(buttons.map((b) => b.textContent)).toEqual([SAVE_IN_PLACE_LABEL, SAVE_AS_LABEL]);
    buttons[0].click();
    buttons[1].click();
    expect(fileActions.saveInPlace).toHaveBeenCalledTimes(1);
    expect(fileActions.saveAs).toHaveBeenCalledTimes(1);

    // 元の場所に書けなかったときは、両方の帯を出す（FILE-047）。
    const message = "保存できません: No such file or directory (os error 2)";
    menu.send(DOCUMENT_SAVE_STATUS, { dirty: true, error: message, missing: true });
    expect(saveBanner(win)?.textContent).toBe(message);
    expect(banner(win, MISSING_BANNER_ID)).toBe(missing);

    menu.send(DOCUMENT_SAVE_STATUS, { dirty: false, error: null, missing: false });
    expect(win.layout.banners.childElementCount).toBe(0);
  });

  it("文書の文字コードとして正しくない内容に変わったら、その文字コードの名前の帯を出し、書けたら消す", async () => {
    const { menu, win } = await setup("本文\n");

    menu.send(DOCUMENT_SAVE_STATUS, {
      dirty: false,
      error: null,
      missing: false,
      invalidEncoding: "Shift_JIS",
    });
    expect(banner(win, INVALID_ENCODING_BANNER_ID)?.textContent).toBe(
      "アプリの外で Shift_JIS として正しくない内容に変わったため、取り込みませんでした",
    );
    expect(invalidEncodingMessage("UTF-8")).toBe(
      "アプリの外で UTF-8 として正しくない内容に変わったため、取り込みませんでした",
    );

    menu.send(DOCUMENT_SAVE_STATUS, {
      dirty: false,
      error: null,
      missing: false,
      invalidEncoding: null,
    });
    expect(banner(win, INVALID_ENCODING_BANNER_ID)).toBeNull();
  });

  it("テキストでない内容に変わったら帯を出し、文字コードとして正しくない内容に変わったらその帯だけにする", async () => {
    const { menu, win } = await setup("本文\n");
    const status = { dirty: false, error: null, missing: false, notText: false };

    menu.send(DOCUMENT_SAVE_STATUS, { ...status, notText: true });
    expect(banner(win, NOT_TEXT_BANNER_ID)?.textContent).toBe(NOT_TEXT_MESSAGE);
    expect(banner(win, INVALID_ENCODING_BANNER_ID)).toBeNull();

    menu.send(DOCUMENT_SAVE_STATUS, { ...status, invalidEncoding: "UTF-8" });
    expect(banner(win, NOT_TEXT_BANNER_ID)).toBeNull();
    expect(banner(win, INVALID_ENCODING_BANNER_ID)).not.toBeNull();

    menu.send(DOCUMENT_SAVE_STATUS, status);
    expect(win.layout.banners.childElementCount).toBe(0);
  });

  it("未保存の間にファイルが変わったら、ディスクの内容にする・自分の内容を残すのボタンのある帯を出し、消えたら消す", async () => {
    const { menu, win, fileActions } = await setup("本文\n");
    const status = { dirty: true, error: null, missing: false };

    menu.send(DOCUMENT_SAVE_STATUS, { ...status, externalChange: true });
    const changed = banner(win, EXTERNAL_CHANGE_BANNER_ID);
    expect(changed?.querySelector("span")?.textContent).toBe(EXTERNAL_CHANGE_MESSAGE);
    const buttons = Array.from(changed?.querySelectorAll("button") ?? []);
    expect(buttons.map((b) => b.textContent)).toEqual([USE_DISK_LABEL, KEEP_MINE_LABEL]);
    buttons[0].click();
    buttons[1].click();
    expect(fileActions.useDisk).toHaveBeenCalledTimes(1);
    expect(fileActions.keepMine).toHaveBeenCalledTimes(1);
    // 同じ状態がまた届いても作り直さない。
    menu.send(DOCUMENT_SAVE_STATUS, { ...status, externalChange: true });
    expect(banner(win, EXTERNAL_CHANGE_BANNER_ID)).toBe(changed);
    expect(win.editor.view.state.doc.toString()).toBe("本文\n");

    menu.send(DOCUMENT_SAVE_STATUS, { ...status, externalChange: false });
    expect(win.layout.banners.childElementCount).toBe(0);
  });

  it("改行コードが混ざっていれば数と改行コードの帯を閉じるのボタンとともに出し、数が変われば文を変え、消えたら消す", async () => {
    const { menu, win, fileActions } = await setup("a\nb\nc\n");
    const status = { dirty: false, error: null, missing: false, lineEnding: "CRLF" as const };

    menu.send(DOCUMENT_SAVE_STATUS, { ...status, mixedLineEndings: { lf: 1, crlf: 2 } });
    const mixed = banner(win, MIXED_LINE_ENDINGS_BANNER_ID);
    expect(mixed?.querySelector("span")?.textContent).toBe(
      "改行コードが混ざっています（LF 1 行・CRLF 2 行）。保存すると、すべて CRLF にそろえます。",
    );
    const buttons = Array.from(mixed?.querySelectorAll("button") ?? []);
    expect(buttons.map((b) => b.textContent)).toEqual([DISMISS_LABEL]);
    buttons[0].click();
    expect(fileActions.dismissLineEndings).toHaveBeenCalledTimes(1);
    // 同じ状態がまた届いても作り直さない。
    menu.send(DOCUMENT_SAVE_STATUS, { ...status, mixedLineEndings: { lf: 1, crlf: 2 } });
    expect(banner(win, MIXED_LINE_ENDINGS_BANNER_ID)).toBe(mixed);

    menu.send(DOCUMENT_SAVE_STATUS, {
      ...status,
      lineEnding: "LF",
      mixedLineEndings: { lf: 2, crlf: 1 },
    });
    expect(banner(win, MIXED_LINE_ENDINGS_BANNER_ID)?.querySelector("span")?.textContent).toBe(
      mixedLineEndingsMessage({ lf: 2, crlf: 1 }, "LF"),
    );
    expect(mixedLineEndingsMessage({ lf: 2, crlf: 1 }, "LF")).toBe(
      "改行コードが混ざっています（LF 2 行・CRLF 1 行）。保存すると、すべて LF にそろえます。",
    );

    menu.send(DOCUMENT_SAVE_STATUS, { ...status, mixedLineEndings: null });
    expect(win.layout.banners.childElementCount).toBe(0);
  });

  it("つないだときに改行コードが混ざっている状態なら帯を出す", async () => {
    const { win } = await setup("a\nb\n", {
      name: "a.md",
      path: "/tmp/a.md",
      lineEnding: "CRLF",
      mixedLineEndings: { lf: 1, crlf: 1 },
    });

    expect(banner(win, MIXED_LINE_ENDINGS_BANNER_ID)?.querySelector("span")?.textContent).toBe(
      mixedLineEndingsMessage({ lf: 1, crlf: 1 }, "CRLF"),
    );
  });

  it("つないだときに外部の変更の帯の状態なら帯を出す", async () => {
    const { win } = await setup("本文\n", {
      name: "a.md",
      path: "/tmp/a.md",
      externalChange: true,
    });

    expect(banner(win, EXTERNAL_CHANGE_BANNER_ID)).not.toBeNull();
  });

  it("つないだときにファイルがなければ帯を出す", async () => {
    const { win } = await setup("本文\n", {
      name: "a.md",
      path: "/tmp/a.md",
      missing: true,
      invalidEncoding: "UTF-8",
    });

    expect(banner(win, MISSING_BANNER_ID)).not.toBeNull();
    expect(banner(win, INVALID_ENCODING_BANNER_ID)).not.toBeNull();
  });

  it("外部の変更を取り込んだら、帯の欄の外に通知を 3 秒出す", async () => {
    const { menu, timers, win } = await setup("本文\n");

    menu.send(DOCUMENT_IMPORTED);

    expect(toast(win)?.hidden).toBe(false);
    expect(toast(win)?.textContent).toBe(IMPORTED_MESSAGE);
    expect(win.layout.banners.contains(toast(win))).toBe(false);
    expect(win.layout.banners.childElementCount).toBe(0);
    await timers.advance(IMPORTED_NOTICE_MS);
    await timers.advance(NOTICE_FADE_MS);
    expect(toast(win)?.hidden).toBe(true);
  });

  it("下端の欄の右端に文書の文字コードを出し、一覧で選んだら本体に開き直しを頼む", async () => {
    const { menu, win, fileActions } = await setup("本文\n", {
      name: "a.md",
      path: "/tmp/a.md",
      encoding: "UTF-8",
      bom: true,
    });
    const element = win.layout.statusBar.querySelector<HTMLButtonElement>(".encoding-status");
    expect(element?.textContent).toBe("UTF-8（BOM 付き）");
    expect(win.layout.statusBar.lastElementChild?.lastElementChild).toBe(element);

    element?.click();
    document.querySelector<HTMLElement>('[data-encoding="Shift_JIS"]')?.click();
    expect(fileActions.reopen).toHaveBeenCalledWith("Shift_JIS");
    expect(win.editor.view.state.doc.toString()).toBe("本文\n");

    // 本体が開き直したら、新しい文字コードを出す。
    menu.send(DOCUMENT_SAVE_STATUS, {
      dirty: false,
      error: null,
      encoding: "Shift_JIS",
      bom: false,
    });
    expect(element?.textContent).toBe("Shift_JIS");
  });

  it("下端の欄に左から接続中のエージェント・通知の一覧のボタン・行と列・改行コード・文字コードを出し、カーソルが動いたら出し直す（APP-089・APP-101）", async () => {
    const { win, view } = await setup("一\n二三\n");
    const bar = win.layout.statusBar.firstElementChild!;
    expect([...bar.children].map((c) => c.className)).toEqual([
      "agent-presence",
      "notice-log-button",
      "cursor-status",
      "line-ending-status",
      "encoding-status",
    ]);
    const cursor = bar.querySelector(".cursor-status")!;
    expect(cursor.textContent).toBe("行 1、列 1");
    view.dispatch({ selection: { anchor: 4 } });
    expect(cursor.textContent).toBe("行 2、列 3");
    view.dispatch({ selection: { anchor: 5 } });
    expect(cursor.textContent).toBe("行 3、列 1");
    expect(bar.querySelector(".line-ending-status")?.textContent).toBe("LF");
  });

  it("ほかの変更でカーソルの行がずれたら行と列を出し直す（APP-092）", async () => {
    const { backend, win, view } = await setup("1\n2\n3\n4\n5\n");
    view.dispatch({ selection: { anchor: 8 } });
    const cursor = win.layout.statusBar.querySelector(".cursor-status")!;
    expect(cursor.textContent).toBe("行 5、列 1");
    backend.doc.getText("content").insert(0, "a\nb\nc\n");
    await flush();
    expect(cursor.textContent).toBe("行 8、列 1");
  });

  it("改行コードはつないだときと保存の状態で出し直す（APP-090）", async () => {
    const { menu, win } = await setup("a\nb\n", {
      name: "crlf.md",
      path: "/tmp/crlf.md",
      encoding: "UTF-8",
      bom: true,
      lineEnding: "CRLF",
    });
    const lineEnding = win.layout.statusBar.querySelector(".line-ending-status")!;
    expect(lineEnding.textContent).toBe("CRLF");
    menu.send(DOCUMENT_SAVE_STATUS, {
      dirty: false,
      error: null,
      encoding: "UTF-8",
      bom: false,
      lineEnding: "LF",
    });
    expect(lineEnding.textContent).toBe("LF");
  });

  it("ファイルが見つからない間は、文字コードの要素を押せない", async () => {
    const { menu, win } = await setup("本文\n");
    const element = win.layout.statusBar.querySelector<HTMLButtonElement>(".encoding-status");
    expect(element?.textContent).toBe("UTF-8");

    menu.send(DOCUMENT_SAVE_STATUS, {
      dirty: false,
      error: null,
      missing: true,
      encoding: "UTF-8",
    });
    expect(element?.getAttribute("aria-disabled")).toBe("true");
    element?.click();
    expect(document.querySelector('[role="menu"]')).toBeNull();

    menu.send(DOCUMENT_SAVE_STATUS, {
      dirty: false,
      error: null,
      missing: false,
      encoding: "UTF-8",
    });
    expect(element?.getAttribute("aria-disabled")).toBe("false");
  });

  it("名称未設定の文書は、文字コードの要素を押せず Markdown としてハイライトし、最初の保存のあとは拡張子で決める（FILE-243・EDIT-034）", async () => {
    const { menu, win, tabs, view } = await setup("# 見出し\n", { name: "名称未設定", path: null });
    const element = win.layout.statusBar.querySelector<HTMLButtonElement>(".encoding-status");
    expect(element?.textContent).toBe("UTF-8");
    expect(element?.getAttribute("aria-disabled")).toBe("true");
    element?.click();
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(view.state.facet(language)).not.toBeNull();
    menu.send(DOCUMENT_SAVE_STATUS, {
      dirty: true,
      error: null,
      missing: false,
      encoding: "UTF-8",
    });
    expect(element?.getAttribute("aria-disabled")).toBe("true");

    // 最初の保存で n.txt にした。
    tabs.change({ tabs: [tabInfo("doc-1", "n.txt", "/tmp/n.txt")] });
    await flush();
    expect(element?.getAttribute("aria-disabled")).toBe("false");
    expect(view.state.facet(language)).toBeNull();
  });

  it("本体が開き直したと知らせたら、表示の名前の通知を 3 秒出す", async () => {
    const { menu, timers, win } = await setup("本文\n");

    menu.send(DOCUMENT_REOPENED, { documentId: "doc-1", displayName: "Shift_JIS" });

    expect(toast(win)?.hidden).toBe(false);
    expect(toast(win)?.textContent).toBe("Shift_JIS で開き直しました");
    await timers.advance(REOPENED_NOTICE_MS);
    await timers.advance(NOTICE_FADE_MS);
    expect(toast(win)?.hidden).toBe(true);
  });

  it("控えから復元した文書を初めてつないだら、通知を 3 秒出す", async () => {
    const { timers, win } = await setup("一\n二\n三", {
      name: "a.md",
      path: "/tmp/a.md",
      restored: true,
    });

    expect(toast(win)?.hidden).toBe(false);
    expect(toast(win)?.textContent).toBe(RESTORED_MESSAGE);
    await timers.advance(RESTORED_NOTICE_MS);
    await timers.advance(NOTICE_FADE_MS);
    expect(toast(win)?.hidden).toBe(true);
  });

  it("復元した文書でなければ、つないだときに通知を出さない", async () => {
    const { win } = await setup("本文\n");

    expect(toast(win)?.hidden).toBe(true);
  });

  it("下端の欄に接続中のエージェントを出し、メニューの「エージェントの編集」で右の欄を出す・隠す", async () => {
    const { menu, win } = await setup("");

    const presence = () => win.layout.statusBar.querySelector(".agent-presence")?.textContent;
    expect(presence()).toBe(NO_AGENTS_MESSAGE);
    menu.send(AGENT_SESSION_STARTED, session("s1", "claude-code"));
    expect(presence()).toBe("●claude-code");
    expect(win.layout.side.hidden).toBe(true);
    menu.send(MENU_AGENT_EDITS);
    expect(win.layout.side.hidden).toBe(false);
    expect(win.layout.side.textContent).toContain("エージェントの編集はまだありません");
    menu.send(MENU_AGENT_EDITS);
    expect(win.layout.side.hidden).toBe(true);
  });

  it("閉じたらイベントを受け取るのをやめる", async () => {
    const { menu, win } = await setup("");

    win.destroy();
    windows.splice(windows.indexOf(win), 1);

    expect(menu.has(DOCUMENT_FLUSH)).toBe(false);
    expect(menu.has(DOCUMENT_SAVE_STATUS)).toBe(false);
    expect(menu.has(DOCUMENT_IMPORTED)).toBe(false);
    expect(menu.has(MENU_AGENT_EDITS)).toBe(false);
  });
});

/** タブ `a.md`（doc-1）・`b.md`（doc-2）のウィンドウ。`a.md` を選んでいる。 */
async function setupTabs(
  contents: Record<string, string> = { "doc-1": "一\n", "doc-2": "二\n" },
  names = ["a.md", "b.md", "c.md"],
  session: WindowSessionBackend = { report: async () => {}, restore: async () => null },
  extra: Partial<DocumentWindowOptions> = {},
) {
  const ids = Object.keys(contents);
  const backends = new Map(
    ids.map((id, i) => [
      id,
      fakeSyncBackend(contents[id], { name: names[i], path: `/tmp/${names[i]}` }),
    ]),
  );
  const timers = fakeTimers();
  const menu = fakeListen();
  const flushed = vi.fn(async (_documentId: string) => {});
  const agentEdits = { connect: vi.fn(async () => ({ sessions: [], edits: [] })) };
  const tabs = fakeTabsBackend(ids.map((id, i) => tabInfo(id, names[i])));
  const viewMenu = vi.fn(async (_mode: string | null) => {});
  const previewMenu = vi.fn(async (_mode: string | null) => {});
  const contextMenu = vi.fn(async (_items: readonly ContextMenuItem[]) => {});
  const commentTarget = vi.fn(async (_enabled: boolean) => {});
  const agentEditTarget = vi.fn(async (_target: AgentEditMenuState) => {});
  const editorMenu = vi.fn(async (_canComment: boolean) => {});
  const comments = new Map<string, ReturnType<typeof fakeCommentsBackend>>();
  const root = document.createElement("div");
  document.body.append(root);
  const win = await mountDocumentWindow(root, {
    comments: (id) => {
      const fake = fakeCommentsBackend(() =>
        win.tabs.find((t) => t.documentId === id)!.doc.getText("content"),
      );
      comments.set(id, fake);
      return fake.backend;
    },
    commentTarget,
    agentEditTarget,
    editorMenu,
    transport: (id) => backends.get(id)!.transport,
    listen: menu.listen,
    flushed,
    fileActions: () => ({
      saveInPlace: async () => {},
      saveAs: async () => {},
      useDisk: async () => {},
      keepMine: async () => {},
      dismissLineEndings: async () => {},
      reopen: async () => {},
    }),
    agentEdits: () => agentEdits,
    tabs: tabs.backend,
    viewMenu,
    previewMenu,
    contextMenu,
    session,
    chat: fakeChatBackend().backend,
    setTimer: timers.setTimer,
    ...extra,
  });
  windows.push(win);
  tabs.onChange((state) => void win.applyTabs(state));
  await win.synced;
  // 選んでいないタブの文書も作り終える。
  await flush();
  const select = async (documentId: string) => {
    tabs.change({ selected: documentId });
    await flush();
  };
  const tab = (documentId: string) => win.tabs.find((t) => t.documentId === documentId)!;
  return {
    backends,
    timers,
    menu,
    flushed,
    tabs,
    viewMenu,
    previewMenu,
    contextMenu,
    commentTarget,
    agentEditTarget,
    editorMenu,
    comments,
    root,
    win,
    select,
    tab,
  };
}

describe("タブ", () => {
  it("タブの列に並べ、選んでいるタブの文書だけをエディタに出す（APP-037・APP-049）", async () => {
    const { root, win, select } = await setupTabs();

    const tabs = Array.from(root.querySelectorAll<HTMLElement>('.document-tab-bar [role="tab"]'));
    expect(tabs.map((t) => t.getAttribute("aria-label"))).toEqual(["a.md", "b.md"]);
    expect(tabs.map((t) => t.getAttribute("aria-selected"))).toEqual(["true", "false"]);
    expect(root.querySelectorAll(".cm-content")).toHaveLength(1);
    expect(root.querySelector(".cm-content")!.textContent).toBe("一");
    expect(win.layout.element.firstElementChild).toBe(win.layout.tabBar);

    await select("doc-2");

    expect(root.querySelectorAll(".cm-content")).toHaveLength(1);
    expect(root.querySelector(".cm-content")!.textContent).toBe("二");
    expect(win.info.name).toBe("b.md");
    expect(
      Array.from(root.querySelectorAll('.document-tab-bar [role="tab"]'), (t) =>
        t.getAttribute("aria-selected"),
      ),
    ).toEqual(["false", "true"]);
  });

  it("タブを押すと本体に選ぶよう頼み、閉じるボタンと中ボタンでは閉じるよう頼む", async () => {
    const { root, tabs } = await setupTabs();
    const [a, b] = Array.from(root.querySelectorAll<HTMLElement>('.document-tab-bar [role="tab"]'));

    b.click();
    a.querySelector<HTMLButtonElement>(".tab-close")!.click();
    b.dispatchEvent(new MouseEvent("auxclick", { button: 1, bubbles: true }));

    expect(tabs.calls).toEqual([
      ["select", "doc-2"],
      ["close", "doc-1"],
      ["close", "doc-2"],
    ]);
  });

  it("エディタの表示の設定は開いたときの値で出し、変わったら選んでいないタブにも開き直さずに当てる（EDIT-044）", async () => {
    const display = fakeEditorDisplayBackend({
      editorFontFamily: "Menlo",
      editorFontSize: 20,
      lineWrapping: false,
    });
    const { win, select, tab } = await setupTabs(
      { "doc-1": "一\n二\n三\n", "doc-2": "四\n" },
      undefined,
      undefined,
      { editorDisplay: display.backend },
    );
    const a = tab("doc-1").editor.view;
    const b = tab("doc-2").editor.view;
    expect(getComputedStyle(a.dom).fontSize).toBe("20px");
    expect(getComputedStyle(a.scrollDOM).fontFamily).toBe("Menlo, monospace");
    expect(a.contentDOM.classList.contains("cm-lineWrapping")).toBe(false);
    a.dispatch({ selection: { anchor: 5 } });

    display.emit({ ...display.current(), editorFontSize: 21, lineWrapping: true });

    expect(win.tabs).toHaveLength(2);
    expect(getComputedStyle(a.dom).fontSize).toBe("21px");
    expect(a.contentDOM.classList.contains("cm-lineWrapping")).toBe(true);
    // 選んでいないタブ（枠から外している）も、選ぶと新しい設定で出る。
    expect(b.contentDOM.classList.contains("cm-lineWrapping")).toBe(true);
    await select("doc-2");
    expect(win.editor.view).toBe(b);
    expect(getComputedStyle(b.dom).fontSize).toBe("21px");
    await select("doc-1");
    expect(win.editor.view).toBe(a);
    expect(a.state.selection.main.head).toBe(5);
    expect(a.state.doc.toString()).toBe("一\n二\n三\n");
  });

  it("タブを切り替えて戻ると、カーソルと検索の欄が元のとおりに出る（APP-038・APP-053）", async () => {
    const { win, select, tab } = await setupTabs({ "doc-1": "一\n二\n三\n四\n五\n", "doc-2": "" });
    const view = tab("doc-1").editor.view;
    view.dispatch({ selection: { anchor: 8 } });
    openSearchPanel(view);
    const input = view.dom.querySelector<HTMLInputElement>(".cm-search input[name=search]")!;
    input.value = "りんご";

    await select("doc-2");
    expect(win.layout.element.querySelector(".cm-search")).toBeNull();
    await select("doc-1");

    expect(win.editor.view).toBe(view);
    expect(view.state.selection.main.head).toBe(8);
    expect(
      win.layout.element.querySelector<HTMLInputElement>(".cm-search input[name=search]")?.value,
    ).toBe("りんご");
  });

  it("メニューの「検索」の項目は選んでいるタブに効き、「プレビューだけ」・表で表示のときは何もしない（EDIT-023・EDIT-033）", async () => {
    const { win, menu, select, tab } = await setupTabs(
      { "doc-1": "りんご りんご\n", "doc-2": "りんご,a\n" },
      ["a.md", "t.csv"],
    );
    const view = tab("doc-1").editor.view;
    const panel = (v: typeof view) => v.dom.querySelector(".cm-search");

    menu.send(MENU_PREVIEW_ONLY);
    view.dispatch({ selection: { anchor: 0, head: 3 } });
    menu.send(MENU_FIND_REPLACE);
    menu.send(MENU_USE_SELECTION_FOR_FIND);
    menu.send(MENU_FIND_NEXT);
    expect(panel(view)).toBeNull();
    expect(getSearchQuery(view.state).search).toBe("");
    expect([view.state.selection.main.from, view.state.selection.main.to]).toEqual([0, 3]);

    menu.send(MENU_PREVIEW_ONLY);
    menu.send(MENU_USE_SELECTION_FOR_FIND);
    menu.send(MENU_FIND_NEXT);
    expect(view.state.selection.main.from).toBe(4);
    menu.send(MENU_FIND_REPLACE);
    expect(panel(view)?.querySelector("input[name=replace]")).not.toBeNull();

    await select("doc-2");
    const table = tab("doc-2").editor.view;
    menu.send(MENU_FIND);
    expect(panel(table)).toBeNull();
    expect(win.layout.element.querySelector(".cm-search")).toBeNull();
  });

  it("「取り消す」は選んでいるタブの文書で人間が打ったものだけを戻す（APP-046・EDIT-013）", async () => {
    const { menu, select, tab, backends } = await setupTabs({ "doc-1": "", "doc-2": "" });
    for (const [id, text] of [
      ["doc-1", "あいう"],
      ["doc-2", "かき"],
    ] as const) {
      tab(id).editor.view.dispatch({ changes: { from: 0, insert: text }, userEvent: "input.type" });
    }
    await flush();

    await select("doc-2");
    menu.send(MENU_UNDO);
    await flush();
    expect(backends.get("doc-2")!.text()).toBe("");
    expect(backends.get("doc-1")!.text()).toBe("あいう");

    await select("doc-1");
    menu.send(MENU_UNDO);
    await flush();
    expect(backends.get("doc-1")!.text()).toBe("");
  });

  it("文書あてのイベントはその文書のタブだけに届け、帯はそのタブを選んでいるときだけ出す（SYNC-013）", async () => {
    const { menu, win, select, flushed, tab } = await setupTabs();
    const message = "保存できません: 書き込みの権限がありません";

    menu.send(DOCUMENT_SAVE_STATUS, { documentId: "doc-1", dirty: true, error: message });
    menu.send(DOCUMENT_FLUSH, { documentId: "doc-2" });
    await flush();

    expect(saveBanner(win)?.textContent).toBe(message);
    expect(flushed.mock.calls).toEqual([["doc-2", true]]);
    await select("doc-2");
    expect(saveBanner(win)).toBeNull();
    expect(win.layout.element.textContent).not.toContain(message);
    await select("doc-1");
    expect(saveBanner(win)?.textContent).toBe(message);
    expect(tab("doc-2").parts.banners.childElementCount).toBe(0);
  });

  it("名前・場所の変更を追いかけたら、新しいファイル名の通知を 3 秒出し、選んでいないタブでは出さない", async () => {
    const { menu, timers, win } = await setupTabs();

    menu.send(DOCUMENT_FOLLOWED, { documentId: "doc-2", name: "c.md" });
    expect(toast(win)?.hidden).toBe(true);
    menu.send(DOCUMENT_FOLLOWED, { documentId: "doc-1", name: "b.md" });
    expect(toast(win)?.hidden).toBe(false);
    expect(toast(win)?.textContent).toBe(followedMessage("b.md"));
    expect(toast(win)?.textContent).toBe("ファイルの名前または場所が変わりました: b.md");
    expect(win.layout.banners.childElementCount).toBe(0);
    await timers.advance(FOLLOWED_NOTICE_MS);
    await timers.advance(NOTICE_FADE_MS);
    expect(toast(win)?.hidden).toBe(true);
  });

  it("選んでいないタブの文書に外部の変更を取り込んでも通知は出さない", async () => {
    const { menu, win } = await setupTabs();

    menu.send(DOCUMENT_IMPORTED, { documentId: "doc-2" });
    expect(toast(win)?.hidden).toBe(true);
    menu.send(DOCUMENT_IMPORTED, { documentId: "doc-1" });
    expect(toast(win)?.hidden).toBe(false);
  });

  it("右の欄の出す・隠すはタブを切り替えても変えず、中身は選んでいるタブのものにする（APP-050）", async () => {
    const { menu, win, select, tab } = await setupTabs();

    menu.send(MENU_AGENT_EDITS);
    await select("doc-2");

    expect(win.layout.side.hidden).toBe(false);
    expect(win.layout.side.querySelector(".document-side-body")!.firstElementChild).toBe(
      tab("doc-2").parts.side,
    );
    expect(win.layout.statusBar.firstElementChild).toBe(tab("doc-2").parts.statusBar);
  });

  it("セッションの変化は、本体が付けた色のまま、すべてのタブの文書に届く（AGENT-029・AGENT-058）", async () => {
    const { menu, tab } = await setupTabs();

    menu.send(AGENT_SESSION_STARTED, session("s1", "A", undefined, "#2563eb"));
    menu.send(AGENT_SESSION_STARTED, session("s2", "B", undefined, "#dc2626"));

    for (const id of ["doc-1", "doc-2"]) {
      expect(
        tab(id)
          .agentEdits.store.connected()
          .map((s) => [s.name, s.color]),
      ).toEqual([
        ["A", "#2563eb"],
        ["B", "#dc2626"],
      ]);
    }
  });

  describe("選んでいないタブの印", () => {
    const tabElement = (root: HTMLElement, name: string) =>
      Array.from(root.querySelectorAll<HTMLElement>('.document-tab-bar [role="tab"]')).find((t) =>
        t.getAttribute("aria-label")?.startsWith(name),
      )!;
    const mark = (root: HTMLElement, name: string) => {
      const dot = tabElement(root, name).querySelector<HTMLElement>(".tab-agent-mark")!;
      return dot.hidden ? null : { color: dot.style.backgroundColor, tooltip: dot.title };
    };
    const edit = (
      backends: Awaited<ReturnType<typeof setupTabs>>["backends"],
      documentId: string,
      options: Parameters<typeof agentEdit>[4] = {},
    ) => ({
      ...agentEdit(backends.get(documentId)!.doc.getText("content"), 0, 0, "追加", options),
      documentId,
    });

    it("選んでいないタブの文書に編集が入ったら名前の左に色の丸を出し、選んだら消す（AGENT-039）", async () => {
      const { root, menu, backends, select } = await setupTabs();

      menu.send(AGENT_EDIT_ADDED, edit(backends, "doc-2"));
      await flush();

      expect(mark(root, "b.md")).toEqual({
        color: "rgb(37, 99, 235)",
        tooltip: "claude-code が編集しました",
      });
      expect(tabElement(root, "b.md").getAttribute("aria-label")).toBe(
        "b.md エージェントの編集あり",
      );
      await select("doc-2");
      expect(mark(root, "b.md")).toBeNull();
      expect(tabElement(root, "b.md").getAttribute("aria-label")).toBe("b.md");
    });

    it("選んでいるタブの文書への編集では出さない（AGENT-040）", async () => {
      const { root, menu, backends } = await setupTabs();

      menu.send(AGENT_EDIT_ADDED, edit(backends, "doc-1"));
      await flush();

      expect(mark(root, "a.md")).toBeNull();
      expect(mark(root, "b.md")).toBeNull();
    });

    it("同じ文書に続けて編集が入ったら、最後に編集したエージェントの色にする（AGENT-041）", async () => {
      const { root, menu, backends } = await setupTabs();
      menu.send(AGENT_SESSION_STARTED, session("a", "A", undefined, "#2563eb"));
      menu.send(AGENT_SESSION_STARTED, session("b", "B", undefined, "#dc2626"));

      menu.send(
        AGENT_EDIT_ADDED,
        edit(backends, "doc-2", { sessionId: "a", agentName: "A", color: "#2563eb" }),
      );
      menu.send(
        AGENT_EDIT_ADDED,
        edit(backends, "doc-2", { sessionId: "b", agentName: "B", color: "#dc2626" }),
      );
      await flush();

      expect(mark(root, "b.md")).toEqual({
        color: "rgb(220, 38, 38)",
        tooltip: "B が編集しました",
      });
    });

    it("セッションが終わっても残し、タブを閉じたら忘れる（AGENT-042）", async () => {
      const { root, menu, backends, tabs } = await setupTabs();
      menu.send(AGENT_EDIT_ADDED, edit(backends, "doc-2"));
      await flush();

      menu.send(AGENT_SESSION_ENDED, session("s1", "claude-code"));
      await flush();
      expect(mark(root, "b.md")).not.toBeNull();

      const state = tabs.state();
      tabs.change({ tabs: state.tabs.slice(0, 1), selected: "doc-1" });
      await flush();
      tabs.change({ tabs: state.tabs, selected: "doc-1" });
      await flush();
      expect(mark(root, "b.md")).toBeNull();
    });

    it("アプリの外の編集は灰色の丸にし、未保存の印と一緒に出す（AGENT-043）", async () => {
      const { root, menu, backends, tabs } = await setupTabs();
      tabs.change({
        tabs: [tabInfo("doc-1", "a.md"), { ...tabInfo("doc-2", "b.md"), dirty: true }],
      });
      await flush();

      menu.send(
        AGENT_EDIT_ADDED,
        edit(backends, "doc-2", { sessionId: null, agentName: "アプリの外", external: true }),
      );
      await flush();

      expect(mark(root, "b.md")).toEqual({
        color: "rgb(75, 85, 99)",
        tooltip: "アプリの外で変更されました",
      });
      const b = tabElement(root, "b.md");
      expect(b.hasAttribute("data-dirty")).toBe(true);
      expect(b.getAttribute("aria-label")).toBe("b.md 未保存 エージェントの編集あり");
    });
  });

  it("なくなったタブの文書は捨て、選んでいるタブを出し直す（APP-039）", async () => {
    const { root, tabs, win, tab } = await setupTabs();
    const closed = tab("doc-1");
    const destroy = vi.spyOn(closed.doc, "destroy");

    tabs.change({ tabs: [tabInfo("doc-2", "b.md")], selected: "doc-2" });
    await flush();

    expect(destroy).toHaveBeenCalled();
    expect(win.tabs.map((t) => t.documentId)).toEqual(["doc-2"]);
    expect(root.querySelectorAll('.document-tab-bar [role="tab"]')).toHaveLength(1);
    expect(root.querySelector(".cm-content")!.textContent).toBe("二");
  });

  it("新しく増えたタブの文書を作って選ぶ。古い通知は捨てる", async () => {
    const { tabs, win } = await setupTabs({ "doc-1": "一\n", "doc-2": "二\n", "doc-3": "三\n" });
    const state = tabs.state();
    tabs.change({ tabs: state.tabs.slice(0, 2), selected: "doc-1" });
    await flush();
    expect(win.tabs).toHaveLength(2);

    tabs.change({ tabs: state.tabs, selected: "doc-3" });
    await flush();
    await win.applyTabs({ ...state, revision: 0, selected: "doc-1" });

    expect(win.tabs.map((t) => t.documentId)).toEqual(["doc-1", "doc-2", "doc-3"]);
    expect(win.info.name).toBe("c.md");
  });

  it("Cmd+1〜Cmd+9・Cmd+Shift+]・Cmd+Shift+[ を本体への頼みにする（APP-042）", async () => {
    const { tabs } = await setupTabs();

    for (const init of [
      { key: "2", code: "Digit2", metaKey: true },
      { key: "}", code: "BracketRight", metaKey: true, shiftKey: true },
      { key: "{", code: "BracketLeft", metaKey: true, shiftKey: true },
      { key: "2", code: "Digit2", ctrlKey: true },
    ]) {
      window.dispatchEvent(new KeyboardEvent("keydown", { ...init, bubbles: true }));
    }

    expect(tabs.calls).toEqual([
      ["selectNumber", 2],
      ["step", true],
      ["step", false],
    ]);
  });
});

describe("表の文書", () => {
  const FRUITS = "名前,数\nりんご,3\n";
  const cell = (win: DocumentWindow, address: string) =>
    win.layout.editor.querySelector<HTMLElement>(`.table-cell[data-cell="${address}"]`);
  const selectedCell = (win: DocumentWindow) =>
    win.layout.editor.querySelector<HTMLElement>('.table-cell[aria-selected="true"]')?.dataset.cell;
  /**
   * 表を出し、テキストのエディタを隠している（TABLE-039）。CodeMirror の基本のテーマの `display: flex !important` に
   * 負けないよう、important で隠す。
   */
  const tableShown = (win: DocumentWindow) =>
    win.selected.table?.element.hidden === false &&
    win.editor.view.dom.style.display === "none" &&
    win.editor.view.dom.style.getPropertyPriority("display") === "important";

  it("表の文書は表で表示で開き、本体に出し方を知らせる。テキストの文書は null（TABLE-020）", async () => {
    const { win, viewMenu, select } = await setupTabs({ "doc-1": FRUITS, "doc-2": "# x\n" }, [
      "a.csv",
      "a.md",
    ]);
    expect(tableShown(win)).toBe(true);
    expect(cell(win, "A1")?.textContent).toBe("名前");
    expect(viewMenu).toHaveBeenLastCalledWith("table");
    await select("doc-2");
    expect(win.selected.viewMode).toBeNull();
    expect(viewMenu).toHaveBeenLastCalledWith(null);
  });

  it("正本の内容が届いたら列の最初の幅を中身で決め、テキストで表示と行き来しても幅を保つ（TABLE-040）", async () => {
    const { win, menu } = await setupTabs({ "doc-1": FRUITS, "doc-2": "" }, ["a.csv", "b.md"]);
    const table = win.selected.table!;
    await win.selected.synced;
    // canvas のない単体テストでは文字の幅が 0 になり、値のある列は最初の幅の下限の 60px になる。
    expect(table.columnWidth(0)).toBe(60);
    expect(table.columnWidth(1)).toBe(60);
    expect(table.columnWidth(2)).toBe(120);
    table.setColumnWidth(0, 200);
    menu.send(MENU_VIEW_TEXT);
    menu.send(MENU_VIEW_TABLE);
    expect(table.columnWidth(0)).toBe(200);
  });

  it("メニューの「テキストで表示」「表で表示」で切り替え、カーソルとセルを引き継ぐ（TABLE-020）", async () => {
    const { win, menu, viewMenu } = await setupTabs({ "doc-1": FRUITS, "doc-2": "" }, [
      "a.csv",
      "b.md",
    ]);
    win.selected.table!.select({ row: 1, column: 1 });

    menu.send(MENU_VIEW_TEXT);
    expect(win.selected.viewMode).toBe("text");
    expect(tableShown(win)).toBe(false);
    expect(win.editor.view.state.selection.main.head).toBe(9);
    expect(viewMenu).toHaveBeenLastCalledWith("text");

    win.editor.view.dispatch({ selection: { anchor: 4 } });
    menu.send(MENU_VIEW_TABLE);
    expect(tableShown(win)).toBe(true);
    expect(selectedCell(win)).toBe("B1");
    expect(viewMenu).toHaveBeenLastCalledWith("table");
  });

  it("下端の欄に、表で表示しているときは選んでいるセルの番地を、テキストで表示に戻したら行と列を出す（APP-094）", async () => {
    const { win, menu } = await setupTabs({ "doc-1": "a,b\n1,2\n", "doc-2": "" }, [
      "t.csv",
      "b.md",
    ]);
    const cursor = () => win.layout.statusBar.querySelector(".cursor-status")?.textContent;
    expect(cursor()).toBe("セル A1");
    win.selected.table!.select({ row: 1, column: 1 });
    expect(cursor()).toBe("セル B2");
    win.selected.table!.select({ row: 0, column: 0 });
    expect(cursor()).toBe("セル A1");
    win.selected.table!.select({ row: 1, column: 1 });
    menu.send(MENU_VIEW_TEXT);
    expect(cursor()).toBe("行 2、列 3");
  });

  it("表で表示している間の「取り消す」は表で確定したものを戻す", async () => {
    const { win, menu, backends } = await setupTabs({ "doc-1": FRUITS, "doc-2": "" }, [
      "a.csv",
      "b.md",
    ]);
    const input = win.layout.editor.querySelector<HTMLTextAreaElement>(".table-input")!;
    win.selected.table!.select({ row: 1, column: 1 });
    input.value = "5";
    input.dispatchEvent(new Event("input"));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    await flush();
    expect(backends.get("doc-1")!.text()).toBe("名前,数\nりんご,5\n");
    menu.send(MENU_UNDO);
    await flush();
    expect(backends.get("doc-1")!.text()).toBe(FRUITS);
    expect(selectedCell(win)).toBe("B2");
  });

  it("行の番号のメニューを本体に出させ、選ばれた項目のイベントで選んでいるタブの表に行を入れる（TABLE-031）", async () => {
    const { win, menu, backends, contextMenu } = await setupTabs(
      { "doc-1": FRUITS, "doc-2": FRUITS },
      ["a.csv", "b.csv"],
    );
    const header = [...win.layout.editor.querySelectorAll(".table-row-header")].find(
      (h) => h.textContent === "1",
    )!;
    header.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    expect(contextMenu).toHaveBeenCalledTimes(1);
    const items = contextMenu.mock.calls[0][0];
    expect(items.map((i) => i.label)).toEqual(["上に 1 行挿入", "下に 1 行挿入", "行を削除"]);
    menu.send(TABLE_CONTEXT_MENU, { id: items[1].id });
    await flush();
    expect(backends.get("doc-1")!.text()).toBe("名前,数\n,\nりんご,3\n");
    expect(backends.get("doc-2")!.text()).toBe(FRUITS);
    expect(selectedCell(win)).toBe("A2");
  });

  it("エージェントの編集をセルに出し、一覧の行を押すとその範囲の始まりを含むセルを選ぶ（TABLE-036・TABLE-037）", async () => {
    const { win, menu, backends } = await setupTabs({ "doc-1": FRUITS, "doc-2": "" }, [
      "a.csv",
      "b.md",
    ]);
    menu.send(AGENT_SESSION_STARTED, session("s1", "claude-code"));
    const edit = agentEdit(backends.get("doc-1")!.doc.getText("content"), 5, 3, "みかん", {
      tool: "replace_text",
    });
    await flush();
    menu.send(AGENT_EDIT_ADDED, { ...edit, documentId: "doc-1" });
    expect(cell(win, "A2")?.textContent).toBe("みかん");
    expect(cell(win, "A2")?.style.backgroundColor).toBe(
      "rgba(37, 99, 235, var(--agent-highlight-alpha, 0.18))",
    );
    win.selected.table!.select({ row: 0, column: 1 });
    expect(selectedCell(win)).toBe("B1");
    win.layout.side.querySelector<HTMLElement>(".agent-edits-row")!.click();
    expect(selectedCell(win)).toBe("A2");
  });

  it("閉じない引用符の帯を出し、「テキストで表示」で消え、表で表示に戻ると出る（TABLE-021）", async () => {
    const { win, menu } = await setupTabs({ "doc-1": 'a,b\n"c,d\n', "doc-2": "" }, [
      "bad.csv",
      "b.md",
    ]);
    const unclosed = () => banner(win, UNCLOSED_QUOTE_BANNER_ID);
    expect(unclosed()?.textContent).toContain(unclosedQuoteMessage(2));
    expect(unclosedQuoteMessage(2)).toBe(
      "2 行目の引用符が閉じていないため、表が崩れて見えることがあります",
    );
    const button = unclosed()!.querySelector("button")!;
    expect(button.textContent).toBe(SHOW_TEXT_LABEL);
    button.click();
    expect(win.selected.viewMode).toBe("text");
    expect(unclosed()).toBeNull();
    menu.send(MENU_VIEW_TABLE);
    expect(unclosed()).not.toBeNull();
  });

  it("出し方と選んでいるセルはタブごとに保ち、閉じて開き直すと表で A1（TABLE-027）", async () => {
    const { win, menu, select, tabs, tab } = await setupTabs({ "doc-1": FRUITS, "doc-2": FRUITS }, [
      "a.csv",
      "b.csv",
    ]);
    tab("doc-1").table!.select({ row: 1, column: 1 });
    await select("doc-2");
    menu.send(MENU_VIEW_TEXT);
    await select("doc-1");
    expect(tableShown(win)).toBe(true);
    expect(selectedCell(win)).toBe("B2");
    await select("doc-2");
    expect(win.selected.viewMode).toBe("text");

    tabs.change({ tabs: [tabInfo("doc-1", "a.csv")], selected: "doc-1" });
    await flush();
    tabs.change({
      tabs: [tabInfo("doc-1", "a.csv"), tabInfo("doc-2", "b.csv")],
      selected: "doc-2",
    });
    await flush();
    await flush();
    expect(win.selected.viewMode).toBe("table");
    expect(selectedCell(win)).toBe("A1");
  });

  it("「別の場所に保存」で表の文書でなくなったらテキストで、表の文書になったら表で出す（TABLE-028）", async () => {
    const { win, tabs, viewMenu } = await setupTabs({ "doc-1": FRUITS, "doc-2": "" }, [
      "a.csv",
      "c.md",
    ]);
    tabs.change({ tabs: [tabInfo("doc-1", "a.md"), tabInfo("doc-2", "c.md")] });
    await flush();
    expect(win.selected.viewMode).toBeNull();
    expect(win.editor.view.dom.style.display).toBe("");
    expect(viewMenu).toHaveBeenLastCalledWith(null);

    tabs.change({ tabs: [tabInfo("doc-1", "a.csv"), tabInfo("doc-2", "c.md")] });
    await flush();
    expect(win.selected.viewMode).toBe("table");
    expect(tableShown(win)).toBe(true);
  });
});

describe("プレビュー", () => {
  const pane = (win: DocumentWindow) => win.selected.preview.pane;

  it("Markdown の文書ではメニューで横に出し、もう一度選ぶと消す。出し方を本体に知らせる（PREVIEW-001）", async () => {
    const { win, menu, previewMenu } = await setupTabs({
      "doc-1": "# 見出し\n\n**強調** と [リンク](https://example.com)\n",
      "doc-2": "",
    });
    expect(previewMenu).toHaveBeenLastCalledWith("editor");
    expect(pane(win).hidden).toBe(true);

    menu.send(MENU_PREVIEW_SPLIT);
    expect(win.selected.previewMode).toBe("split");
    expect(previewMenu).toHaveBeenLastCalledWith("split");
    expect(pane(win).hidden).toBe(false);
    expect(win.layout.editor.dataset.preview).toBe("split");
    expect(pane(win).querySelector("h1")?.textContent).toBe("見出し");
    expect(pane(win).querySelector("strong")?.textContent).toBe("強調");
    expect(pane(win).querySelector("a")?.textContent).toBe("リンク");

    menu.send(MENU_PREVIEW_SPLIT);
    expect(win.selected.previewMode).toBe("editor");
    expect(previewMenu).toHaveBeenLastCalledWith("editor");
    expect(pane(win).hidden).toBe(true);
    expect(win.layout.editor.dataset.preview).toBeUndefined();
  });

  it("名称未設定の文書ではプレビューを出せる（PREVIEW-037）", async () => {
    const { win, menu } = await setup("# 見出し\n", { name: "名称未設定", path: null });
    expect(win.selected.previewMode).toBe("editor");

    menu.send(MENU_PREVIEW_SPLIT);
    expect(win.selected.previewMode).toBe("split");
    expect(pane(win).hidden).toBe(false);
  });

  it("Markdown でない文書では出せず、本体には null を知らせる（PREVIEW-002）", async () => {
    const { win, menu, previewMenu, select } = await setupTabs({ "doc-1": "a\n", "doc-2": "b\n" }, [
      "c.txt",
      "A.MD",
    ]);
    expect(previewMenu).toHaveBeenLastCalledWith(null);
    menu.send(MENU_PREVIEW_SPLIT);
    expect(win.selected.previewMode).toBeNull();
    expect(pane(win).hidden).toBe(true);

    await select("doc-2");
    expect(previewMenu).toHaveBeenLastCalledWith("editor");
  });

  it("出し方はタブごとに保つ（PREVIEW-003）", async () => {
    const { win, menu, previewMenu, select } = await setupTabs({
      "doc-1": "# a\n",
      "doc-2": "# b\n",
    });
    menu.send(MENU_PREVIEW_SPLIT);
    await select("doc-2");
    expect(win.selected.previewMode).toBe("editor");
    expect(previewMenu).toHaveBeenLastCalledWith("editor");
    expect(pane(win).hidden).toBe(true);

    await select("doc-1");
    expect(win.selected.previewMode).toBe("split");
    expect(previewMenu).toHaveBeenLastCalledWith("split");
    expect(pane(win).hidden).toBe(false);
    expect(pane(win).querySelector("h1")?.textContent).toBe("a");
  });

  it("正本の変更を、描き直しの間隔のあとにプレビューに出す（PREVIEW-004）", async () => {
    const { win, menu, backends, timers } = await setupTabs({ "doc-1": "# a\n", "doc-2": "" });
    menu.send(MENU_PREVIEW_SPLIT);
    const canonical = backends.get("doc-1")!.doc.getText("content");
    canonical.insert(canonical.length, "\n## 追加\n");
    await flush();
    expect(pane(win).querySelector("h2")).toBeNull();

    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(pane(win).querySelector("h2")?.textContent).toBe("追加");
  });

  it("選んでいないタブの文書は描かず、選んだときにその時点の内容で描く", async () => {
    const { win, menu, backends, timers, select } = await setupTabs({
      "doc-1": "# a\n",
      "doc-2": "",
    });
    menu.send(MENU_PREVIEW_SPLIT);
    await select("doc-2");
    const canonical = backends.get("doc-1")!.doc.getText("content");
    canonical.insert(canonical.length, "\n## 追加\n");
    await timers.advance(RENDER_DEBOUNCE_MS);
    expect(win.tabs[0].preview.pane.querySelector("h2")).toBeNull();

    await select("doc-1");
    expect(pane(win).querySelector("h2")?.textContent).toBe("追加");
  });

  it("「プレビューだけ」ではエディタを隠し、「コメントを追加」を押せず、戻すとカーソルを保つ（PREVIEW-007）", async () => {
    const { win, menu, previewMenu, commentTarget } = await setupTabs({
      "doc-1": "一行目\n二行目\n",
      "doc-2": "",
    });
    const view = win.editor.view;
    view.dispatch({ selection: { anchor: 4, head: 6 } });
    expect(commentTarget).toHaveBeenLastCalledWith(true);

    menu.send(MENU_PREVIEW_ONLY);
    expect(win.selected.previewMode).toBe("only");
    expect(previewMenu).toHaveBeenLastCalledWith("only");
    expect(view.dom.style.display).toBe("none");
    expect(pane(win).hidden).toBe(false);
    expect(win.selected.preview.separator.hidden).toBe(true);
    expect(commentTarget).toHaveBeenLastCalledWith(false);
    expect(document.activeElement).toBe(pane(win));

    menu.send(MENU_PREVIEW_ONLY);
    expect(win.selected.previewMode).toBe("editor");
    expect(view.dom.style.display).toBe("");
    expect(view.state.selection.main.from).toBe(4);
    expect(view.state.selection.main.to).toBe(6);
    expect(commentTarget).toHaveBeenLastCalledWith(true);
  });

  it("「プレビューだけ」では下端の欄に行と列を出さず、改行コードと文字コードは出す（APP-095）", async () => {
    const { win, menu, select } = await setupTabs({ "doc-1": "# 見出し\n", "doc-2": "二\n" });
    const status = () => win.layout.statusBar;
    const cursor = () => status().querySelector<HTMLElement>(".cursor-status")!;
    menu.send(MENU_PREVIEW_ONLY);
    expect(cursor().hidden).toBe(true);
    expect(status().querySelector(".line-ending-status")?.textContent).toBe("LF");
    expect(status().querySelector(".encoding-status")?.textContent).toBe("UTF-8");

    // ほかのタブはそのタブの出し方で出す。
    await select("doc-2");
    expect(cursor().hidden).toBe(false);
    await select("doc-1");
    expect(cursor().hidden).toBe(true);

    menu.send(MENU_PREVIEW_ONLY);
    expect(cursor().hidden).toBe(false);
    expect(cursor().textContent).toBe("行 1、列 1");
  });

  it("「プレビューだけ」で「エージェントの編集」の一覧の行を押しても、エディタの選択を変えない（PREVIEW-007）", async () => {
    const { win, menu, backends } = await setupTabs({
      "doc-1": "一行目\n二行目\n三行目\n",
      "doc-2": "",
    });
    menu.send(AGENT_SESSION_STARTED, session("s1", "claude-code"));
    const edit = agentEdit(backends.get("doc-1")!.doc.getText("content"), 8, 3, "参行目", {
      tool: "replace_text",
    });
    await flush();
    menu.send(AGENT_EDIT_ADDED, { ...edit, documentId: "doc-1" });
    const view = win.editor.view;
    view.dispatch({ selection: { anchor: 4, head: 6 } });

    menu.send(MENU_PREVIEW_ONLY);
    win.layout.side.querySelector<HTMLElement>(".agent-edits-row")!.click();
    expect(view.state.selection.main.from).toBe(4);
    expect(view.state.selection.main.to).toBe(6);
    expect(document.activeElement).not.toBe(view.contentDOM);

    menu.send(MENU_PREVIEW_ONLY);
    expect(view.state.selection.main.from).toBe(4);
    expect(view.state.selection.main.to).toBe(6);
  });

  it("「プレビューを横に表示」と「プレビューだけを表示」の間は直接移る", async () => {
    const { win, menu } = await setupTabs({ "doc-1": "# a\n", "doc-2": "" });
    menu.send(MENU_PREVIEW_SPLIT);
    menu.send(MENU_PREVIEW_ONLY);
    expect(win.selected.previewMode).toBe("only");
    menu.send(MENU_PREVIEW_SPLIT);
    expect(win.selected.previewMode).toBe("split");
  });

  it("「別の場所に保存」で Markdown でなくなったら「エディタだけ」に戻し、null を知らせる（PREVIEW-018）", async () => {
    const { win, menu, tabs, previewMenu } = await setupTabs({ "doc-1": "# a\n", "doc-2": "" });
    menu.send(MENU_PREVIEW_ONLY);

    tabs.change({ tabs: [tabInfo("doc-1", "a.txt"), tabInfo("doc-2", "b.md")] });
    await flush();
    expect(win.selected.previewMode).toBeNull();
    expect(win.selected.preview.mode).toBe("editor");
    expect(pane(win).hidden).toBe(true);
    expect(win.editor.view.dom.style.display).toBe("");
    expect(previewMenu).toHaveBeenLastCalledWith(null);

    tabs.change({ tabs: [tabInfo("doc-1", "a.markdown"), tabInfo("doc-2", "b.md")] });
    await flush();
    expect(win.selected.previewMode).toBe("editor");
    expect(previewMenu).toHaveBeenLastCalledWith("editor");
  });
});

describe("プリント", () => {
  const setupPrint = async (contents: Record<string, string>, names: string[]) => {
    const print = vi.fn(async () => {});
    const frames: (() => void)[] = [];
    const env = await setupTabs(
      contents,
      names,
      { report: async () => {}, restore: async () => null },
      { print, requestFrame: (callback) => frames.push(callback) },
    );
    const printed = () => env.win.printRoot;
    const runFrames = () => frames.splice(0).forEach((callback) => callback());
    return { ...env, print, printed, runFrames };
  };

  it("選んでいるタブの未保存の内容をソースのまま入れ、描いてから本体に印刷を頼む（EDIT-016）", async () => {
    const { win, menu, print, printed, runFrames } = await setupPrint(
      { "doc-1": "# 見出し\n**強調**\n", "doc-2": "べつ\n" },
      ["a.md", "b.md"],
    );
    const view = win.editor.view;
    view.dispatch({
      changes: { from: view.state.doc.length, insert: "追記" },
      userEvent: "input.type",
    });

    menu.send(MENU_PRINT, { documentId: "doc-1" });

    const pre = printed().querySelector("pre.print-text");
    expect(pre?.textContent).toBe("# 見出し\n**強調**\n追記");
    expect(printed().textContent).not.toContain("べつ");
    expect(printed().querySelector(".cm-line, .cm-gutters")).toBeNull();
    expect(print).not.toHaveBeenCalled();
    runFrames();
    expect(print).toHaveBeenCalledTimes(1);
  });

  it("ほかのタブあての「プリント…」・名称変更の枠が出ているときは何もしない", async () => {
    const { menu, print, printed, runFrames } = await setupPrint(
      { "doc-1": "一\n", "doc-2": "二\n" },
      ["a.md", "b.md"],
    );
    menu.send(MENU_PRINT, { documentId: "doc-2" });
    runFrames();
    expect(printed().childElementCount).toBe(0);

    menu.send(MENU_RENAME, { documentId: "doc-1" });
    menu.send(MENU_PRINT, { documentId: "doc-1" });
    runFrames();
    expect(printed().childElementCount).toBe(0);
    expect(print).not.toHaveBeenCalled();
  });

  it("「プレビューだけ」はプレビューの中身を、「エディタとプレビュー」はソースだけを入れる（EDIT-019）", async () => {
    const { menu, printed } = await setupPrint({ "doc-1": "# 見出し\n**強調**\n", "doc-2": "" }, [
      "a.md",
      "b.md",
    ]);
    menu.send(MENU_PREVIEW_ONLY);
    menu.send(MENU_PRINT, { documentId: "doc-1" });
    expect(printed().querySelector(".print-preview h1")?.textContent).toBe("見出し");
    expect(printed().querySelector(".print-preview strong")?.textContent).toBe("強調");
    expect(printed().textContent).not.toContain("#");

    menu.send(MENU_PREVIEW_SPLIT);
    menu.send(MENU_PRINT, { documentId: "doc-1" });
    expect(printed().querySelector(".print-preview")).toBeNull();
    expect(printed().querySelector("pre.print-text")?.textContent).toBe("# 見出し\n**強調**\n");
  });

  it("表で表示のタブはすべての行と列を表に、テキストで表示ならソースを入れる（EDIT-020）", async () => {
    const extra = Array.from({ length: 100 }, (_, i) => `行${i},${i}\n`).join("");
    const content = `名前,メモ\nりんご,"赤い\n果物"\n${extra}`;
    const { menu, printed } = await setupPrint({ "doc-1": content, "doc-2": "" }, [
      "t.csv",
      "b.md",
    ]);
    menu.send(MENU_PRINT, { documentId: "doc-1" });
    const rows = printed().querySelectorAll("table.print-table tr");
    expect(rows.length).toBe(102);
    expect([...rows].every((row) => row.querySelectorAll("td").length === 2)).toBe(true);
    expect(rows[1].querySelectorAll("td")[1].textContent).toBe("赤い\n果物");
    expect(printed().querySelector("th, .table-cell")).toBeNull();

    menu.send(MENU_VIEW_TEXT);
    menu.send(MENU_PRINT, { documentId: "doc-1" });
    expect(printed().querySelector("table")).toBeNull();
    expect(printed().querySelector("pre.print-text")?.textContent).toBe(content);
  });
});

describe("ドロップの枠", () => {
  it("本体が送るファイルのドラッグの出入りで、エディタの場所の枠を出し入れする（FILE-215）", async () => {
    const { menu, win } = await setup("一\n");

    menu.send(DROP_TARGET, { active: true });
    expect(win.layout.element.dataset.dropTarget).toBe("true");

    menu.send(DROP_TARGET, { active: false });
    expect(win.layout.element.dataset.dropTarget).toBeUndefined();
  });
});

describe("名称変更の枠", () => {
  it("メニューの「名称変更…」で枠を出し、ほかを操作できなくし、Esc で閉じてエディタにフォーカスを戻す（FILE-171）", async () => {
    const { menu, win, view, renameDocument } = await setup("一\n");

    menu.send(MENU_RENAME, { documentId: "doc-1" });

    const dialog = win.renameDialog;
    expect(dialog).not.toBeNull();
    expect(dialog?.element.getAttribute("role")).toBe("dialog");
    expect(dialog?.input.value).toBe("a.md");
    expect(document.activeElement).toBe(dialog?.input);
    expect(win.layout.tabBar.hasAttribute("inert")).toBe(true);
    expect(win.layout.editor.hasAttribute("inert")).toBe(true);
    // 枠が出ている間は、メニューの「取り消す」などを選んでいるタブに効かせない。
    view.dispatch({ changes: { from: 0, insert: "人間" }, userEvent: "input.type" });
    menu.send(MENU_UNDO);
    expect(view.state.doc.toString()).toBe("人間一\n");

    dialog?.input.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));

    expect(win.renameDialog).toBeNull();
    expect(dialog?.element.isConnected).toBe(false);
    expect(win.layout.editor.hasAttribute("inert")).toBe(false);
    expect(document.activeElement).toBe(view.contentDOM);
    expect(renameDocument).not.toHaveBeenCalled();
  });

  it("「名称変更」で本体に頼み、理由の文が返れば枠を閉じずに出し、入力を変えたら消す（FILE-172）", async () => {
    const { menu, win, renameDocument } = await setup("一\n");
    renameDocument.mockResolvedValueOnce("“c.md” はすでにあります。別の名前にしてください。");
    menu.send(MENU_RENAME, { documentId: "doc-1" });
    const dialog = win.renameDialog;
    if (!dialog) throw new Error("枠が出ていない");
    dialog.input.value = "c.md";

    dialog.element.dispatchEvent(new Event("submit", { cancelable: true }));
    await flush();

    expect(renameDocument).toHaveBeenCalledWith("doc-1", "c.md");
    expect(win.renameDialog).toBe(dialog);
    const alert = dialog.element.querySelector<HTMLElement>('[role="alert"]');
    expect(alert?.hidden).toBe(false);
    expect(alert?.textContent).toBe("“c.md” はすでにあります。別の名前にしてください。");

    dialog.input.value = "A.md";
    dialog.input.dispatchEvent(new Event("input"));
    expect(alert?.hidden).toBe(true);

    dialog.element.dispatchEvent(new Event("submit", { cancelable: true }));
    await flush();

    expect(renameDocument).toHaveBeenLastCalledWith("doc-1", "A.md");
    expect(win.renameDialog).toBeNull();
  });
});

describe("tabShortcut", () => {
  const key = (init: Partial<KeyboardEvent>) => ({
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    key: "",
    code: "",
    ...init,
  });

  it("Cmd+数字は番号、Cmd+Shift+] と Cmd+Shift+[ は右と左（配列によらず）", () => {
    expect(tabShortcut(key({ metaKey: true, key: "1", code: "Digit1" }))).toEqual({ number: 1 });
    expect(tabShortcut(key({ metaKey: true, key: "9", code: "Digit9" }))).toEqual({ number: 9 });
    expect(tabShortcut(key({ metaKey: true, shiftKey: true, key: "]" }))).toEqual({
      forward: true,
    });
    expect(tabShortcut(key({ metaKey: true, shiftKey: true, code: "BracketLeft" }))).toEqual({
      forward: false,
    });
  });

  it("ほかのキーと組み合わせは扱わない", () => {
    expect(tabShortcut(key({ metaKey: true, key: "0", code: "Digit0" }))).toBeNull();
    expect(tabShortcut(key({ ctrlKey: true, key: "1", code: "Digit1" }))).toBeNull();
    expect(tabShortcut(key({ metaKey: true, altKey: true, key: "1" }))).toBeNull();
    expect(tabShortcut(key({ metaKey: true, key: "]" }))).toBeNull();
    expect(tabShortcut(key({ metaKey: true, key: "a" }))).toBeNull();
  });
});

describe("右の欄の切り替えとコメント", () => {
  const switcherTab = (win: DocumentWindow, name: string) =>
    Array.from(win.layout.switcher.querySelectorAll<HTMLElement>('[role="tab"]')).find(
      (el) => el.textContent === name,
    )!;
  const visiblePanel = (win: DocumentWindow) =>
    Array.from(
      win.layout.side.querySelectorAll<HTMLElement>('.document-side-body > [role="tabpanel"]'),
    ).find((el) => !el.hidden)!;

  it("「コメント」で右の欄を出し、もう一度で隠し、「エージェントの編集」を出しているときは切り替える（APP-068）", async () => {
    const { menu, win } = await setupTabs();

    menu.send(MENU_COMMENTS);
    expect(win.layout.side.hidden).toBe(false);
    expect(switcherTab(win, "コメント").getAttribute("aria-selected")).toBe("true");
    expect(visiblePanel(win).getAttribute("aria-label")).toBe("コメント");
    menu.send(MENU_COMMENTS);
    expect(win.layout.side.hidden).toBe(true);

    menu.send(MENU_AGENT_EDITS);
    menu.send(MENU_COMMENTS);
    expect(win.layout.side.hidden).toBe(false);
    expect(win.layout.sideMode).toBe("comments");
  });

  it("記録に chatPanel がないウィンドウ・新しいウィンドウのチャットの欄は、設定ファイルの値にする（APP-147・CHAT-034）", async () => {
    const restored: WindowRestoreState = {
      tabs: [],
      rightPane: null,
      sidebarWidth: null,
      expanded: [],
      chatPanel: null,
    };
    const chat = fakeChatBackend({ panel: { open: true, width: 420 } });
    const { win } = await setupTabs(
      undefined,
      undefined,
      { report: async () => {}, restore: async () => restored },
      { chat: chat.backend },
    );
    expect(win.chatPanel.open).toBe(true);
    expect(win.chatPanel.width).toBe(420);

    const closed = await setupTabs(undefined, undefined, undefined, {
      chat: fakeChatBackend().backend,
    });
    expect(closed.win.chatPanel.open).toBe(false);
    expect(closed.win.chatPanel.element.isConnected).toBe(false);
  });

  it("「コメント」を出しているときの「エージェントの編集」は隠さずに切り替え、もう一度で隠す（AGENT-038）", async () => {
    const { menu, win } = await setupTabs();

    menu.send(MENU_COMMENTS);
    menu.send(MENU_AGENT_EDITS);
    expect(win.layout.side.hidden).toBe(false);
    expect(switcherTab(win, "エージェントの編集").getAttribute("aria-selected")).toBe("true");
    expect(visiblePanel(win).textContent).toContain("エージェントの編集はまだありません");
    menu.send(MENU_AGENT_EDITS);
    expect(win.layout.side.hidden).toBe(true);
  });

  it("切り替えは tablist で、押すと中身を切り替え、隠して出し直すと前に出していた方を出す", async () => {
    const { menu, win } = await setupTabs();
    expect(win.layout.switcher.getAttribute("role")).toBe("tablist");
    expect(
      Array.from(win.layout.switcher.querySelectorAll('[role="tab"]'), (el) => el.textContent),
    ).toEqual(["エージェントの編集", "コメント"]);

    menu.send(MENU_AGENT_EDITS);
    switcherTab(win, "コメント").click();
    expect(win.layout.sideMode).toBe("comments");
    win.layout.setSideVisible(false);
    win.layout.setSideVisible(true);
    expect(visiblePanel(win).getAttribute("aria-label")).toBe("コメント");
  });

  it("「コメント」を選んだままタブを切り替えると、選んだタブのスレッドを出す（APP-067）", async () => {
    const { menu, win, select, tab } = await setupTabs({ "doc-1": "エー\n", "doc-2": "ビー\n" });
    tab("doc-1").comments.store.upsert(threadPayload(tab("doc-1").doc.getText("content"), 1, 0, 2));
    tab("doc-2").comments.store.upsert(threadPayload(tab("doc-2").doc.getText("content"), 2, 0, 2));

    menu.send(MENU_AGENT_EDITS);
    switcherTab(win, "コメント").click();
    await select("doc-2");

    expect(win.layout.side.hidden).toBe(false);
    expect(win.layout.sideMode).toBe("comments");
    expect(visiblePanel(win).querySelector(".comment-card .comment-quote")!.textContent).toBe(
      "ビー",
    );
    await select("doc-1");
    expect(visiblePanel(win).querySelector(".comment-card .comment-quote")!.textContent).toBe(
      "エー",
    );
  });

  it("2 つ目のウィンドウの右の欄は隠れていて、出すと「エージェントの編集」（APP-067）", async () => {
    await setupTabs();
    const { win } = await setupTabs();
    expect(win.layout.side.hidden).toBe(true);
    expect(win.layout.sideMode).toBe("agent-edits");
  });

  it("選んでいるタブで文字を選んだら「コメントを追加」を押せると本体に知らせ、メニューで入力欄を出す（COMMENT-019）", async () => {
    const { menu, win, commentTarget, tab } = await setupTabs({
      "doc-1": "古い文\n",
      "doc-2": "二\n",
    });
    expect(commentTarget).toHaveBeenLastCalledWith(false);
    const view = win.editor.view;

    view.dispatch({ selection: { anchor: 0, head: 3 } });
    expect(commentTarget).toHaveBeenLastCalledWith(true);
    menu.send(MENU_ADD_COMMENT);

    expect(win.layout.side.hidden).toBe(false);
    expect(win.layout.sideMode).toBe("comments");
    expect(tab("doc-1").comments.panel.composerOpen).toBe(true);
    expect(tab("doc-2").comments.panel.composerOpen).toBe(false);

    view.dispatch({ selection: { anchor: 1 } });
    expect(commentTarget).toHaveBeenLastCalledWith(false);
  });

  it("選択が空のときの「コメントを追加」では入力欄を出さない（COMMENT-019）", async () => {
    const { menu, win, tab } = await setupTabs();
    menu.send(MENU_ADD_COMMENT);
    expect(win.layout.side.hidden).toBe(true);
    expect(tab("doc-1").comments.panel.composerOpen).toBe(false);
  });

  it("エディタを右クリックすると、選択を変えずにコンテキストメニューを出す（COMMENT-019）", async () => {
    const { win, editorMenu } = await setupTabs({ "doc-1": "古い文\n", "doc-2": "二\n" });
    const view = win.editor.view;
    view.dispatch({ selection: { anchor: 0, head: 3 } });

    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true, button: 2 });
    view.contentDOM.dispatchEvent(down);
    view.contentDOM.dispatchEvent(
      new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2 }),
    );

    expect(down.defaultPrevented).toBe(true);
    expect(editorMenu).toHaveBeenLastCalledWith(true);
    expect(view.state.selection.main.from).toBe(0);
    expect(view.state.selection.main.to).toBe(3);
    view.dispatch({ selection: { anchor: 1 } });
    view.contentDOM.dispatchEvent(
      new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
    );
    expect(editorMenu).toHaveBeenLastCalledWith(false);
  });

  it("表で表示しているタブでは「コメントを追加」を押せない", async () => {
    const { win, commentTarget, select } = await setupTabs({ "doc-1": "一\n", "doc-2": "a,b\n" }, [
      "a.md",
      "b.csv",
    ]);
    win.editor.view.dispatch({ selection: { anchor: 0, head: 1 } });
    expect(commentTarget).toHaveBeenLastCalledWith(true);
    await select("doc-2");
    expect(win.selected.viewMode).toBe("table");
    expect(win.selected.canAddComment()).toBe(false);
    expect(commentTarget).toHaveBeenLastCalledWith(false);
  });
});

describe("フォルダのウィンドウ", () => {
  /** `notes` のフォルダのウィンドウ。タブは 0 個。 */
  async function setupFolder() {
    const menu = fakeListen();
    const backends = new Map([
      ["doc-1", fakeSyncBackend("一\n", { name: "a.md", path: "/x/notes/a.md" })],
    ]);
    const tabs = fakeTabsBackend([], null, { path: "/x/notes", name: "notes" });
    const viewMenu = vi.fn(async (_mode: string | null) => {});
    const previewMenu = vi.fn(async (_mode: string | null) => {});
    const commentTarget = vi.fn(async (_enabled: boolean) => {});
    const folders = {
      list: vi.fn(async (path: string) =>
        path === "/x/notes"
          ? [
              { name: "sub", kind: "folder" as const },
              { name: "a.md", kind: "file" as const },
            ]
          : [],
      ),
      watch: vi.fn(async (_paths: string[]) => {}),
      openFile: vi.fn(async (_path: string) => {}),
    };
    const root = document.createElement("div");
    document.body.append(root);
    const win = await mountDocumentWindow(root, {
      transport: (id) => backends.get(id)!.transport,
      listen: menu.listen,
      flushed: vi.fn(async () => {}),
      fileActions: () => ({
        saveInPlace: async () => {},
        saveAs: async () => {},
        useDisk: async () => {},
        keepMine: async () => {},
        dismissLineEndings: async () => {},
        reopen: async () => {},
      }),
      agentEdits: () => ({ connect: vi.fn(async () => ({ sessions: [], edits: [] })) }),
      comments: () => fakeCommentsBackend(() => win.doc.getText("content")).backend,
      commentTarget,
      agentEditTarget: async () => {},
      tabs: tabs.backend,
      viewMenu,
      previewMenu,
      folders,
    });
    windows.push(win);
    tabs.onChange((state) => void win.applyTabs(state));
    await win.synced;
    return { menu, tabs, root, win, folders, viewMenu, previewMenu, commentTarget };
  }

  it("タブが 0 個なら左端にサイドバーを置き、エディタの場所に案内を出して下端の欄には通知の一覧のボタンだけを出す（FOLDER-001・FOLDER-014・APP-102）", async () => {
    const { root, win, viewMenu, previewMenu } = await setupFolder();

    expect(win.sidebar).not.toBeNull();
    expect(win.layout.element.dataset.folder).toBe("true");
    expect(win.layout.element.firstElementChild).toBe(win.sidebar!.element);
    expect(win.layout.element.dataset.empty).toBe("true");
    expect(root.querySelector(".document-empty-message")!.textContent).toBe(
      "サイドバーからファイルを選んでください",
    );
    expect(root.querySelector(".cm-content")).toBeNull();
    expect([...win.layout.statusBar.children]).toEqual([win.noticeLog.button]);
    expect(win.layout.statusBar.textContent).toBe("通知");
    expect(root.querySelectorAll('.document-tab-bar [role="tab"]')).toHaveLength(0);
    expect(
      [...root.querySelectorAll('[role="treeitem"] .folder-row-name')].map((el) => el.textContent),
    ).toEqual(["sub", "a.md"]);
    expect(viewMenu).toHaveBeenLastCalledWith(null);
    expect(previewMenu).toHaveBeenLastCalledWith(null);
  });

  it("タブが 0 個でも通知の一覧のボタンを置き、押すと空の一覧の枠を出す（APP-102）", async () => {
    const { win } = await setupFolder();
    const button = win.noticeLog.button;
    expect(win.layout.statusBar.contains(button)).toBe(true);
    expect(button.textContent).toBe("通知");

    button.click();
    const panel = document.querySelector<HTMLElement>('[role="dialog"][aria-label="通知の一覧"]');
    expect(panel?.textContent).toBe("通知はありません");
    expect(document.activeElement).toBe(panel);
    panel!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(win.noticeLog.panel).toBeNull();
    expect(document.activeElement).toBe(button);

    button.click();
    win.layout.element
      .querySelector(".document-empty")!
      .dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(win.noticeLog.panel).toBeNull();
  });

  it("タブが開くとエディタを出して今の文書の行を強調し、全部閉じると案内に戻る（FOLDER-002・FOLDER-006）", async () => {
    const { tabs, root, win } = await setupFolder();

    tabs.change({ tabs: [tabInfo("doc-1", "a.md", "/x/notes/a.md")], selected: "doc-1" });
    await flush();
    await flush();
    expect(win.layout.element.dataset.empty).toBeUndefined();
    expect(root.querySelector(".document-empty-message")).toBeNull();
    expect(root.querySelector(".cm-content")!.textContent).toBe("一");
    const a = [...root.querySelectorAll<HTMLElement>('[role="treeitem"]')].find(
      (el) => el.dataset.path === "/x/notes/a.md",
    )!;
    expect(a.getAttribute("aria-selected")).toBe("true");

    tabs.change({ tabs: [], selected: null });
    await flush();
    expect(win.layout.element.dataset.empty).toBe("true");
    expect(root.querySelector(".cm-content")).toBeNull();
    expect(root.querySelector(".document-empty-message")).not.toBeNull();
    expect(
      [...root.querySelectorAll('[role="treeitem"]')].some(
        (el) => el.getAttribute("aria-selected") === "true",
      ),
    ).toBe(false);
  });

  it("本体の通知でサイドバーを隠す・出し、変わったフォルダを読み直す（FOLDER-007・FOLDER-004）", async () => {
    const { menu, win, folders } = await setupFolder();

    menu.send("folder-sidebar", { visible: false });
    expect(win.sidebar!.element.hidden).toBe(true);
    menu.send("folder-sidebar", { visible: true });
    expect(win.sidebar!.element.hidden).toBe(false);

    folders.list.mockClear();
    menu.send("folder-changed", { paths: ["/x/notes"] });
    await flush();
    expect(folders.list).toHaveBeenCalledWith("/x/notes");
  });

  it("フォルダのウィンドウでない文書のウィンドウにはサイドバーを置かない（FOLDER-012）", async () => {
    const { win } = await setup("一");
    expect(win.sidebar).toBeNull();
    expect(win.layout.element.dataset.folder).toBeUndefined();
    expect(win.layout.element.querySelector(".folder-sidebar")).toBeNull();
  });
});

describe("ウィンドウの復元", () => {
  const lines = (n: number) => Array.from({ length: n }, (_, i) => `行${i + 1}`).join("\n");

  it("開き直したタブの位置は、行の数・行の長さを超えれば最後の行・行の終わりにする（APP-076）", () => {
    const doc = {
      lines: 3,
      line: (n: number) =>
        [
          { from: 0, to: 3, text: "abc" },
          { from: 4, to: 6, text: "あ😀" },
          { from: 7, to: 7, text: "" },
        ][n - 1],
    };
    expect(restoredPosition(doc, 1, 3, 1)).toEqual({ anchor: 2, scrollTo: 0 });
    // 列は文字の数で数える（サロゲートペアも 1 文字）。
    expect(restoredPosition(doc, 2, 3, 2)).toEqual({ anchor: 7, scrollTo: 4 });
    expect(restoredPosition(doc, 2, 99, 1).anchor).toBe(7);
    expect(restoredPosition(doc, 50, 3, 40)).toEqual({ anchor: 7, scrollTo: 7 });
    expect(restoredPosition(doc, 0, 0, 0)).toEqual({ anchor: 0, scrollTo: 0 });
  });

  it("開き直したウィンドウでは、記録のカーソル・出し方・右の欄で出す（APP-076・APP-081）", async () => {
    const restored: WindowRestoreState = {
      tabs: [
        { documentId: "doc-1", cursorLine: 50, cursorColumn: 3, topLine: 40, view: "split" },
        { documentId: "doc-2", cursorLine: 2, cursorColumn: 1, topLine: 1, view: "text" },
      ],
      rightPane: "comments",
      sidebarWidth: null,
      expanded: [],
      chatPanel: { open: true, width: 420 },
    };
    const { win, tab } = await setupTabs(
      { "doc-1": lines(100), "doc-2": "a,b\nc,d\n" },
      ["a.md", "t.csv"],
      { report: async () => {}, restore: async () => restored },
    );

    const a = tab("doc-1");
    const head = a.editor.view.state.selection.main.head;
    const line = a.editor.view.state.doc.lineAt(head);
    expect([line.number, head - line.from + 1]).toEqual([50, 3]);
    expect(a.previewMode).toBe("split");
    expect(tab("doc-2").viewMode).toBe("text");
    expect(
      tab("doc-2").editor.view.state.doc.lineAt(tab("doc-2").editor.view.state.selection.main.head)
        .number,
    ).toBe(2);
    expect(win.layout.side.hidden).toBe(false);
    expect(win.layout.sideMode).toBe("comments");
    // チャットの欄も記録のとおりに出す（APP-147）。
    expect(win.chatPanel.open).toBe(true);
    expect(win.chatPanel.width).toBe(420);
    expect(win.chatPanel.element.parentElement).toBe(win.layout.element);
  });

  it("表示の状態が変わったら、まとめて本体に知らせる（APP-082）", async () => {
    const reports: WindowSessionState[] = [];
    const { timers, win, tab } = await setupTabs(undefined, undefined, {
      report: async (state) => {
        reports.push(state);
      },
      restore: async () => null,
    });
    await timers.advance(SESSION_REPORT_MS);
    reports.splice(0);

    const view = tab("doc-1").editor.view;
    view.dispatch({ selection: { anchor: 1 } });
    win.layout.setSideVisible(true);
    await timers.advance(SESSION_REPORT_MS - 1);
    expect(reports).toEqual([]);
    await timers.advance(1);
    expect(reports).toEqual([
      {
        tabs: [
          { documentId: "doc-1", cursorLine: 1, cursorColumn: 2, topLine: 1, view: "editor" },
          { documentId: "doc-2", cursorLine: 1, cursorColumn: 1, topLine: 1, view: "editor" },
        ],
        rightPane: "agentEdits",
        sidebarWidth: null,
        chatPanel: { open: false, width: 360 },
      },
    ]);
  });
});

describe("エージェントの編集のキーボードと読み上げ", () => {
  const press = (init: KeyboardEventInit) =>
    (document.activeElement ?? document.body).dispatchEvent(
      new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }),
    );
  const live = (win: DocumentWindow) => win.liveRegion.textContent;

  /** doc-1 の 1 行目の後ろと 2 行目の後ろに `claude-code` の編集を入れた、タブ 2 つのウィンドウ。 */
  async function withEdits() {
    const ctx = await setupTabs({ "doc-1": "一\n二\n", "doc-2": "三\n" });
    ctx.menu.send(AGENT_SESSION_STARTED, session("s1", "claude-code"));
    const text = ctx.backends.get("doc-1")!.doc.getText("content");
    const add = async (index: number, insert: string) => {
      const edit = agentEdit(text, index, 0, insert);
      await flush();
      ctx.menu.send(AGENT_EDIT_ADDED, { ...edit, documentId: "doc-1" });
      await flush();
    };
    return { ...ctx, add, view: ctx.tab("doc-1").editor.view };
  }

  it("読み上げの要素は見えない aria-live=polite で、ウィンドウに 1 つ（AGENT-049）", async () => {
    const { win, root } = await setupTabs();
    expect(root.querySelectorAll('[aria-live="polite"][role="status"]')).toHaveLength(1);
    expect(win.liveRegion.getAttribute("aria-live")).toBe("polite");
    expect(live(win)).toBe("");
  });

  it("選んでいるタブの文書への編集は 2 秒待って 1 回だけ読ませ、選んでいないタブへの編集は読ませない（AGENT-049・AGENT-050）", async () => {
    const { win, timers, add, select, menu, backends } = await withEdits();

    await add(2, "甲");
    await timers.advance(EDIT_ANNOUNCE_DELAY_MS - 100);
    expect(live(win)).toBe("");
    await timers.advance(100);
    expect(live(win)).toBe("claude-code が 2 行目を編集しました");

    await add(0, "乙");
    await add(0, "丙");
    await timers.advance(EDIT_ANNOUNCE_DELAY_MS);
    expect(live(win)).toBe("エージェントの編集が 2 件入りました");

    await select("doc-2");
    win.liveRegion.replaceChildren();
    await add(0, "丁");
    await timers.advance(EDIT_ANNOUNCE_DELAY_MS);
    expect(live(win)).toBe("");

    // 待っている間にほかのタブを選んだら、待っていた分は捨てる。
    const other = agentEdit(backends.get("doc-2")!.doc.getText("content"), 0, 0, "戊");
    await flush();
    menu.send(AGENT_EDIT_ADDED, { ...other, documentId: "doc-2" });
    await timers.advance(1000);
    await select("doc-1");
    await timers.advance(EDIT_ANNOUNCE_DELAY_MS);
    expect(live(win)).toBe("");
  });

  it("メニューの項目でカーソルの編集を確認済みにして読ませ、押せるかを本体に知らせる（AGENT-044）", async () => {
    const { win, menu, add, view, agentEditTarget } = await withEdits();
    await add(2, "追加の文");
    view.dispatch({ selection: { anchor: 3 } });
    await flush();
    expect(agentEditTarget).toHaveBeenLastCalledWith({ next: true, confirm: true, revert: true });

    menu.send(MENU_AGENT_EDIT_CONFIRM);
    await flush();

    expect(win.selected.agentEdits.store.edits()[0].status).toBe("確認済み");
    expect(live(win)).toBe("確認済みにしました");
    expect(agentEditTarget).toHaveBeenLastCalledWith({ next: false, confirm: false, revert: true });
  });

  it("Cmd+Option+Delete で変更済みの編集は取り消さずに理由を読ませる（AGENT-047）", async () => {
    const { win, add, view } = await withEdits();
    await add(2, "新しい文");
    view.dispatch({ changes: { from: 4, insert: "とても" } });
    await flush();
    view.dispatch({ selection: { anchor: 4 } });
    view.focus();

    press({ key: "Backspace", code: "Backspace", metaKey: true, altKey: true });
    await flush();

    expect(view.state.doc.toString()).toBe("一\n新しとてもい文二\n");
    expect(live(win)).toBe("この編集のあとに範囲が変わったため取り消せません");
  });

  it("表で表示しているときは、どの項目も押せない", async () => {
    const { agentEditTarget, menu, win } = await setupTabs({ "doc-1": "a,b\n", "doc-2": "" }, [
      "a.csv",
      "b.md",
    ]);
    menu.send(MENU_AGENT_EDIT_NEXT);
    expect(win.selected.viewMode).toBe("table");
    expect(agentEditTarget).toHaveBeenLastCalledWith({
      next: false,
      confirm: false,
      revert: false,
    });
  });

  it("Cmd+Shift+E で一覧を出すと最初の行に、隠すとエディタにフォーカスを移す。行がなければ動かさない（AGENT-052）", async () => {
    const { win, menu, add, view, select, tab } = await withEdits();
    await add(0, "古い方");
    await add(2, "新しい方");
    view.focus();

    menu.send(MENU_AGENT_EDITS);
    const items = () =>
      Array.from(win.layout.side.querySelectorAll<HTMLElement>(".agent-edits-item"));
    expect(win.layout.side.hidden).toBe(false);
    expect(document.activeElement).toBe(items()[0]);
    expect(items()[0].textContent).toContain("新しい方");

    items()[0].dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(view.hasFocus).toBe(true);
    expect(win.layout.side.hidden).toBe(false);

    menu.send(MENU_AGENT_EDITS);
    expect(win.layout.side.hidden).toBe(true);
    expect(view.hasFocus).toBe(true);

    await select("doc-2");
    const other = tab("doc-2").editor.view;
    other.focus();
    menu.send(MENU_AGENT_EDITS);
    expect(win.layout.side.hidden).toBe(false);
    expect(other.hasFocus).toBe(true);
  });

  it("F6・Shift+F6 で欄を配置の順に移り、Tab はエディタに残る（APP-098）", async () => {
    const { win, menu, view } = await setup("ab\n");
    const bannerButton = document.createElement("button");
    bannerButton.textContent = "帯のボタン";
    win.layout.showBanner("test", bannerButton, "warning");
    menu.send(MENU_AGENT_EDITS);
    view.focus();
    const sequence: (string | null)[] = [];
    const name = () => {
      const at = document.activeElement as HTMLElement;
      if (view.dom.contains(at)) return "editor";
      return at.getAttribute("role") === "tab"
        ? `tab:${at.textContent}`
        : at.className || at.textContent;
    };
    for (let i = 0; i < 5; i += 1) {
      press({ key: "F6" });
      sequence.push(name());
    }
    expect(sequence).toEqual([
      "tab:エージェントの編集",
      "encoding-status",
      expect.stringMatching(/^tab:a\.md/),
      "帯のボタン",
      "editor",
    ]);
    press({ key: "F6", shiftKey: true });
    expect(name()).toBe("帯のボタン");
    press({ key: "F6", shiftKey: true });
    expect(name()).toMatch(/^tab:a\.md/);
  });

  it("チャットの欄を出していると、F6 は右の欄の次に送る欄に移る（APP-148）", async () => {
    const { win, menu, view } = await setup("ab\n");
    menu.send(MENU_AGENT_EDITS);
    menu.send(MENU_CHAT);
    view.focus();
    const sequence: string[] = [];
    const name = () => {
      const at = document.activeElement as HTMLElement;
      if (view.dom.contains(at)) return "editor";
      if (at === win.chatPanel.composer.field) return "chat";
      return at.getAttribute("role") === "tab" ? `tab:${at.textContent}` : at.className;
    };
    for (let i = 0; i < 5; i += 1) {
      press({ key: "F6" });
      sequence.push(name());
    }
    expect(sequence).toEqual([
      "tab:エージェントの編集",
      "chat",
      "encoding-status",
      expect.stringMatching(/^tab:a\.md/),
      "editor",
    ]);
    for (const want of [
      "tab:a.md",
      "encoding-status",
      "chat",
      "tab:エージェントの編集",
      "editor",
    ]) {
      press({ key: "F6", shiftKey: true });
      expect(name()).toMatch(new RegExp(`^${want.replace(".", "\\.")}`));
    }
  });

  it("名称未設定の文書でも、F6 でタブ → エディタ → 押せない文字コードの要素の順に移る（APP-098）", async () => {
    const { win, view } = await setup("", { name: "名称未設定", path: null });
    const element = win.layout.statusBar.querySelector<HTMLElement>(".encoding-status");
    expect(element?.getAttribute("aria-disabled")).toBe("true");
    view.focus();
    press({ key: "F6" });
    expect(document.activeElement).toBe(element);
    press({ key: "F6" });
    expect(document.activeElement?.getAttribute("role")).toBe("tab");
    expect(document.activeElement?.textContent).toMatch(/^名称未設定/);
    press({ key: "F6" });
    expect(view.hasFocus).toBe(true);
  });
});

describe("通知の一覧", () => {
  const clock = () => () => new Date(2026, 10, 30, 9, 5);
  const rows = (win: DocumentWindow) =>
    [...(win.noticeLog.panel?.querySelectorAll('[role="listitem"]') ?? [])].map(
      (row) => row.textContent,
    );
  const press = (init: KeyboardEventInit) =>
    (document.activeElement ?? document.body).dispatchEvent(
      new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }),
    );

  it("出した通知の数をボタンに出し、押すと新しい順の一覧を出す（APP-101）", async () => {
    const { menu, timers, win } = await setupTabs({ "doc-1": "一\n" }, ["a.md"], undefined, {
      now: clock(),
      reducedMotion: () => true,
    });
    const button = win.noticeLog.button;
    expect(button.previousElementSibling?.className).toBe("agent-presence");
    expect(button.nextElementSibling?.textContent).toBe("行 1、列 1");

    menu.send(DOCUMENT_IMPORTED, { documentId: "doc-1" });
    await timers.advance(IMPORTED_NOTICE_MS);
    menu.send(DOCUMENT_IMPORTED, { documentId: "doc-1" });
    expect(button.textContent).toBe("通知（2）");

    button.click();
    expect(rows(win)).toEqual([`09:05 ${IMPORTED_MESSAGE}`, `09:05 ${IMPORTED_MESSAGE}`]);
    expect(button.textContent).toBe("通知");
    expect(button.getAttribute("aria-expanded")).toBe("true");

    menu.send(DOCUMENT_IMPORTED, { documentId: "doc-1" });
    expect(rows(win)).toHaveLength(3);
    expect(button.textContent).toBe("通知");
  });

  it("タブが 2 つ以上なら行の頭にファイル名を書き、出さなかった通知は入れない（APP-103）", async () => {
    const { menu, win } = await setupTabs(undefined, undefined, undefined, { now: clock() });

    menu.send(DOCUMENT_IMPORTED, { documentId: "doc-1" });
    menu.send(DOCUMENT_IMPORTED, { documentId: "doc-2" });
    expect(win.noticeLog.button.textContent).toBe("通知（1）");

    win.noticeLog.button.click();
    expect(rows(win)).toEqual([`09:05 a.md: ${IMPORTED_MESSAGE}`]);
  });

  it("タブを切り替えても枠は閉じず、中身も変えない", async () => {
    const { menu, win, select } = await setupTabs(undefined, undefined, undefined, {
      now: clock(),
    });
    menu.send(DOCUMENT_IMPORTED, { documentId: "doc-1" });
    win.noticeLog.button.click();

    await select("doc-2");
    expect(win.noticeLog.panel).not.toBeNull();
    expect(rows(win)).toEqual([`09:05 a.md: ${IMPORTED_MESSAGE}`]);
    expect(win.layout.statusBar.contains(win.noticeLog.button)).toBe(true);
  });

  it("新しいウィンドウの一覧は空（APP-105）", async () => {
    const first = await setupTabs({ "doc-1": "一\n" }, ["a.md"]);
    first.menu.send(DOCUMENT_IMPORTED, { documentId: "doc-1" });
    first.win.destroy();
    windows.splice(windows.indexOf(first.win), 1);

    const { win } = await setupTabs({ "doc-1": "一\n" }, ["a.md"]);
    expect(win.noticeLog.button.textContent).toBe("通知");
    win.noticeLog.button.click();
    expect(win.noticeLog.panel?.textContent).toBe("通知はありません");
  });

  it("枠を出しているときの F6 は、枠を閉じてから下端の欄の次の欄に移る", async () => {
    const { win } = await setupTabs({ "doc-1": "一\n" }, ["a.md"]);
    win.noticeLog.button.click();
    expect(document.activeElement).toBe(win.noticeLog.panel);

    press({ key: "F6" });
    expect(win.noticeLog.panel).toBeNull();
    expect(document.activeElement?.getAttribute("role")).toBe("tab");
    expect(document.activeElement?.textContent).toMatch(/^a\.md/);

    win.noticeLog.button.click();
    press({ key: "F6", shiftKey: true });
    expect(win.noticeLog.panel).toBeNull();
    expect(document.activeElement?.classList.contains("cm-content")).toBe(true);
  });
});

describe("チャットの欄", () => {
  /** 送る欄に `text` を打ったことにする（取り消しの履歴に入る形で）。 */
  const type = (field: HTMLTextAreaElement, text: string) => {
    field.focus();
    field.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText" }));
    field.value += text;
    field.dispatchEvent(new InputEvent("input", { inputType: "insertText" }));
  };

  it("メニューの「チャット」で出して送る欄にフォーカスを置き、もう一度で隠してエディタに戻す（CHAT-032）", async () => {
    const { win, menu, view } = await setup("ab\n");
    view.focus();
    expect(win.chatPanel.element.isConnected).toBe(false);

    menu.send(MENU_CHAT);
    expect(win.chatPanel.element.parentElement).toBe(win.layout.element);
    expect(win.chatPanel.element.querySelector(".chat-panel-title")?.textContent).toBe("チャット");
    expect(document.activeElement).toBe(win.chatPanel.composer.field);
    // 通知はチャットの欄の左に出す。
    expect(win.layout.element.style.getPropertyValue("--chat-panel-width")).toBe("360px");

    menu.send(MENU_CHAT);
    expect(win.chatPanel.element.isConnected).toBe(false);
    expect(view.hasFocus).toBe(true);
    expect(win.layout.element.style.getPropertyValue("--chat-panel-width")).toBe("0px");
  });

  it("出す・隠すと幅は設定ファイルに書き、ウィンドウの記録にも知らせる（CHAT-034）", async () => {
    const chat = fakeChatBackend();
    const { win, menu, timers } = await setup("ab\n", undefined, chat);
    menu.send(MENU_CHAT);
    win.chatPanel.separator.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft" }));
    expect(chat.state.savedPanels).toEqual([
      { open: true, width: 360 },
      { open: true, width: 370 },
    ]);
    await timers.advance(SESSION_REPORT_MS);
  });

  it("送る欄にフォーカスがあるときの取り消す・やり直すは送る欄に効き、エディタに戻すと文書に効く（APP-145）", async () => {
    const { win, menu, view, backend } = await setup("");
    view.dispatch({ changes: { from: 0, insert: "あいう" }, userEvent: "input.type" });
    await flush();
    menu.send(MENU_CHAT);
    const field = win.chatPanel.composer.field;
    type(field, "かきく");

    menu.send(MENU_UNDO);
    await flush();
    expect(field.value).toBe("");
    expect(backend.text()).toBe("あいう");
    menu.send(MENU_REDO);
    expect(field.value).toBe("かきく");

    view.focus();
    menu.send(MENU_UNDO);
    await flush();
    expect(backend.text()).toBe("");
    expect(field.value).toBe("かきく");
  });

  it("右の欄とチャットの欄は同時に出せ、並びはエディタ・右の欄・チャットの欄・下端の欄（CHAT-037）", async () => {
    const { win, menu } = await setup("ab\n");
    menu.send(MENU_CHAT);
    menu.send(MENU_AGENT_EDITS);
    const order = [...win.layout.element.children].map((c) => c.className);
    const at = (name: string) => order.indexOf(name);
    expect(at("document-side")).toBeGreaterThan(at("document-editor"));
    expect(at("chat-panel")).toBe(at("document-side") + 1);
    expect(at("document-status")).toBe(at("chat-panel") + 1);
    expect(win.layout.side.hidden).toBe(false);
    expect(win.chatPanel.open).toBe(true);
  });

  it("タブを切り替えても欄の出す・隠すと送る欄の文字は変えない", async () => {
    const { win, menu, select } = await setupTabs();
    menu.send(MENU_CHAT);
    win.chatPanel.composer.field.value = "打ちかけ";
    await select("doc-2");
    expect(win.chatPanel.open).toBe(true);
    expect(win.chatPanel.composer.field.value).toBe("打ちかけ");
  });
});

describe("エージェントに知らせる", () => {
  /** `古い文` を選ぶ（2 行目の 1〜3 文字目）。 */
  const selectOld = (view: DocumentWindow["editor"]["view"]) => {
    const from = view.state.doc.line(2).from;
    view.dispatch({ selection: { anchor: from, head: from + 3 } });
  };

  it("欄を出しているときは、選んでいる文書と範囲を送って履歴の一番下に足し、フォーカス・選択・打ちかけは変えない（CHAT-040）", async () => {
    const chat = fakeChatBackend();
    const { win, menu, view } = await setup("一\n古い文\n三\n", undefined, chat);
    chat.state.openDocuments = [{ documentId: "doc-1", name: "a.md", path: "/tmp/a.md" }];
    menu.send(MENU_CHAT);
    await win.chatPanel.loaded;
    win.chatPanel.composer.field.value = "打ちかけ";
    view.focus();
    selectOld(view);

    menu.send(MENU_NOTIFY_AGENT);
    await flush();

    expect(chat.state.notified).toEqual([
      {
        documentId: "doc-1",
        selection: { startLine: 2, startColumn: 1, endLine: 2, endColumn: 4, text: "古い文" },
      },
    ]);
    expect(chat.state.sent).toEqual([]);
    const last = win.chatPanel.history.log.lastElementChild as HTMLElement;
    expect(last.querySelector(".chat-author")?.textContent).toBe("あなた");
    expect(last.querySelector(".chat-text")?.textContent).toBe(
      "知らせました: a.md（2 行目を選択）",
    );
    expect(last.querySelector(".chat-receipt")?.textContent).toBe("未受け取り");
    expect(view.hasFocus).toBe(true);
    expect(view.state.sliceDoc(view.state.selection.main.from, view.state.selection.main.to)).toBe(
      "古い文",
    );
    expect(win.chatPanel.composer.field.value).toBe("打ちかけ");
    expect(toast(win)?.hidden).toBe(true);
  });

  it("送る欄にフォーカスがあっても、打ちかけの文字は送らずにエディタの範囲を知らせる", async () => {
    const chat = fakeChatBackend();
    const { win, menu, view } = await setup("一\n古い文\n三\n", undefined, chat);
    selectOld(view);
    menu.send(MENU_CHAT);
    win.chatPanel.composer.field.value = "打ちかけ";
    expect(document.activeElement).toBe(win.chatPanel.composer.field);

    menu.send(MENU_NOTIFY_AGENT);
    await flush();

    expect(chat.state.notified.map((n) => n.selection?.text)).toEqual(["古い文"]);
    expect(chat.state.sent).toEqual([]);
    expect(document.activeElement).toBe(win.chatPanel.composer.field);
    expect(win.chatPanel.composer.field.value).toBe("打ちかけ");
  });

  it("欄を隠しているときは欄を出さずに通知 エージェントに知らせました を出し、出すと履歴にある（CHAT-040）", async () => {
    const chat = fakeChatBackend();
    const { win, menu, view, timers } = await setup("一\n古い文\n三\n", undefined, chat);
    // カーソルだけなら範囲は null。
    view.dispatch({ selection: { anchor: 1 } });

    menu.send(MENU_NOTIFY_AGENT);
    await flush();

    expect(chat.state.notified).toEqual([{ documentId: "doc-1", selection: null }]);
    expect(win.chatPanel.open).toBe(false);
    expect(toast(win)?.hidden).toBe(false);
    expect(toast(win)?.textContent).toBe(NOTIFIED_MESSAGE);
    expect(NOTIFIED_MESSAGE).toBe("エージェントに知らせました");
    expect(win.noticeLog.button.textContent).toBe("通知（1）");
    await timers.advance(NOTIFY_NOTICE_MS);
    await timers.advance(NOTICE_FADE_MS);
    expect(toast(win)?.hidden).toBe(true);

    menu.send(MENU_CHAT);
    await win.chatPanel.loaded;
    const last = win.chatPanel.history.log.lastElementChild as HTMLElement;
    expect(last.querySelector(".chat-text")?.textContent).toMatch(/^知らせました: /);
  });

  it("本体がエラーを返すと 知らせられませんでした: {理由} を出し、履歴に足さない（CHAT-041）", async () => {
    const chat = fakeChatBackend();
    chat.state.failWith = "文書が開いていません。";
    const { win, menu } = await setup("一\n古い文\n三\n", undefined, chat);
    menu.send(MENU_CHAT);
    await win.chatPanel.loaded;

    menu.send(MENU_NOTIFY_AGENT);
    await flush();

    expect(toast(win)?.hidden).toBe(false);
    expect(toast(win)?.textContent).toBe("知らせられませんでした: 文書が開いていません。");
    expect(win.chatPanel.history.log.children).toHaveLength(0);
    expect(win.chatPanel.composer.element.textContent).not.toContain("送れませんでした");
  });

  it("「プレビューだけ」のときは範囲を null にする", async () => {
    const chat = fakeChatBackend();
    const { menu, view } = await setup("一\n古い文\n三\n", undefined, chat);
    selectOld(view);
    menu.send(MENU_PREVIEW_ONLY);
    await flush();

    menu.send(MENU_NOTIFY_AGENT);
    await flush();

    expect(chat.state.notified).toEqual([{ documentId: "doc-1", selection: null }]);
  });
});
