import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { searchPanelOpen } from "@codemirror/search";
import {
  MENU_FIND,
  MENU_FIND_NEXT,
  MENU_FIND_PREVIOUS,
  MENU_FIND_REPLACE,
  MENU_REDO,
  MENU_UNDO,
  MENU_USE_SELECTION_FOR_FIND,
  connectEditMenu,
  connectFindMenu,
} from "./edit-menu";
import { mountEditor } from "./editor";

function fakeListen() {
  const handlers = new Map<string, (payload: unknown) => void>();
  const listen = vi.fn(async (event: string, handler: (payload: unknown) => void) => {
    handlers.set(event, handler);
    return () => handlers.delete(event);
  });
  return { listen, send: (event: string) => handlers.get(event)?.(undefined), handlers };
}

describe("connectEditMenu", () => {
  it("メニューの「取り消す」「やり直す」で、人間の入力を戻し・やり直す", async () => {
    const ytext = new Y.Doc().getText("content");
    const root = document.createElement("div");
    const editor = mountEditor(root, { ytext, fileName: "a.md" });
    const { listen, send } = fakeListen();
    await connectEditMenu(editor, listen);

    editor.view.dispatch({ changes: { from: 0, insert: "あいう" } });
    expect(ytext.toString()).toBe("あいう");
    send(MENU_UNDO);
    expect(ytext.toString()).toBe("");
    send(MENU_REDO);
    expect(ytext.toString()).toBe("あいう");
    editor.destroy();
  });

  it("エージェントの編集は「取り消す」で戻さない", async () => {
    const doc = new Y.Doc();
    const ytext = doc.getText("content");
    const editor = mountEditor(document.createElement("div"), { ytext, fileName: "a.md" });
    const { listen, send } = fakeListen();
    await connectEditMenu(editor, listen);

    doc.transact(() => ytext.insert(0, "agent"), "agent");
    send(MENU_UNDO);
    expect(ytext.toString()).toBe("agent");
    editor.destroy();
  });

  it("つなぐのをやめると、受け取らなくなる", async () => {
    const { listen, handlers } = fakeListen();
    const stop = await connectEditMenu({ undo: () => true, redo: () => true }, listen);
    expect([...handlers.keys()].sort()).toEqual([MENU_REDO, MENU_UNDO].sort());
    stop();
    expect(handlers.size).toBe(0);
  });
});

describe("connectFindMenu", () => {
  it("「検索」の項目でエディタの検索を動かし、使えないときは何もしない", async () => {
    const ytext = new Y.Doc().getText("content");
    ytext.insert(0, "ばなな x ばなな\n");
    const root = document.createElement("div");
    document.body.append(root);
    const editor = mountEditor(root, { ytext, fileName: "a.md" });
    const view = editor.view;
    let available = false;
    const { listen, send, handlers } = fakeListen();
    const stop = await connectFindMenu(view, () => available, listen);
    expect([...handlers.keys()].sort()).toEqual(
      [
        MENU_FIND,
        MENU_FIND_REPLACE,
        MENU_FIND_NEXT,
        MENU_FIND_PREVIOUS,
        MENU_USE_SELECTION_FOR_FIND,
      ].sort(),
    );

    view.dispatch({ selection: { anchor: 0, head: 3 } });
    send(MENU_USE_SELECTION_FOR_FIND);
    send(MENU_FIND);
    expect(searchPanelOpen(view.state)).toBe(false);

    available = true;
    send(MENU_USE_SELECTION_FOR_FIND);
    send(MENU_FIND_NEXT);
    expect(view.state.selection.main.from).toBe(6);
    send(MENU_FIND_PREVIOUS);
    expect(view.state.selection.main.from).toBe(0);
    send(MENU_FIND_REPLACE);
    expect(root.querySelector(".cm-search input[name=replace]")).not.toBeNull();

    stop();
    expect(handlers.size).toBe(0);
    editor.destroy();
    root.remove();
  });
});
