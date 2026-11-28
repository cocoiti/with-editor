import { afterEach, describe, expect, it, vi } from "vitest";
import { AGENT_SESSION_STARTED, MENU_AGENT_EDITS } from "../agent-edits/backend";
import { NO_AGENTS_MESSAGE } from "../agent-edits/presence";
import { session } from "../agent-edits/test-support";
import { MENU_REDO, MENU_UNDO } from "../editor/edit-menu";
import { type DocumentWindowInfo, RECONNECT_DELAY_MS } from "./sync";
import { fakeSyncBackend, fakeTimers, flush } from "./test-support";
import {
  DOCUMENT_FLUSH,
  DOCUMENT_IMPORTED,
  DOCUMENT_SAVE_STATUS,
  type DocumentWindow,
  IMPORTED_MESSAGE,
  IMPORTED_NOTICE_MS,
  MISSING_BANNER_ID,
  MISSING_MESSAGE,
  NOT_UTF8_BANNER_ID,
  NOT_UTF8_MESSAGE,
  SAVE_AS_LABEL,
  SAVE_BANNER_ID,
  SAVE_IN_PLACE_LABEL,
  SYNC_TROUBLE_MESSAGE,
  mountDocumentWindow,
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
) {
  const backend = fakeSyncBackend(content, info);
  const timers = fakeTimers();
  const menu = fakeListen();
  const flushed = vi.fn(async () => {});
  const fileActions = { saveInPlace: vi.fn(async () => {}), saveAs: vi.fn(async () => {}) };
  const agentEdits = { connect: vi.fn(async () => ({ sessions: [], edits: [] })) };
  const root = document.createElement("div");
  document.body.append(root);
  const win = await mountDocumentWindow(root, {
    transport: backend.transport,
    listen: menu.listen,
    flushed,
    fileActions,
    agentEdits,
    setTimer: timers.setTimer,
  });
  windows.push(win);
  await win.synced;
  return { backend, timers, menu, flushed, fileActions, root, win, view: win.editor.view };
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
    expect(backend.text()).toBe("打った本文\n");
  });

  it("保存できないときは帯を出し、書けたら消す", async () => {
    const { menu, win } = await setup("本文\n");
    const message = "保存できません: 書き込みの権限がありません";

    menu.send(DOCUMENT_SAVE_STATUS, { dirty: true, error: message });
    expect(saveBanner(win)?.textContent).toBe(message);
    expect(saveBanner(win)?.dataset.kind).toBe("error");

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

    menu.send(DOCUMENT_SAVE_STATUS, { dirty: false, error: null, missing: true, notUtf8: false });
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
    menu.send(DOCUMENT_SAVE_STATUS, { dirty: true, error: message, missing: true, notUtf8: false });
    expect(saveBanner(win)?.textContent).toBe(message);
    expect(banner(win, MISSING_BANNER_ID)).toBe(missing);

    menu.send(DOCUMENT_SAVE_STATUS, { dirty: false, error: null, missing: false, notUtf8: false });
    expect(win.layout.banners.childElementCount).toBe(0);
  });

  it("UTF-8 でない内容に変わったら帯を出し、書けたら消す", async () => {
    const { menu, win } = await setup("本文\n");

    menu.send(DOCUMENT_SAVE_STATUS, { dirty: false, error: null, missing: false, notUtf8: true });
    expect(banner(win, NOT_UTF8_BANNER_ID)?.textContent).toBe(NOT_UTF8_MESSAGE);

    menu.send(DOCUMENT_SAVE_STATUS, { dirty: false, error: null, missing: false, notUtf8: false });
    expect(banner(win, NOT_UTF8_BANNER_ID)).toBeNull();
  });

  it("つないだときにファイルがなければ帯を出す", async () => {
    const { win } = await setup("本文\n", {
      name: "a.md",
      path: "/tmp/a.md",
      missing: true,
      notUtf8: true,
    });

    expect(banner(win, MISSING_BANNER_ID)).not.toBeNull();
    expect(banner(win, NOT_UTF8_BANNER_ID)).not.toBeNull();
  });

  it("外部の変更を取り込んだら、帯の欄の外に知らせを 3 秒出す", async () => {
    const { menu, timers, win } = await setup("本文\n");

    menu.send(DOCUMENT_IMPORTED);

    expect(toast(win)?.hidden).toBe(false);
    expect(toast(win)?.textContent).toBe(IMPORTED_MESSAGE);
    expect(win.layout.banners.contains(toast(win))).toBe(false);
    expect(win.layout.banners.childElementCount).toBe(0);
    await timers.advance(IMPORTED_NOTICE_MS);
    expect(toast(win)?.hidden).toBe(true);
  });

  it("下端の欄に接続中のエージェントを出し、メニューの「エージェントの編集」で右の欄を出す・隠す", async () => {
    const { menu, win } = await setup("");

    expect(win.layout.statusBar.textContent).toBe(NO_AGENTS_MESSAGE);
    menu.send(AGENT_SESSION_STARTED, session("s1", "claude-code"));
    expect(win.layout.statusBar.textContent).toBe("●claude-code");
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
