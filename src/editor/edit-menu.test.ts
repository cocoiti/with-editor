import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { MENU_REDO, MENU_UNDO, connectEditMenu } from "./edit-menu";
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
