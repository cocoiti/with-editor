import { afterEach, describe, expect, it, vi } from "vitest";
import { MENU_REDO, MENU_UNDO } from "../editor/edit-menu";
import { type DocumentWindowInfo, RECONNECT_DELAY_MS } from "./sync";
import { fakeSyncBackend, fakeTimers, flush } from "./test-support";
import {
  DOCUMENT_FLUSH,
  DOCUMENT_SAVE_STATUS,
  type DocumentWindow,
  SAVE_BANNER_ID,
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
  const root = document.createElement("div");
  document.body.append(root);
  const win = await mountDocumentWindow(root, {
    transport: backend.transport,
    listen: menu.listen,
    flushed,
    setTimer: timers.setTimer,
  });
  windows.push(win);
  await win.synced;
  return { backend, timers, menu, flushed, root, win, view: win.editor.view };
}

const saveBanner = (win: DocumentWindow) =>
  win.layout.banners.querySelector<HTMLElement>(`[data-banner="${SAVE_BANNER_ID}"]`);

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

  it("閉じたらイベントを受け取るのをやめる", async () => {
    const { menu, win } = await setup("");

    win.destroy();
    windows.splice(windows.indexOf(win), 1);

    expect(menu.has(DOCUMENT_FLUSH)).toBe(false);
    expect(menu.has(DOCUMENT_SAVE_STATUS)).toBe(false);
  });
});
