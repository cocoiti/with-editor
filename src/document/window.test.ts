import { afterEach, describe, expect, it, vi } from "vitest";
import { MENU_REDO, MENU_UNDO } from "../editor/edit-menu";
import { RECONNECT_DELAY_MS } from "./sync";
import { fakeSyncBackend, fakeTimers, flush } from "./test-support";
import { type DocumentWindow, SYNC_TROUBLE_MESSAGE, mountDocumentWindow } from "./window";

const windows: DocumentWindow[] = [];

function fakeListen() {
  const handlers = new Map<string, () => void>();
  const listen = async (event: string, handler: () => void) => {
    handlers.set(event, handler);
    return () => handlers.delete(event);
  };
  return { listen, send: (event: string) => handlers.get(event)?.() };
}

async function setup(content: string) {
  const backend = fakeSyncBackend(content, { name: "a.md", path: "/tmp/a.md" });
  const timers = fakeTimers();
  const menu = fakeListen();
  const root = document.createElement("div");
  document.body.append(root);
  const win = await mountDocumentWindow(root, {
    transport: backend.transport,
    listen: menu.listen,
    setTimer: timers.setTimer,
  });
  windows.push(win);
  await win.synced;
  return { backend, timers, menu, root, win, view: win.editor.view };
}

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
});
